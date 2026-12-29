//! What is in a cheat file: its cheats and the bytes each one changes in the game. Three formats:
//!
//! * `.json`: `{"name", "mods": [{"name", "hint"?, "type": "checkbox"|"button", "memory":
//!   [{"offset", "on", "off", "section"?, "absolute"?}]}]}`
//! * `.shn`: XML, `<Trainer><Cheat Text Description><Cheatline><Offset/><ValueOn/><ValueOff/>
//!   <Section/><Absolute/></Cheatline></Cheat></Trainer>`
//! * `.mc4`: the same XML, AES-256-CBC with the format's own fixed key, in base64.
//!
//! The files come from other people: a cheat that cannot be read whole is kept with the reason
//! (`Cheat::bytes` is an error), and is never applied in part.

use aes::cipher::{BlockCipherDecrypt, KeyInit};
use base64::Engine as _;
use serde_json::Value;

/// A cheat file is small; more than this is not one.
pub const FILE_MAX: u64 = 4 << 20;
const CHEATS_MAX: usize = 64;
/// Locations in one request to the helper, and the bytes of one location (cheats_mem.h).
const LOCS_MAX: usize = 512;
const LOC_BYTES: usize = 240;

/// Bytes at one place in the game.
#[derive(Debug, Clone, PartialEq)]
pub struct Loc {
    /// The module the offset is from (0: the game's own program); None: an address.
    pub module: Option<u32>,
    pub offset: u64,
    pub on: Vec<u8>,
    pub off: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cheat {
    pub name: String,
    pub hint: String,
    /// Pressed rather than switched: it is applied once and not kept.
    pub button: bool,
    /// What it changes, or why that cannot be read.
    pub bytes: Result<Vec<Loc>, &'static str>,
}

const BAD_BYTES: &str = "its original bytes are missing, or are not as long as the cheat's";
const BAD_OFFSET: &str = "an address in it cannot be read";
const TOO_BIG: &str = "it changes more places than can be changed at once";
const OTHER_MODULE: &str = "it changes a part of the game other than its main program";
const NOTHING: &str = "it changes nothing";

/// The cheats in a file, by its format ("json", "shn" or "mc4"). Err: not a cheat file.
pub fn parse(format: &str, data: &[u8]) -> Result<Vec<Cheat>, &'static str> {
    match format {
        "json" => json(&text_of(data)),
        "shn" => xml(&text_of(data)),
        "mc4" => xml(&unescape(&text_of(&mc4(data)?)).replace("\\\"", "\"")),
        _ => Err("not a cheat file"),
    }
}

/// UTF-8, or UTF-16 with its mark (or without it, where every other byte is zero).
fn text_of(b: &[u8]) -> String {
    let le = b.starts_with(&[0xff, 0xfe]) || (b.len() > 3 && b[0] == b'<' && b[1] == 0);
    let be = b.starts_with(&[0xfe, 0xff]);
    if le || be {
        let units: Vec<u16> = b
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        return String::from_utf16_lossy(&units)
            .trim_start_matches('\u{feff}')
            .to_string();
    }
    String::from_utf8_lossy(b)
        .trim_start_matches('\u{feff}')
        .to_string()
}

// ------------------------------------------------------------------ Values

/// Hex bytes, with or without spaces, commas, dashes or colons between them.
fn hex_bytes(s: &str) -> Option<Vec<u8>> {
    let digits: Vec<u8> = s
        .chars()
        .filter(|c| !matches!(c, ' ' | ',' | '-' | ':' | '\t' | '\r' | '\n'))
        .map(|c| c.to_digit(16).map(|d| d as u8))
        .collect::<Option<_>>()?;
    if digits.is_empty() {
        return None;
    }
    // An odd digit at the end is a byte of its own, as the formats' other readers take it.
    Some(
        digits
            .chunks(2)
            .map(|p| p.iter().fold(0, |v, d| v * 16 + d))
            .collect(),
    )
}

fn hex_number(s: &str) -> Option<u64> {
    let s = s.trim();
    let s = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s);
    u64::from_str_radix(s, 16).ok()
}

/// One location as written in the file, cut into pieces the helper takes.
fn add_loc(
    out: &mut Vec<Loc>,
    module: Option<u32>,
    offset: &str,
    on: &str,
    off: &str,
) -> Result<(), &'static str> {
    let at = hex_number(offset).ok_or(BAD_OFFSET)?;
    let on = hex_bytes(on).ok_or(BAD_BYTES)?;
    let off = hex_bytes(off).ok_or(BAD_BYTES)?;
    if on.len() != off.len() {
        return Err(BAD_BYTES);
    }
    for (i, (on, off)) in on.chunks(LOC_BYTES).zip(off.chunks(LOC_BYTES)).enumerate() {
        if out.len() >= LOCS_MAX {
            return Err(TOO_BIG);
        }
        out.push(Loc {
            module,
            offset: at.checked_add((i * LOC_BYTES) as u64).ok_or(BAD_OFFSET)?,
            on: on.to_vec(),
            off: off.to_vec(),
        });
    }
    Ok(())
}

fn some(locs: Vec<Loc>) -> Result<Vec<Loc>, &'static str> {
    if locs.is_empty() {
        Err(NOTHING)
    } else {
        Ok(locs)
    }
}

// ------------------------------------------------------------------ JSON

fn json(text: &str) -> Result<Vec<Cheat>, &'static str> {
    let v: Value = serde_json::from_str(text).map_err(|_| "the file cannot be read")?;
    let s = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().trim().to_string();
    Ok(v["mods"]
        .as_array()
        .ok_or("the file has no cheats")?
        .iter()
        .take(CHEATS_MAX)
        .map(|m| {
            let module = s(m, "module_name");
            let bytes = || {
                if !module.is_empty() && !module.eq_ignore_ascii_case("eboot.bin") {
                    return Err(OTHER_MODULE);
                }
                let mut out = Vec::new();
                for e in m["memory"].as_array().into_iter().flatten() {
                    let module = if e["absolute"] == true {
                        None
                    } else if e.get("sectionOffset").is_some() {
                        // Newer files also name the memory section a place lies in: "section" is
                        // that one's number, not a module's, and "offset" counts from the start
                        // of the game.
                        Some(0)
                    } else {
                        let n = match &e["section"] {
                            Value::Null => 0,
                            Value::String(s) => s.trim().parse().map_err(|_| BAD_OFFSET)?,
                            n => n.as_u64().ok_or(BAD_OFFSET)?,
                        };
                        Some(u32::try_from(n).map_err(|_| BAD_OFFSET)?)
                    };
                    add_loc(&mut out, module, &s(e, "offset"), &s(e, "on"), &s(e, "off"))?;
                }
                some(out)
            };
            Cheat {
                name: s(m, "name"),
                hint: s(m, "hint"),
                button: s(m, "type").eq_ignore_ascii_case("button"),
                bytes: bytes(),
            }
        })
        .collect())
}

// ------------------------------------------------------------------ XML

/// An element: its opening tag's attributes and what is inside it.
struct Element<'a> {
    attributes: &'a str,
    inside: &'a str,
}

/// The elements called `name` in `text`, in order (one inside another of its own name is not
/// looked for: the format has none).
fn elements<'a>(text: &'a str, name: &str) -> Vec<Element<'a>> {
    let (open, close) = (format!("<{name}"), format!("</{name}>"));
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(&open) {
        let after = &rest[at + open.len()..];
        // `<Cheat` is the start of `<Cheatline` too.
        if !after.starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/') {
            rest = after;
            continue;
        }
        let Some(end) = tag_end(after) else { break };
        let (tag, body) = (&after[..end], &after[end + 1..]);
        if let Some(attributes) = tag.strip_suffix('/') {
            out.push(Element {
                attributes,
                inside: "",
            });
            rest = body;
        } else {
            // One never closed holds all that follows.
            let stop = body.find(&close);
            let inside = &body[..stop.unwrap_or(body.len())];
            out.push(Element {
                attributes: tag,
                inside,
            });
            match stop {
                Some(s) => rest = &body[s + close.len()..],
                None => break,
            }
        }
    }
    out
}

/// Where the tag's `>` is: not one inside a quoted value.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in s.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '>' => return Some(i),
            None => {}
        }
    }
    None
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let mut rest = tag;
    while let Some(at) = rest.find(name) {
        let before_ok = rest[..at]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace);
        let after = rest[at + name.len()..].trim_start();
        rest = &rest[at + name.len()..];
        let Some(v) = after.strip_prefix('=').map(str::trim_start) else {
            continue;
        };
        let Some(q) = v.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            continue;
        };
        if let (true, Some(end)) = (before_ok, v[1..].find(q)) {
            return Some(unescape(&v[1..=end]));
        }
    }
    None
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// A value of an element: an attribute, or a child element's text.
fn value(e: &Element, name: &str) -> String {
    attribute(e.attributes, name)
        .or_else(|| elements(e.inside, name).first().map(|c| unescape(c.inside)))
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn xml(text: &str) -> Result<Vec<Cheat>, &'static str> {
    let cheats = elements(text, "Cheat");
    if cheats.is_empty() {
        return Err("the file has no cheats");
    }
    Ok(cheats
        .iter()
        .take(CHEATS_MAX)
        .map(|c| {
            let of = |n: &str| attribute(c.attributes, n).filter(|v| !v.trim().is_empty());
            let bytes = || {
                let mut out = Vec::new();
                for l in elements(c.inside, "Cheatline") {
                    let absolute = value(&l, "Absolute");
                    let section = value(&l, "Section");
                    let module = if absolute.eq_ignore_ascii_case("true") || absolute == "1" {
                        None
                    } else if section.is_empty() {
                        Some(0)
                    } else {
                        Some(section.parse().map_err(|_| BAD_OFFSET)?)
                    };
                    add_loc(
                        &mut out,
                        module,
                        &value(&l, "Offset"),
                        &value(&l, "ValueOn"),
                        &value(&l, "ValueOff"),
                    )?;
                }
                some(out)
            };
            Cheat {
                name: of("Text")
                    .or_else(|| of("CheatName"))
                    .or_else(|| of("Name"))
                    .unwrap_or_default(),
                hint: of("Description").unwrap_or_default(),
                button: false,
                bytes: bytes(),
            }
        })
        .collect())
}

// ------------------------------------------------------------------ MC4

/// The format's own key and start, the same in every file: nothing of a console's or a person's.
const MC4_KEY: &[u8; 32] = b"304c6528f659c766110239a51cl5dd9c";
const MC4_START: &[u8; 16] = b"u@}kzW2u[u(8DWar";

fn mc4(data: &[u8]) -> Result<Vec<u8>, &'static str> {
    const BAD: &str = "the file cannot be read";
    let plain: Vec<u8> = data
        .iter()
        .copied()
        .filter(|b| !b.is_ascii_whitespace() && *b != 0)
        .collect();
    let mut b = base64::engine::general_purpose::STANDARD
        .decode(plain)
        .map_err(|_| BAD)?;
    if b.is_empty() || b.len() % 16 != 0 {
        return Err(BAD);
    }
    let cipher = aes::Aes256::new(&(*MC4_KEY).into());
    let mut before = *MC4_START;
    for chunk in b.as_chunks_mut::<16>().0 {
        let sealed = *chunk;
        let mut block = aes::Block::from(sealed);
        cipher.decrypt_block(&mut block);
        for (i, out) in chunk.iter_mut().enumerate() {
            *out = block[i] ^ before[i];
        }
        before = sealed;
    }
    // The filler at its end is its own length, over and over.
    if let Some(n) = b.last().map(|n| usize::from(*n)).filter(|n| *n <= 16) {
        b.truncate(b.len() - n);
    }
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_files() {
        let f = br#"{"name":"Game","id":"CUSA00001","version":"01.00","process":"eboot.bin","mods":[
            {"name":"Health","hint":"h","type":"checkbox","memory":[
                {"offset":"1A2B","on":"90 90","off":"74-05"},
                {"offset":"0x10","on":"FF","off":"00","absolute":true},
                {"offset":"20","on":"01","off":"02","section":3}]},
            {"name":"Money","type":"button","memory":[{"offset":"1","on":"9090","off":"74"}]},
            {"name":"No original","memory":[{"offset":"1","on":"9090"}]},
            {"name":"Elsewhere","module_name":"lib.prx","memory":[{"offset":"1","on":"90","off":"74"}]},
            {"name":"Empty","memory":[]},
            {"name":"Bad address","memory":[{"offset":"zz","on":"90","off":"74"}]}
        ]}"#;
        let c = parse("json", f).unwrap();
        assert_eq!(c.len(), 6);
        assert_eq!((c[0].name.as_str(), c[0].hint.as_str()), ("Health", "h"));
        let l = c[0].bytes.as_ref().unwrap();
        assert_eq!(
            l[0],
            Loc {
                module: Some(0),
                offset: 0x1a2b,
                on: vec![0x90, 0x90],
                off: vec![0x74, 5]
            }
        );
        assert_eq!((l[1].module, l[1].offset), (None, 0x10));
        assert_eq!(l[2].module, Some(3));
        assert!(c[1].button && !c[0].button);
        assert_eq!(c[1].bytes, Err(BAD_BYTES));
        assert_eq!(c[2].bytes, Err(BAD_BYTES));
        assert_eq!(c[3].bytes, Err(OTHER_MODULE));
        assert_eq!(c[4].bytes, Err(NOTHING));
        assert_eq!(c[5].bytes, Err(BAD_OFFSET));
        assert!(parse("json", b"{").is_err());
        assert!(parse("json", b"{}").is_err());
        assert!(parse("xml", b"").is_err());
    }

    #[test]
    fn a_memory_section_is_not_a_module() {
        let f = br#"{"mods":[{"name":"a","memory":[
            {"offset":"8501B000","on":"83","off":"00","sectionName":"Il2CppUserAssemblies.prx",
             "sectionProtection":5,"logicalOffset":"4D5B000","section":16,"sectionOffset":"4D5B000"},
            {"offset":"4D5B000","on":"83","off":"00","section":16}]}]}"#;
        let c = parse("json", f).unwrap();
        let l = c[0].bytes.as_ref().unwrap();
        assert_eq!((l[0].module, l[0].offset), (Some(0), 0x8501_b000));
        // Without it, the section still is a module.
        assert_eq!((l[1].module, l[1].offset), (Some(16), 0x4d5_b000));
    }

    #[test]
    fn long_values_are_cut_into_pieces() {
        let f = format!(
            r#"{{"mods":[{{"name":"a","memory":[{{"offset":"100","on":"{}","off":"{}"}}]}}]}}"#,
            "90".repeat(500),
            "cc".repeat(500)
        );
        let c = parse("json", f.as_bytes()).unwrap();
        let l = c[0].bytes.as_ref().unwrap();
        let at: Vec<_> = l.iter().map(|l| (l.offset, l.on.len())).collect();
        assert_eq!(at, [(0x100, 240), (0x100 + 240, 240), (0x100 + 480, 20)]);
        // More than one request takes: the whole cheat is refused.
        let f = format!(
            r#"{{"mods":[{{"name":"a","memory":[{{"offset":"100","on":"{0}","off":"{0}"}}]}}]}}"#,
            "90".repeat(LOC_BYTES * LOCS_MAX + 1),
        );
        assert_eq!(parse("json", f.as_bytes()).unwrap()[0].bytes, Err(TOO_BIG));
    }

    const SHN: &str = r#"<?xml version="1.0"?>
        <Trainer Game="Game" Version="1">
          <Cheat Text="Lives &amp; more" Description="a > b">
            <Cheatline><Offset>1A</Offset><Section>0</Section><ValueOn>90-90</ValueOn><ValueOff>74-05</ValueOff></Cheatline>
            <Cheatline><Absolute>True</Absolute><Offset>400010</Offset><ValueOn>1</ValueOn><ValueOff>0</ValueOff></Cheatline>
          </Cheat>
          <Cheat Text="Attributes"><Cheatline Offset="2B" ValueOn="90" ValueOff="91"/></Cheat>
          <Cheat Text="None"/>
        </Trainer>"#;

    fn check_shn(c: &[Cheat]) {
        assert_eq!(c.len(), 3);
        assert_eq!(
            (c[0].name.as_str(), c[0].hint.as_str()),
            ("Lives & more", "a > b")
        );
        let l = c[0].bytes.as_ref().unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].module, l[0].offset), (Some(0), 0x1a));
        assert_eq!((l[1].module, l[1].offset), (None, 0x40_0010));
        assert_eq!(c[1].bytes.as_ref().unwrap()[0].offset, 0x2b);
        assert_eq!(c[2].bytes, Err(NOTHING));
    }

    #[test]
    fn shn_files() {
        check_shn(&parse("shn", SHN.as_bytes()).unwrap());
        let wide: Vec<u8> = "\u{feff}"
            .encode_utf16()
            .chain(SHN.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        check_shn(&parse("shn", &wide).unwrap());
        assert!(parse("shn", b"<Trainer></Trainer>").is_err());
        // Never closed: still no panic.
        assert!(parse("shn", b"<Cheat Text=\"a").is_err());
        assert_eq!(parse("shn", b"<Cheat Text=\"a\">").unwrap().len(), 1);
    }

    #[test]
    fn mc4_files() {
        use aes::cipher::BlockCipherEncrypt;
        // As the files are: the XML's own characters escaped.
        let text = SHN.replace('&', "&amp;").replace('<', "&lt;");
        let mut b = text.into_bytes();
        let fill = 16 - b.len() % 16;
        b.extend(std::iter::repeat_n(fill as u8, fill));
        let cipher = aes::Aes256::new(&(*MC4_KEY).into());
        let mut before = *MC4_START;
        for chunk in b.as_chunks_mut::<16>().0 {
            let mut x = [0u8; 16];
            for (i, v) in x.iter_mut().enumerate() {
                *v = chunk[i] ^ before[i];
            }
            let mut block = aes::Block::from(x);
            cipher.encrypt_block(&mut block);
            chunk.copy_from_slice(&block);
            before.copy_from_slice(&block);
        }
        let mut file = base64::engine::general_purpose::STANDARD.encode(&b);
        file.insert_str(64, "\r\n");
        check_shn(&parse("mc4", file.as_bytes()).unwrap());
        assert!(parse("mc4", b"not base64!").is_err());
        assert!(parse("mc4", b"AAAA").is_err());
        assert!(parse("mc4", b"").is_err());
    }
}
