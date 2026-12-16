//! Minion's HTML: the page around each screen and the pieces screens are made of. Everything
//! that comes from outside (names, paths, the engine's messages, translations) goes through
//! [`esc`]; a value in a link goes through [`enc`] as well.

use super::strings::{rtl, tr, trf};

pub const CSS: &str = include_str!("../../minion/minion.css");
pub const JS: &str = include_str!("../../minion/minion.js");
/// The page's icon: the logo with a browser window (branding/icon-minion.svg).
pub const ICON: &str = include_str!("../../minion/icon.svg");

/// Text for HTML: `& < > " '` as entities.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// A value for a URL's query: everything but `A-Z a-z 0-9 - _ . ~` percent-encoded.
pub fn enc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Binary units, as the app shows sizes: "4.63 GiB".
pub fn size_text(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let units = ["KiB", "MiB", "GiB", "TiB"];
    let mut v = n as f64 / 1024.0;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    let decimals = if v >= 100.0 {
        0
    } else if v >= 10.0 {
        1
    } else {
        2
    };
    format!("{v:.decimals$} {}", units[i])
}

/// Whole percent of `done` in `total` (0 when the total is unknown).
pub fn percent(done: u64, total: u64) -> u64 {
    (done.min(total) * 100).checked_div(total).unwrap_or(0)
}

/// The screens, in the order the top bar lists them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Nav {
    Home,
    Install,
    Collection,
    Queue,
    Games,
    Cheats,
    Payloads,
    Saves,
    Power,
    Language,
}

impl Nav {
    pub const ALL: [Nav; 10] = [
        Nav::Home,
        Nav::Install,
        Nav::Collection,
        Nav::Queue,
        Nav::Games,
        Nav::Cheats,
        Nav::Payloads,
        Nav::Saves,
        Nav::Power,
        Nav::Language,
    ];

    pub fn path(self) -> &'static str {
        match self {
            Nav::Home => "",
            Nav::Install => "/install",
            Nav::Collection => "/collection",
            Nav::Queue => "/queue",
            Nav::Games => "/games",
            Nav::Cheats => "/cheats",
            Nav::Payloads => "/payloads",
            Nav::Saves => "/saves",
            Nav::Power => "/power",
            Nav::Language => "/language",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Nav::Home => "minion_nav_home",
            Nav::Install => "minion_nav_install",
            Nav::Collection => "minion_nav_collection",
            Nav::Queue => "minion_nav_queue",
            Nav::Games => "minion_nav_games",
            Nav::Cheats => "minion_nav_cheats",
            Nav::Payloads => "minion_nav_payloads",
            Nav::Saves => "minion_nav_saves",
            Nav::Power => "minion_nav_power",
            Nav::Language => "minion_nav_language",
        }
    }
}

/// What a page needs to be drawn: its language and where Minion lives.
pub struct Frame<'a> {
    pub lang: &'a str,
    /// `<prefix>/minion`: the start of every link.
    pub root: &'a str,
}

/// The controller's button symbols drawn as small pictures: the PS4's browser has no font with
/// ✕, ○, △ or □, and showed an empty box (#156). For text already escaped, outside attributes.
const PAD_GLYPHS: [(&str, &str); 4] = [
    (
        "✕",
        r##"<svg class="pb" viewBox="0 0 20 20" role="img" aria-label="✕"><path d="M5 5L15 15M15 5L5 15" stroke="#8fc4ff" stroke-width="3" stroke-linecap="round"/></svg>"##,
    ),
    (
        "○",
        r##"<svg class="pb" viewBox="0 0 20 20" role="img" aria-label="○"><circle cx="10" cy="10" r="6" fill="none" stroke="#ff7b7b" stroke-width="3"/></svg>"##,
    ),
    (
        "△",
        r##"<svg class="pb" viewBox="0 0 20 20" role="img" aria-label="△"><path d="M10 4L16.5 15H3.5Z" fill="none" stroke="#5fd3a0" stroke-width="2.5" stroke-linejoin="round"/></svg>"##,
    ),
    (
        "□",
        r##"<svg class="pb" viewBox="0 0 20 20" role="img" aria-label="□"><rect x="4.5" y="4.5" width="11" height="11" fill="none" stroke="#f3a0d6" stroke-width="2.5"/></svg>"##,
    ),
];

#[cfg(test)]
#[test]
fn pad_glyphs_become_pictures() {
    let out = pad_glyphs("press ✕ or ○, △ □");
    assert_eq!(out.matches("<svg class=\"pb\"").count(), 4);
    assert!(!out.contains("press ✕"));
    assert_eq!(pad_glyphs("no symbols"), "no symbols");
}

pub fn pad_glyphs(escaped: &str) -> String {
    PAD_GLYPHS
        .iter()
        .fold(escaped.to_string(), |s, (k, v)| s.replace(k, v))
}

impl Frame<'_> {
    pub fn t(&self, key: &str) -> String {
        esc(&tr(self.lang, key))
    }

    pub fn tf(&self, key: &str, vars: &[(&str, &str)]) -> String {
        esc(&trf(self.lang, key, vars))
    }

    /// A link inside Minion: `path` starts with `/` (or is empty for Home).
    pub fn href(&self, path: &str) -> String {
        esc(&format!("{}{path}", self.root))
    }

    /// The whole page. `poll`: the address the script asks for progress, with the page's `sig`.
    pub fn page(&self, nav: Nav, title: &str, body: &str, poll: Option<(&str, &str)>) -> String {
        let mut links = String::new();
        for n in Nav::ALL {
            links.push_str(&format!(
                "<a href=\"{}\"{}>{}</a>",
                self.href(n.path()),
                if n == nav { " class=\"on\"" } else { "" },
                self.t(n.key())
            ));
        }
        let body_attrs = match poll {
            Some((url, sig)) => format!(
                " data-poll=\"{}\" data-sig=\"{}\"",
                self.href(url),
                esc(sig)
            ),
            None => String::new(),
        };
        format!(
            "<!DOCTYPE html>\n<html lang=\"{lang}\" dir=\"{dir}\"><head><meta charset=\"utf-8\">\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
             <title>{title} · {brand}</title>\
             <link rel=\"icon\" type=\"image/svg+xml\" href=\"{icon_url}\"><style>{css}</style></head>\
             <body{body_attrs}><div class=\"top\"><div class=\"brand\">{ICON}{brand}</div>\
             <div class=\"nav\">{links}</div></div><div class=\"main\" id=\"main\"><h1>{title}</h1>\
             {body}</div><div class=\"foot\">{controls}<br>{tip}<br>{footer}</div>\
             <script src=\"{js}\"></script></body></html>",
            lang = esc(self.lang),
            dir = if rtl(self.lang) { "rtl" } else { "ltr" },
            title = esc(title),
            brand = self.t("minion_title"),
            css = CSS,
            icon_url = self.href("/minion.svg"),
            controls = pad_glyphs(&self.t("minion_controls")),
            // How to come back in one press: a bookmark, or the PS4Upload Minion app.
            tip = self.t("minion_footer_tip"),
            footer =self.tf("minion_footer", &[("version", crate::VERSION)]),
            js = self.href("/minion.js"),
        )
    }
}

/// A button that posts `fields` (and the page's token) to `action`.
pub fn post_button(
    action: &str,
    token: &str,
    fields: &[(&str, &str)],
    label: &str,
    class: &str,
) -> String {
    let mut hidden = format!(
        "<input type=\"hidden\" name=\"t\" value=\"{}\">",
        esc(token)
    );
    for (k, v) in fields {
        hidden.push_str(&format!(
            "<input type=\"hidden\" name=\"{}\" value=\"{}\">",
            esc(k),
            esc(v)
        ));
    }
    format!(
        "<form method=\"post\" action=\"{}\">{hidden}<button type=\"submit\" class=\"{}\">{}</button></form>",
        esc(action),
        esc(class),
        esc(label)
    )
}

/// A link that looks like a button. `href` is already escaped.
pub fn link_button(href: &str, label: &str, class: &str) -> String {
    format!(
        "<a class=\"btn {}\" href=\"{href}\">{}</a>",
        esc(class),
        esc(label)
    )
}

/// A message box: `kind` is ok, warn, bad or "" (plain). `text` is already escaped.
pub fn note(kind: &str, text: &str) -> String {
    format!("<div class=\"note {}\">{text}</div>", esc(kind))
}

/// A progress bar; `id` names it for the script (`p-<id>`), "" for none.
pub fn bar(id: &str, pct: u64) -> String {
    let id = if id.is_empty() {
        String::new()
    } else {
        format!(" id=\"p-{}\"", esc(id))
    };
    format!(
        "<div class=\"bar\"><div class=\"fill\"{id} style=\"width:{}%\"></div></div>",
        pct.min(100)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_and_encodes() {
        assert_eq!(
            esc("<a href=\"x\">'&'</a>"),
            "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;"
        );
        assert_eq!(
            enc("remote://1/a b/ü.pkg"),
            "remote%3A%2F%2F1%2Fa%20b%2F%C3%BC.pkg"
        );
        assert_eq!(size_text(512), "512 B");
        assert_eq!(size_text(4_971_429_888), "4.63 GiB");
        assert_eq!(percent(5, 10), 50);
        assert_eq!(percent(20, 10), 100);
        assert_eq!(percent(1, 0), 0);
    }
}
