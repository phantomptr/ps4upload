//! The Collection's titles: every copy of a game, its updates and add-ons grouped by title ID,
//! with what the PS4 has of it, what to install next, and which copies are extra (the same
//! package twice, or an older version of one you have newer). Pure: no files, no network.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Serialize;

use crate::games::Game;
use crate::library::{cmp_version, status_on_ps4, Package};

/// Where a copy was found. Another kind of place is one more variant here; its copies join the
/// same grouping through [`Found`].
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// A folder on this computer the Collection watches.
    Folder,
    /// A folder on a saved network source (`remote://`): read-only, so its copies are never
    /// offered for removal.
    Source,
}

/// One package file found, before grouping.
#[derive(Debug, Clone)]
pub struct Found {
    pub pkg: Package,
    pub origin: Origin,
    /// The watched place it was found in (the folder's path).
    pub place: String,
    /// The place's position in the list: a copy in an earlier place is the one kept.
    pub place_rank: usize,
}

/// Why a copy is extra.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Extra {
    /// The same package (content ID, version and size) is kept elsewhere: safe to remove.
    Same,
    /// A newer version of it is kept: usually safe, but an older update may still be wanted.
    Older,
}

/// One copy of a package, in a title.
#[derive(Debug, Clone, Serialize)]
pub struct PkgCopy {
    #[serde(flatten)]
    pub pkg: Package,
    pub origin: Origin,
    /// The watched folder it was found in.
    pub place: String,
    /// How it relates to the PS4 (as the library scan says it); absent without a PS4.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_ps4: Option<&'static str>,
    /// The newest copy of its kind in the title (of its add-on, for an add-on).
    pub newest: bool,
    /// Why this copy is extra; absent when it is not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra: Option<Extra>,
    /// The copy kept in its place (when it is extra).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept: Option<String>,
    #[serde(skip)]
    place_rank: usize,
}

/// What the PS4 has of a title.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Installed {
    pub version: String,
    /// "internal" or "extended".
    pub location: String,
    pub size: u64,
    pub add_ons: usize,
    pub content_id: String,
    /// "YYYY-MM-DD HH:MM:SS" as the PS4 keeps it ("" when unknown).
    pub installed_at: String,
}

/// One add-on of a title: owned (a copy here), installed (on the PS4), or both.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AddOnRow {
    pub content_id: String,
    pub title: String,
    /// A copy of it is in the Collection.
    pub owned: bool,
    /// It is on the PS4; absent without a PS4.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed: Option<bool>,
}

/// A game package and an update newer than it: what Make package can merge into one.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MergePair {
    pub game: String,
    pub update: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Title {
    pub title_id: String,
    pub name: String,
    /// `game`, or `app` for an app installed on the PS4.
    pub kind: &'static str,
    /// `up_to_date`, `update_available`, `not_installed`, `needs_game` (only updates or add-ons
    /// here, and the game is not on the PS4), `on_ps4_only` (installed, no copy here), `unknown`
    /// (no PS4 to compare with).
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed: Option<Installed>,
    /// The newest version of the game you have here (game or update; "" when none says).
    pub newest_version: String,
    /// A copy here carries an icon.
    pub has_package_icon: bool,
    pub copies: Vec<PkgCopy>,
    pub add_ons: Vec<AddOnRow>,
    /// Add-ons here that are not on the PS4 (0 without a PS4).
    pub missing_add_ons: usize,
    /// All copies' size.
    pub size: u64,
    /// The size of the copies that are the same package as another (safe to remove).
    pub reclaimable: u64,
    /// What to install so the PS4 has the newest of everything here, in order (game first).
    pub install_next: Vec<String>,
    pub install_next_size: u64,
    /// A game and a newer update here that Make package can merge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merge: Option<MergePair>,
}

/// Newest first; versions that are not numbers compare as text.
fn ver_desc(a: &str, b: &str) -> Ordering {
    cmp_version(b, a).unwrap_or_else(|| b.cmp(a))
}

fn kind_rank(kind: &str) -> u8 {
    match kind {
        "game" => 0,
        "update" => 1,
        "addon" => 2,
        _ => 3,
    }
}

/// The key a set of identical packages shares.
fn same_key(p: &Package) -> Option<(String, String, String, u64)> {
    (!p.content_id.is_empty()).then(|| {
        (
            p.content_id.clone(),
            p.kind.clone(),
            p.version.clone(),
            p.size,
        )
    })
}

/// The newer-than key: copies with the same key and a lower version are older.
fn line_key(p: &Package) -> Option<String> {
    match p.kind.as_str() {
        "game" | "update" => Some(p.kind.clone()),
        "addon" if !p.content_id.is_empty() => Some(format!("addon:{}", p.content_id)),
        _ => None,
    }
}

/// Marks extra copies in one title's copies (sorted: kind, newest first, earlier place, path).
fn mark_extras(copies: &mut [PkgCopy]) {
    let mut first_same: HashMap<(String, String, String, u64), String> = HashMap::new();
    for c in copies.iter_mut() {
        if c.pkg.folder {
            continue;
        }
        if let Some(k) = same_key(&c.pkg) {
            match first_same.get(&k) {
                Some(keep) => {
                    c.extra = Some(Extra::Same);
                    c.kept = Some(keep.clone());
                }
                None => {
                    first_same.insert(k, c.pkg.path.clone());
                }
            }
        }
    }
    let mut newest: HashMap<String, (String, String)> = HashMap::new();
    for c in copies.iter_mut() {
        if c.extra.is_some() || c.pkg.folder {
            continue;
        }
        let Some(line) = line_key(&c.pkg) else {
            continue;
        };
        match newest.get(&line) {
            None => {
                newest.insert(line, (c.pkg.version.clone(), c.pkg.path.clone()));
                c.newest = true;
            }
            Some((v, keep)) => {
                if cmp_version(v, &c.pkg.version) == Some(Ordering::Greater) {
                    c.extra = Some(Extra::Older);
                    c.kept = Some(keep.clone());
                }
            }
        }
    }
}

/// What to install so the PS4 has the newest of everything here.
fn install_next(copies: &[PkgCopy], installed: bool) -> Vec<String> {
    // A game folder is not installed as it is.
    let usable = |c: &&PkgCopy| c.extra.is_none() && c.newest && !c.pkg.folder;
    let mut out = Vec::new();
    let game = copies.iter().filter(usable).find(|c| c.pkg.kind == "game");
    let update = copies
        .iter()
        .filter(usable)
        .find(|c| c.pkg.kind == "update");
    if installed {
        if let Some(u) = update.filter(|u| u.on_ps4 == Some("newer")) {
            out.push(u.pkg.path.clone());
        }
    } else {
        let Some(g) = game else {
            return out;
        };
        out.push(g.pkg.path.clone());
        if let Some(u) = update
            .filter(|u| cmp_version(&u.pkg.version, &g.pkg.version) == Some(Ordering::Greater))
        {
            out.push(u.pkg.path.clone());
        }
    }
    for c in copies
        .iter()
        .filter(usable)
        .filter(|c| c.pkg.kind == "addon")
    {
        if !installed || c.on_ps4 == Some("not_installed") {
            out.push(c.pkg.path.clone());
        }
    }
    out
}

/// The titles: copies grouped by title ID (a copy without one is its own title, keyed by its
/// path), joined with the PS4's games list when there is one (`ps4`). Installed games with no copy
/// here are titles too. Sorted by name.
pub fn titles(found: Vec<Found>, ps4: Option<&[Game]>) -> Vec<Title> {
    let mut groups: BTreeMap<String, Vec<PkgCopy>> = BTreeMap::new();
    let mut seen = HashSet::new();
    for f in found {
        if !seen.insert(f.pkg.path.clone()) {
            continue;
        }
        let key = if f.pkg.title_id.is_empty() {
            f.pkg.path.clone()
        } else {
            f.pkg.title_id.clone()
        };
        let on_ps4 = ps4.map(|g| status_on_ps4(&f.pkg, g));
        groups.entry(key).or_default().push(PkgCopy {
            pkg: f.pkg,
            origin: f.origin,
            place: f.place,
            on_ps4,
            newest: false,
            extra: None,
            kept: None,
            place_rank: f.place_rank,
        });
    }
    let by_id: HashMap<&str, &Game> = ps4
        .unwrap_or_default()
        .iter()
        .map(|g| (g.title_id.as_str(), g))
        .collect();
    let mut out = Vec::new();
    for (key, mut copies) in groups {
        // Games and updates sort by version alone (their content IDs may differ by region
        // suffix); add-ons stay together by content ID.
        copies.sort_by(|a, b| {
            let same_line = a.pkg.kind == b.pkg.kind && a.pkg.kind != "addon";
            kind_rank(&a.pkg.kind)
                .cmp(&kind_rank(&b.pkg.kind))
                .then_with(|| {
                    if same_line {
                        Ordering::Equal
                    } else {
                        a.pkg.content_id.cmp(&b.pkg.content_id)
                    }
                })
                .then_with(|| ver_desc(&a.pkg.version, &b.pkg.version))
                .then_with(|| a.place_rank.cmp(&b.place_rank))
                .then_with(|| a.pkg.path.cmp(&b.pkg.path))
        });
        mark_extras(&mut copies);
        let title_id = copies[0].pkg.title_id.clone();
        let game = (!title_id.is_empty())
            .then(|| by_id.get(title_id.as_str()).copied())
            .flatten();
        out.push(make_title(key, title_id, copies, game, ps4.is_some()));
    }
    // Installed games (and apps) with no copy here.
    let have: HashSet<String> = out.iter().map(|t| t.title_id.clone()).collect();
    for g in ps4.unwrap_or_default() {
        if !have.contains(&g.title_id) {
            out.push(make_title(
                g.title_id.clone(),
                g.title_id.clone(),
                Vec::new(),
                Some(g),
                true,
            ));
        }
    }
    out.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.title_id.cmp(&b.title_id))
    });
    out
}

fn make_title(
    key: String,
    title_id: String,
    copies: Vec<PkgCopy>,
    game: Option<&Game>,
    with_ps4: bool,
) -> Title {
    let named = |kind: &str| {
        copies
            .iter()
            .find(|c| (kind.is_empty() || c.pkg.kind == kind) && !c.pkg.title.is_empty())
            .map(|c| c.pkg.title.clone())
    };
    let name = named("game")
        .or_else(|| game.map(|g| g.name.clone()).filter(|n| !n.is_empty()))
        .or_else(|| named("update"))
        .or_else(|| named(""))
        .unwrap_or_else(|| {
            if title_id.is_empty() {
                copies.first().map(|c| c.pkg.file.clone()).unwrap_or(key)
            } else {
                title_id.clone()
            }
        });
    let newest_version = copies
        .iter()
        .filter(|c| matches!(c.pkg.kind.as_str(), "game" | "update") && !c.pkg.version.is_empty())
        .map(|c| c.pkg.version.clone())
        .min_by(|a, b| ver_desc(a, b))
        .unwrap_or_default();
    // Add-ons: the ones here, then the PS4's others.
    let mut add_ons: Vec<AddOnRow> = Vec::new();
    for c in copies.iter().filter(|c| c.pkg.kind == "addon") {
        if add_ons.iter().any(|a| a.content_id == c.pkg.content_id) {
            continue;
        }
        add_ons.push(AddOnRow {
            content_id: c.pkg.content_id.clone(),
            title: c.pkg.title.clone(),
            owned: true,
            installed: with_ps4.then(|| {
                game.is_some_and(|g| g.add_ons.iter().any(|a| a.content_id == c.pkg.content_id))
            }),
        });
    }
    if let Some(g) = game {
        for a in &g.add_ons {
            if !add_ons.iter().any(|r| r.content_id == a.content_id) {
                add_ons.push(AddOnRow {
                    content_id: a.content_id.clone(),
                    title: a.title.clone(),
                    owned: false,
                    installed: Some(true),
                });
            }
        }
    }
    let missing_add_ons = if game.is_some() {
        add_ons
            .iter()
            .filter(|a| a.owned && a.installed == Some(false))
            .count()
    } else {
        0
    };
    let has_game_copy = copies.iter().any(|c| c.pkg.kind == "game" && !c.pkg.folder);
    let update_newer = copies
        .iter()
        .any(|c| c.extra.is_none() && c.on_ps4 == Some("newer"));
    let state = match (with_ps4, game) {
        (false, _) => "unknown",
        (true, Some(_)) if copies.is_empty() => "on_ps4_only",
        (true, Some(_)) if update_newer => "update_available",
        (true, Some(_)) => "up_to_date",
        (true, None) if has_game_copy || copies.iter().any(|c| c.pkg.folder) => "not_installed",
        (true, None) => "needs_game",
    };
    let install_next = if with_ps4 {
        install_next(&copies, game.is_some())
    } else {
        Vec::new()
    };
    let install_next_size = install_next
        .iter()
        .filter_map(|p| copies.iter().find(|c| &c.pkg.path == p))
        .map(|c| c.pkg.size)
        .sum();
    let merge = {
        let g = copies
            .iter()
            .find(|c| c.pkg.kind == "game" && c.newest && c.extra.is_none());
        let u = copies
            .iter()
            .find(|c| c.pkg.kind == "update" && c.newest && c.extra.is_none());
        match (g, u) {
            (Some(g), Some(u))
                if cmp_version(&u.pkg.version, &g.pkg.version) == Some(Ordering::Greater) =>
            {
                Some(MergePair {
                    game: g.pkg.path.clone(),
                    update: u.pkg.path.clone(),
                    version: u.pkg.version.clone(),
                })
            }
            _ => None,
        }
    };
    Title {
        title_id,
        name,
        kind: match game {
            Some(g) if g.kind == "app" => "app",
            _ => "game",
        },
        state,
        installed: game.map(|g| Installed {
            version: g.version.clone(),
            location: g.location.clone(),
            size: g.size,
            add_ons: g.add_ons.len(),
            content_id: g.content_id.clone(),
            installed_at: g.installed_at.clone(),
        }),
        newest_version,
        has_package_icon: copies.iter().any(|c| c.pkg.has_icon),
        size: copies.iter().map(|c| c.pkg.size).sum(),
        reclaimable: copies
            .iter()
            .filter(|c| c.extra == Some(Extra::Same) && removable(c, &copies))
            .map(|c| c.pkg.size)
            .sum(),
        copies,
        add_ons,
        missing_add_ons,
        install_next,
        install_next_size,
        merge,
    }
}

/// An extra copy that may be removed: it is on this computer, and so is the copy kept.
fn removable(c: &PkgCopy, copies: &[PkgCopy]) -> bool {
    c.origin == Origin::Folder
        && !c.pkg.folder
        && c.kept.as_ref().is_some_and(|keep| {
            copies
                .iter()
                .any(|k| &k.pkg.path == keep && k.origin == Origin::Folder)
        })
}

/// One set of extra copies: the copy kept and the ones that could go.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExtraSet {
    pub title_id: String,
    pub name: String,
    pub kind: String,
    pub reason: Extra,
    pub keep: String,
    pub keep_version: String,
    pub extra: Vec<ExtraCopy>,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExtraCopy {
    pub path: String,
    pub version: String,
    pub size: u64,
}

/// The extra copies of every title, one set per copy kept and reason; same-package sets first.
pub fn extra_sets(titles: &[Title]) -> Vec<ExtraSet> {
    let mut out: Vec<ExtraSet> = Vec::new();
    for t in titles {
        for c in &t.copies {
            let (Some(reason), Some(keep)) = (c.extra, c.kept.as_ref()) else {
                continue;
            };
            if !removable(c, &t.copies) {
                continue;
            }
            let item = ExtraCopy {
                path: c.pkg.path.clone(),
                version: c.pkg.version.clone(),
                size: c.pkg.size,
            };
            if let Some(s) = out
                .iter_mut()
                .find(|s| &s.keep == keep && s.reason == reason)
            {
                s.bytes += item.size;
                s.extra.push(item);
                continue;
            }
            let keep_version = t
                .copies
                .iter()
                .find(|k| &k.pkg.path == keep)
                .map(|k| k.pkg.version.clone())
                .unwrap_or_default();
            out.push(ExtraSet {
                title_id: t.title_id.clone(),
                name: t.name.clone(),
                kind: c.pkg.kind.clone(),
                reason,
                keep: keep.clone(),
                keep_version,
                bytes: item.size,
                extra: vec![item],
            });
        }
    }
    out.sort_by_key(|s| (s.reason != Extra::Same, s.name.to_lowercase()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::AddOn;

    fn pkg(path: &str, kind: &str, tid: &str, ver: &str, cid: &str, size: u64) -> Package {
        Package {
            path: path.into(),
            file: path.rsplit('/').next().unwrap().into(),
            size,
            content_id: cid.into(),
            title_id: tid.into(),
            title: if kind == "addon" {
                "Costume".into()
            } else {
                "Resident Evil 2".into()
            },
            kind: kind.into(),
            version: ver.into(),
            has_icon: kind == "game",
            ..Default::default()
        }
    }

    fn found(p: Package, rank: usize) -> Found {
        Found {
            pkg: p,
            origin: Origin::Folder,
            place: format!("/f{rank}"),
            place_rank: rank,
        }
    }

    const GAME: &str = "UP0102-CUSA33878_00-RE2GAME000000000";
    const DLC: &str = "UP0102-CUSA33878_00-RE2COSTUME000000";

    fn ps4(version: &str, add_ons: &[&str]) -> Vec<Game> {
        vec![
            Game {
                title_id: "CUSA33878".into(),
                name: "RE2 (PS4 name)".into(),
                content_id: GAME.into(),
                version: version.into(),
                kind: "game".into(),
                category: "gd".into(),
                size: 30,
                installed_at: String::new(),
                location: "internal".into(),
                add_ons: add_ons
                    .iter()
                    .map(|c| AddOn {
                        content_id: (*c).into(),
                        title: "On PS4".into(),
                    })
                    .collect(),
            },
            Game {
                title_id: "CUSA00127".into(),
                name: "Netflix".into(),
                content_id: String::new(),
                version: "01.00".into(),
                kind: "app".into(),
                category: "gd".into(),
                size: 1,
                installed_at: String::new(),
                location: "internal".into(),
                add_ons: vec![],
            },
            Game {
                title_id: "CUSA07211".into(),
                name: "Only On PS4".into(),
                content_id: String::new(),
                version: "01.03".into(),
                kind: "game".into(),
                category: "gd".into(),
                size: 5,
                installed_at: String::new(),
                location: "extended".into(),
                add_ons: vec![],
            },
        ]
    }

    fn sample() -> Vec<Found> {
        vec![
            found(
                pkg("/f0/re2.pkg", "game", "CUSA33878", "01.00", GAME, 100),
                0,
            ),
            // The same game package again in a second folder.
            found(
                pkg("/f1/re2 copy.pkg", "game", "CUSA33878", "01.00", GAME, 100),
                1,
            ),
            found(
                pkg("/f0/re2-u4.pkg", "update", "CUSA33878", "01.04", GAME, 10),
                0,
            ),
            found(
                pkg("/f1/re2-u9.pkg", "update", "CUSA33878", "01.09", GAME, 12),
                1,
            ),
            found(pkg("/f0/dlc.pkg", "addon", "CUSA33878", "01.00", DLC, 3), 0),
            found(
                pkg("/f0/other.pkg", "game", "CUSA00001", "01.00", "UP-X", 7),
                0,
            ),
        ]
    }

    #[test]
    fn grouped_with_extras_marked() {
        let t = titles(sample(), None);
        assert_eq!(t.len(), 2);
        let re2 = t.iter().find(|t| t.title_id == "CUSA33878").unwrap();
        assert_eq!(re2.name, "Resident Evil 2");
        assert_eq!(re2.state, "unknown");
        assert_eq!(re2.newest_version, "01.09");
        let paths: Vec<_> = re2.copies.iter().map(|c| c.pkg.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "/f0/re2.pkg",
                "/f1/re2 copy.pkg",
                "/f1/re2-u9.pkg",
                "/f0/re2-u4.pkg",
                "/f0/dlc.pkg"
            ]
        );
        let by = |p: &str| re2.copies.iter().find(|c| c.pkg.path == p).unwrap();
        assert_eq!(by("/f1/re2 copy.pkg").extra, Some(Extra::Same));
        assert_eq!(by("/f1/re2 copy.pkg").kept.as_deref(), Some("/f0/re2.pkg"));
        assert_eq!(by("/f0/re2-u4.pkg").extra, Some(Extra::Older));
        assert!(by("/f1/re2-u9.pkg").newest && by("/f0/re2.pkg").newest);
        assert_eq!(re2.reclaimable, 100, "only same-package copies count");
        assert_eq!(re2.size, 225);
        assert!(re2.install_next.is_empty(), "nothing to say without a PS4");
        assert_eq!(
            re2.merge,
            Some(MergePair {
                game: "/f0/re2.pkg".into(),
                update: "/f1/re2-u9.pkg".into(),
                version: "01.09".into()
            })
        );
        let sets = extra_sets(&t);
        assert_eq!(sets.len(), 2);
        assert_eq!(sets[0].reason, Extra::Same);
        assert_eq!(sets[0].keep, "/f0/re2.pkg");
        assert_eq!(sets[1].reason, Extra::Older);
        assert_eq!(sets[1].keep, "/f1/re2-u9.pkg");
        assert_eq!(sets[1].keep_version, "01.09");
        assert_eq!(sets[1].extra[0].path, "/f0/re2-u4.pkg");
    }

    #[test]
    fn compared_with_the_ps4() {
        let games = ps4("01.04", &[]);
        let t = titles(sample(), Some(&games));
        let names: Vec<_> = t.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Netflix",
                "Only On PS4",
                "Resident Evil 2",
                "Resident Evil 2"
            ]
        );
        // Netflix is an app, and says so.
        let kinds: Vec<_> = t.iter().map(|t| t.kind).collect();
        assert_eq!(kinds, ["app", "game", "game", "game"]);
        let re2 = t.iter().find(|t| t.title_id == "CUSA33878").unwrap();
        assert_eq!(re2.state, "update_available");
        assert_eq!(re2.installed.as_ref().unwrap().version, "01.04");
        assert_eq!(re2.missing_add_ons, 1);
        assert_eq!(re2.install_next, ["/f1/re2-u9.pkg", "/f0/dlc.pkg"]);
        assert_eq!(re2.install_next_size, 15);
        let only = t.iter().find(|t| t.title_id == "CUSA07211").unwrap();
        assert_eq!(only.state, "on_ps4_only");
        assert!(only.copies.is_empty());
        assert_eq!(only.installed.as_ref().unwrap().location, "extended");
        let other = t.iter().find(|t| t.title_id == "CUSA00001").unwrap();
        assert_eq!(other.state, "not_installed");
        assert_eq!(other.install_next, ["/f0/other.pkg"]);

        // Up to date, with its add-on on the PS4 and another add-on only there.
        let games = ps4("01.09", &[DLC, "UP-ONLY-THERE"]);
        let t = titles(sample(), Some(&games));
        let re2 = t.iter().find(|t| t.title_id == "CUSA33878").unwrap();
        assert_eq!(re2.state, "up_to_date");
        assert!(re2.install_next.is_empty());
        assert_eq!(re2.missing_add_ons, 0);
        assert_eq!(re2.add_ons.len(), 2);
        assert!(re2.add_ons[0].owned && re2.add_ons[0].installed == Some(true));
        assert!(!re2.add_ons[1].owned);
    }

    #[test]
    fn not_installed_installs_game_then_newest_update() {
        let t = titles(sample(), Some(&[]));
        let re2 = t.iter().find(|t| t.title_id == "CUSA33878").unwrap();
        assert_eq!(re2.state, "not_installed");
        assert_eq!(
            re2.install_next,
            ["/f0/re2.pkg", "/f1/re2-u9.pkg", "/f0/dlc.pkg"]
        );
        // Only an update here, the game not on the PS4.
        let only_update = vec![found(
            pkg("/f0/u.pkg", "update", "CUSA33878", "01.09", GAME, 1),
            0,
        )];
        let t = titles(only_update, Some(&[]));
        assert_eq!(t[0].state, "needs_game");
        assert!(t[0].install_next.is_empty());
        assert!(t[0].merge.is_none());
    }

    #[test]
    fn a_copy_without_a_title_id_is_its_own_title() {
        let mut p = pkg("/f0/odd.pkg", "other", "", "", "", 4);
        p.title = String::new();
        let t = titles(vec![found(p, 0)], None);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].name, "odd.pkg");
        assert_eq!(t[0].title_id, "");
    }

    #[test]
    fn copies_on_a_network_source_are_never_offered_for_removal() {
        let mut net = found(
            pkg(
                "remote://nas/games/re2.pkg",
                "game",
                "CUSA33878",
                "01.00",
                GAME,
                100,
            ),
            0,
        );
        net.origin = Origin::Source;
        // The copy kept is on the source: the one here is not offered either.
        let here = found(
            pkg("/f1/re2.pkg", "game", "CUSA33878", "01.00", GAME, 100),
            1,
        );
        let t = titles(vec![net.clone(), here.clone()], None);
        assert_eq!(t[0].copies[1].extra, Some(Extra::Same));
        assert_eq!(t[0].reclaimable, 0, "the copy kept is not here");
        assert!(extra_sets(&t).is_empty());
        // Kept here, extra on the source: shown as extra, not offered, not counted.
        net.place_rank = 2;
        let t = titles(vec![net, here], None);
        assert_eq!(t[0].copies[1].origin, Origin::Source);
        assert_eq!(t[0].copies[1].extra, Some(Extra::Same));
        assert_eq!(t[0].reclaimable, 0);
        assert!(extra_sets(&t).is_empty());
    }

    #[test]
    fn a_game_folder_is_a_copy_that_is_neither_installed_nor_extra() {
        let mut p = pkg("/f0/CUSA33878-app", "game", "CUSA33878", "01.09", GAME, 500);
        p.folder = true;
        let g = pkg("/f1/re2.pkg", "game", "CUSA33878", "01.00", GAME, 100);
        // Alone: not on the PS4, and nothing to install until a package is made of it.
        let t = titles(vec![found(p.clone(), 0)], Some(&[]));
        assert_eq!(t[0].state, "not_installed");
        assert!(t[0].install_next.is_empty());
        // Beside the package: that one is installed, and is not "older" than the folder.
        let t = titles(vec![found(p, 0), found(g, 1)], Some(&[]));
        assert_eq!(t[0].install_next, ["/f1/re2.pkg"]);
        assert!(t[0].copies.iter().all(|c| c.extra.is_none()));
        assert!(extra_sets(&t).is_empty());
    }

    #[test]
    fn a_path_found_twice_counts_once() {
        let p = pkg("/f0/re2.pkg", "game", "CUSA33878", "01.00", GAME, 100);
        let t = titles(vec![found(p.clone(), 0), found(p, 1)], None);
        assert_eq!(t[0].copies.len(), 1);
        assert_eq!(t[0].reclaimable, 0);
    }
}
