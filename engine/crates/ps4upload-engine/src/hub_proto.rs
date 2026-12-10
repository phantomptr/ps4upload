// Ported from PS5Upload's hub (ps5upload-hub: names.rs, and the few functions of client.rs,
// hub.rs and rooms.rs an engine uses), with PS4Upload's own domains.
//! What the engine shares with the rooms hub (ps4upload-hub): the client header, the bound room
//! id, room code and console code fingerprints, the card's proof of work, blur code ids, and the
//! name filter for cards. They must match the hub's byte for byte: the hub checks every one.
//!
//! Kept here until the hub crate is part of the workspace; then the engine uses the hub's own.

use base64::Engine as _;
use sha2::{Digest, Sha256};

/// The header an app's own client names itself in: `<product>/<version>`.
pub const CLIENT_HEADER: &str = "x-ps4upload-client";
/// The PS4Upload engine (desktop, Docker).
pub const ENGINE: &str = "engine";

/// The value of [`CLIENT_HEADER`] for `product` at `version`.
pub fn client_id(product: &str, version: &str) -> String {
    format!("{product}/{version}")
}

/// A room id's length (base64url of 16 bytes).
pub const ROOM_LEN: usize = 22;
/// The last character of a room id made from its host's secret ([`room_for_secret`]).
pub const BOUND_ROOM_MARK: char = 'h';
/// What a bound room id hashes before the secret.
const BOUND_ROOM_DOMAIN: &[u8] = b"ps4upload-hub room\0";

/// The room id a host's secret gives: 21 base64url characters of a SHA-256 of the secret, then
/// [`BOUND_ROOM_MARK`]. The hub opens a room with an id of this form only for its secret.
pub fn room_for_secret(secret: &str) -> String {
    let h = Sha256::new()
        .chain_update(BOUND_ROOM_DOMAIN)
        .chain_update(secret.as_bytes())
        .finalize();
    let mut id = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(h);
    id.truncate(ROOM_LEN - 1);
    id.push(BOUND_ROOM_MARK);
    id
}

/// A room id of the bound form ([`room_for_secret`]).
#[cfg(test)]
pub fn is_bound_room(room: &str) -> bool {
    room.len() == ROOM_LEN && room.ends_with(BOUND_ROOM_MARK)
}

fn is_b64url(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The length of a room code's fingerprint (`ck`).
pub const CK_LEN: usize = 22;
/// What a room code's fingerprint hashes before the code.
pub const CK_DOMAIN: &str = "ps4upload-room-code/1:";

/// A card's `ck`: exactly [`CK_LEN`] base64url characters.
pub fn valid_ck(s: &str) -> bool {
    is_b64url(s, CK_LEN)
}

/// The fingerprint of a room code: base64url(SHA-256(`CK_DOMAIN` + the code upper case)[..16]).
pub fn code_key(code: &str) -> String {
    let mut h = Sha256::new();
    h.update(CK_DOMAIN.as_bytes());
    h.update(code.to_ascii_uppercase().as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&h.finalize()[..16])
}

/// The longest blur code a card may carry (base64url characters).
pub const ART_MAX_LEN: usize = 48;
/// The length of an art id.
pub const ART_ID_LEN: usize = 10;
/// The most ids one `/rooms/art` request is answered for.
pub const ART_MAX_IDS: usize = 64;

/// A blur code as the hub takes it: 1 to [`ART_MAX_LEN`] base64url characters.
pub fn valid_art(code: &str) -> bool {
    (1..=ART_MAX_LEN).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// What a card's proof of work hashes before the nonce.
const POW_DOMAIN: &[u8] = b"ps4upload-hub ad\0";

fn leading_zero_bits(h: &[u8]) -> u32 {
    let mut n = 0;
    for b in h {
        if *b == 0 {
            n += 8;
            continue;
        }
        n += b.leading_zeros();
        break;
    }
    n
}

/// True when SHA-256(domain ‖ nonce ‖ answer) starts with `bits` zero bits.
pub fn pow_ok(nonce: &str, answer: &str, bits: u32) -> bool {
    let h = Sha256::new()
        .chain_update(POW_DOMAIN)
        .chain_update(nonce.as_bytes())
        .chain_update(answer.as_bytes())
        .finalize();
    leading_zero_bits(&h) >= bits
}

/// An answer for [`pow_ok`] (decimal counters).
pub fn solve_pow(nonce: &str, bits: u32) -> String {
    (0u64..)
        .map(|i| i.to_string())
        .find(|a| pow_ok(nonce, a, bits))
        .expect("an answer exists")
}

/// True when `text` holds something shaped like an IP address (a preview must never carry one;
/// the host engine leaves them out, the hub refuses it if one slips through).
pub fn has_address(text: &str) -> bool {
    let v4 = text
        .split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .any(|t| {
            t.matches('.').count() == 3 && t.trim_matches('.').parse::<std::net::Ipv4Addr>().is_ok()
        });
    if v4 {
        return true;
    }
    text.split(|c: char| !(c.is_ascii_hexdigit() || c == ':' || c == '.'))
        .filter(|t| t.matches(':').count() >= 2)
        // A real address has a digit and a few hex digits; "X :: Y" or "Fate::Extella" in a
        // title is not one (a bare "::" parses as the unspecified address).
        .filter(|t| {
            t.bytes().any(|b| b.is_ascii_digit())
                && t.bytes().filter(u8::is_ascii_hexdigit).count() >= 4
        })
        .any(|t| t.parse::<std::net::Ipv6Addr>().is_ok())
}

// ---------------------------------------------------------------- Names on public cards

/// Why a name was refused (the `ad_refused` reason is always `name`; this is for tests).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameError {
    Length,
    Chars,
    Link,
    Code,
    Spam,
    Word,
    Reserved,
}

/// Punctuation a name may use.
const PUNCT: &[char] = &[
    '-', '_', '.', ',', '!', '?', '\'', '’', '&', '(', ')', '#', '+', ':', '*', '~',
];

fn invisible(c: char) -> bool {
    matches!(c,
        '\u{00AD}' | '\u{034F}' | '\u{061C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}'
        | '\u{180B}'..='\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}'
        | '\u{FFA0}' | '\u{FFF0}'..='\u{FFFB}' | '\u{E0000}'..='\u{E007F}')
}

/// Scripts whose vowel signs and marks are not `Alphabetic` in every case (Indic, Thai, Lao,
/// Myanmar, Khmer): their whole blocks count as letters.
fn script_mark(c: char) -> bool {
    matches!(c, '\u{0900}'..='\u{0DFF}' | '\u{0E00}'..='\u{0EFF}' | '\u{1000}'..='\u{109F}'
        | '\u{1780}'..='\u{17FF}')
}

/// Latin combining diacritics: allowed, two in a row at most (no "zalgo" stacks).
fn combining(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036F}')
}

fn allowed(c: char) -> bool {
    c == ' ' || c.is_alphanumeric() || script_mark(c) || combining(c) || PUNCT.contains(&c)
}

/// The cleaned name, or why it is refused. `min..=max` counts characters. `extra_words` are
/// words added at run time (the control file's `word` lines), matched as whole words.
pub fn clean_name(
    raw: &str,
    min: usize,
    max: usize,
    extra_words: &[String],
) -> Result<String, NameError> {
    // Bound the work before anything else: a name is short.
    if raw.len() > max * 8 + 64 {
        return Err(NameError::Length);
    }
    let mut out = String::with_capacity(raw.len());
    let mut space = false;
    for c in raw.chars() {
        if invisible(c) {
            continue;
        }
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.push(c);
    }
    let n = out.chars().count();
    if n < min || n > max {
        return Err(NameError::Length);
    }
    if !out.chars().all(allowed) {
        return Err(NameError::Chars);
    }
    check_spam(&out)?;
    let lower = out.to_lowercase();
    if is_link(&lower) {
        return Err(NameError::Link);
    }
    if looks_like_code(&out) {
        return Err(NameError::Code);
    }
    check_words(&lower, extra_words)?;
    Ok(out)
}

fn check_spam(s: &str) -> Result<(), NameError> {
    let mut run = 0;
    let mut marks = 0;
    let mut prev = None;
    let mut punct = 0;
    let mut total = 0;
    for c in s.chars() {
        total += 1;
        if combining(c) {
            marks += 1;
            if marks > 2 {
                return Err(NameError::Spam);
            }
        } else {
            marks = 0;
        }
        if PUNCT.contains(&c) {
            punct += 1;
        }
        run = if Some(c) == prev { run + 1 } else { 1 };
        prev = Some(c);
        if run >= 5 {
            return Err(NameError::Spam);
        }
    }
    // Mostly punctuation ("!!??!!..") is not a name.
    if punct * 2 > total {
        return Err(NameError::Spam);
    }
    Ok(())
}

/// TLDs that make "word.tld" a link even without a scheme.
const TLDS: &[&str] = &[
    "com", "net", "org", "gg", "io", "me", "ly", "tv", "xyz", "co", "app", "link", "site",
    "online", "info", "biz", "ru", "de", "uk", "fr", "es", "it", "br", "jp", "cn", "in", "us",
    "eu", "to", "cc", "ws", "club", "live", "shop", "store", "top", "icu", "fun", "pro", "dev",
    "page",
];

/// Contact or invite services: a name that names one is an advert.
const SERVICES: &[&str] = &[
    "discord", "telegram", "whatsapp", "wechat", "snapchat", "onlyfans", "t.me", "wa.me", "bit.ly",
];

fn is_link(lower: &str) -> bool {
    if lower.contains("://") || lower.contains("www") || lower.contains("http") {
        return true;
    }
    if SERVICES.iter().any(|s| lower.contains(s)) {
        return true;
    }
    // "word.tld" or "word . tld" with a known TLD (spaces next to a dot dropped).
    let chars: Vec<char> = lower.chars().collect();
    let squashed: String = chars
        .iter()
        .enumerate()
        .filter(|(i, c)| {
            **c != ' '
                || !(chars.get(i + 1) == Some(&'.') || (*i > 0 && chars.get(i - 1) == Some(&'.')))
        })
        .map(|(_, c)| *c)
        .collect();
    for (i, _) in squashed.match_indices('.') {
        let before = squashed[..i].chars().next_back();
        let after: String = squashed[i + 1..]
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect();
        if before.is_some_and(|c| c.is_alphanumeric()) && TLDS.contains(&after.as_str()) {
            return true;
        }
    }
    false
}

/// An invite code or a contact number in a name: a mixed letter/digit token that switches
/// between letters and digits four times or more ("K7P2Q9"; game titles like "NBA2K25" switch
/// three times), or six digits in a row.
fn looks_like_code(s: &str) -> bool {
    for token in s.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.len() < 5 {
            continue;
        }
        let mut switches = 0;
        let mut digits_run = 0;
        let mut prev_digit = None;
        for c in token.chars() {
            let d = c.is_ascii_digit();
            if prev_digit.is_some_and(|p| p != d) {
                switches += 1;
            }
            prev_digit = Some(d);
            digits_run = if d { digits_run + 1 } else { 0 };
            if digits_run >= 6 {
                return true;
            }
        }
        if switches >= 4 {
            return true;
        }
    }
    false
}

/// Matched anywhere in the squashed name (letters only, look-alike digits mapped, runs of three
/// or more of one letter collapsed): long enough that innocent words do not contain them.
const WORDS_ANYWHERE: &[&str] = &[
    // English
    "fuck",
    "nigger",
    "nigga",
    "faggot",
    "whore",
    "cocksuck",
    "pedophile",
    "paedophile",
    // Spanish / Portuguese / Italian / French / German
    "mierda",
    "pendejo",
    "maricon",
    "caralho",
    "buceta",
    "vaffanculo",
    "stronzo",
    "cazzo",
    "putain",
    "salope",
    "connard",
    "encule",
    "hurensohn",
    "wichser",
    "fotze",
    "schlampe",
    // Polish / Turkish / Hindi-Urdu (romanised) / Indonesian
    "kurwa",
    "pierdol",
    "orospu",
    "siktir",
    "madarchod",
    "bhenchod",
    "chutiya",
    "kontol",
    "memek",
    // Russian / Ukrainian
    "хуй",
    "пизд",
    "ебат",
    "ебан",
    "бляд",
    "блять",
    "пидор",
    // Chinese / Japanese / Korean
    "操你",
    "傻逼",
    "肏",
    "屄",
    "まんこ",
    "ちんこ",
    "씨발",
    "병신",
    // Arabic / Persian / Thai
    "شرموط",
    "جنده",
    "เหี้ย",
    // Hate
    "hitler",
    "1488",
];

/// Matched only as a whole word (short, or inside innocent words otherwise: "therapist",
/// "spice", "torpedo", "disputa", "Scunthorpe", "đụng").
const WORDS_WHOLE: &[&str] = &[
    "ass",
    "cunt",
    "dick",
    "cock",
    "fag",
    "nazi",
    "slut",
    "bitch",
    "sex",
    "porn",
    "xxx",
    "cum",
    "tits",
    "shit",
    "rape",
    "rapist",
    "pedo",
    "retard",
    "spic",
    "kike",
    "chink",
    "tranny",
    "heil",
    "puta",
    "puto",
    "porra",
    "coño",
    "merde",
    "nique",
    "fick",
    "arsch",
    "chuj",
    "amk",
    "anjing",
    "bangsat",
    "сука",
    "كس",
    "کیر",
    "ควย",
    "địt",
    "đụ",
    "좆",
];

/// Reserved: nobody's room may look official. The first two anywhere, the rest as words.
const RESERVED_ANYWHERE: &[&str] = &["ps4upload", "phantomptr"];
const RESERVED_WHOLE: &[&str] = &[
    "official",
    "admin",
    "administrator",
    "support",
    "moderator",
    "staff",
];

/// Lowercase letters only, look-alike digits and symbols mapped to the letters they imitate,
/// runs of three or more of one letter collapsed to one ("F u u u c k", "f.u.c.k" and "fuuuck"
/// all squash to "fuck"; "Niger" stays "niger", never "nigger").
fn squash(lower: &str) -> String {
    let mapped: Vec<char> = lower
        .chars()
        .map(|c| match c {
            '0' => 'o',
            '1' | '!' => 'i',
            '3' => 'e',
            '4' => 'a',
            '5' | '$' => 's',
            '7' => 't',
            '8' => 'b',
            c => c,
        })
        .filter(|c| c.is_alphanumeric() || script_mark(*c))
        .collect();
    let mut s = String::with_capacity(lower.len());
    let mut i = 0;
    while i < mapped.len() {
        let c = mapped[i];
        let mut j = i;
        while j < mapped.len() && mapped[j] == c {
            j += 1;
        }
        let n = if j - i >= 3 { 1 } else { j - i };
        for _ in 0..n {
            s.push(c);
        }
        i = j;
    }
    s
}

fn check_words(lower: &str, extra: &[String]) -> Result<(), NameError> {
    let squashed = squash(lower);
    // "1488" stays digits in the plain text.
    let digits: String = lower.chars().filter(|c| c.is_ascii_digit()).collect();
    for w in RESERVED_ANYWHERE {
        if squashed.contains(&squash(w)) {
            return Err(NameError::Reserved);
        }
    }
    // Words, not numbers: "Room 455" is a number, never "ass".
    let tokens: Vec<String> = lower
        .split(|c: char| !(c.is_alphanumeric() || script_mark(c) || c == '$' || c == '!'))
        .filter(|t| !t.is_empty() && !t.chars().all(|c| c.is_ascii_digit()))
        .map(squash)
        .collect();
    for w in RESERVED_WHOLE {
        let w = squash(w);
        if tokens.contains(&w) {
            return Err(NameError::Reserved);
        }
    }
    for w in WORDS_ANYWHERE {
        if w.chars().all(|c| c.is_ascii_digit()) {
            if digits.contains(w) {
                return Err(NameError::Word);
            }
            continue;
        }
        if squashed.contains(&squash(w)) {
            return Err(NameError::Word);
        }
    }
    let extra = extra.iter().map(|w| w.to_lowercase());
    for w in WORDS_WHOLE.iter().map(|w| w.to_string()).chain(extra) {
        let w = squash(&w);
        if !w.is_empty() && tokens.contains(&w) {
            return Err(NameError::Word);
        }
    }
    Ok(())
}
