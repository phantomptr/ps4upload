//! Backup & Restore › Match another PS4: what one PS4 has that another does not, and copying it
//! across. Nothing on the other PS4 is replaced or deleted: every game and save is looked for there
//! again right before it goes.
//!
//! **Games.** A PS4 keeps an installed game's whole package, so the other PS4's own installer can
//! take it from there, through this computer (`console_source`, Stream & install). That works for
//! packages any PS4 with GoldHEN can use; one from the store stays locked to the PS4 that
//! downloaded it. Which one it is, the package itself tells ([`console_source::works_anywhere`]).
//! What is not known to work is listed to install again (`install_again`), never copied.
//!
//! **Saves.** A save loads for the account it was made with, so each user's go to the user with the
//! same account. The helper writes a save only into a folder the PS4 made itself (the game was
//! played there and saved): there the slots that user does not have can be copied. For a game that
//! user never saved in, a USB drive in the other PS4 takes them, in the layout of the PS4's own
//! copy to USB: Settings on the PS4 brings them in.
//!
//! - `GET /api/ps4/match?addr=&to=` compares. Changes nothing.
//! - a game goes on the queue of the other PS4: `POST /api/queue {addr: <to>, kind: "install",
//!   request: {src: "ps4://..."}}`, the `src` of each of its packages in the order given.
//! - `POST /api/ps4/match/saves {addr, to, title_id, user}` copies the slots that are missing.
//! - `POST /api/ps4/match/saves/usb {addr, to, title_id, user, usb}` puts a save on a drive.
//!
//! Not tested between two PS4s yet.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures_util::StreamExt;
use ps4upload_ava1::copy::{FROM_GONE, TO_GONE};
use ps4upload_ava1::{gen, Client};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::console_copy::{one_ps4, side_err};
use crate::console_source::{self, ConsoleSource, What, ROOTS};
use crate::games::Game;
use crate::library::Package;
use crate::pkg_host::{SourcePkg, Src};
use crate::save_pairs as pairs;
use crate::saves::{Save, TitleSaves};
use crate::saves_usb::{self, USB_SAVES};
use crate::{api_err, ava1_err, AppState};

/// Games whose packages are read at once.
const AT_ONCE: usize = 4;
/// Packages are read for this long; what is left then is listed as not looked at.
const READ_FOR: Duration = Duration::from_secs(120);
/// Kept free on the drive a save goes to, beyond the save.
const SPARE: u64 = 64 << 20;
/// An update or add-on waits this long for its game, which the PS4 calls done a moment before it
/// is in place.
const GAME_WAIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 60 });
const GAME_LOOK: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 2000 });

/// Why a package cannot be copied.
const LOCKED: &str = "locked";
const NOT_FOUND: &str = "not_found";
const INCOMPLETE: &str = "incomplete";
const UNREADABLE: &str = "unreadable";
const FIRMWARE: &str = "firmware";

fn bad(m: &str) -> Box<Response> {
    Box::new(api_err(StatusCode::BAD_REQUEST, "bad_request", m))
}

/// The answer to installing over something with a copy from another PS4.
pub(crate) fn never_replaces() -> Response {
    api_err(
        StatusCode::CONFLICT,
        "exists",
        "a copy from another PS4 never replaces what is there",
    )
}

/// The two PS4s of a request: not one PS4 by two addresses.
async fn two(
    st: &AppState,
    addr: Option<String>,
    to: Option<String>,
) -> Result<(Arc<Client>, String, String), Box<Response>> {
    let from = crate::need_addr(addr).ok_or_else(|| Box::new(crate::missing_addr()))?;
    let to = crate::given_addr(to).ok_or_else(|| bad("to is the other PS4's address"))?;
    let c = st
        .client
        .clone()
        .ok_or_else(|| Box::new(crate::no_client()))?;
    let host = ps4upload_ava1::client::host_of;
    if host(&from).eq_ignore_ascii_case(&host(&to)) {
        return Err(bad("to is another PS4"));
    }
    // Which of the two does not answer is said, before anything slow.
    for (a, gone) in [(&to, TO_GONE), (&from, FROM_GONE)] {
        if let Err(e) = c.node_status(a).await {
            return Err(Box::new(side_err(&e, gone)));
        }
    }
    if one_ps4(&c, &from, &to).await {
        return Err(bad("to is another PS4"));
    }
    Ok((c, from, to))
}

/// What is in a folder; nothing for one that is not there.
async fn listed(c: &Client, addr: &str, dir: &str) -> Result<Vec<gen::FsEntry>, ava1::Ava1Error> {
    match crate::saves::list_entries(c, addr, dir).await {
        Err(e) if crate::is_missing(&e) => Ok(Vec::new()),
        r => r,
    }
}

fn is_pkg(e: &gen::FsEntry) -> bool {
    e.kind == gen::ENTRY_FILE && e.name.to_ascii_lowercase().ends_with(".pkg")
}

/// The packages of `title` a PS4 has as `what`: (path, size, time), an add-on's by its folder.
async fn packages_of(
    c: &Client,
    addr: &str,
    title: &str,
    what: What,
) -> Result<Vec<(String, u64, u64)>, ava1::Ava1Error> {
    let mut out = Vec::new();
    for root in ROOTS {
        let dir = format!("{root}{}/{title}", what.folder());
        let mut folders = vec![dir.clone()];
        if what == What::AddOn {
            let labels = listed(c, addr, &dir).await?;
            folders = labels
                .iter()
                .filter(|e| e.kind == gen::ENTRY_DIR)
                .map(|e| format!("{dir}/{}", e.name))
                .collect();
        }
        for f in folders {
            for e in listed(c, addr, &f).await?.iter().filter(|e| is_pkg(e)) {
                out.push((format!("{f}/{}", e.name), e.size, e.mtime.unwrap_or(0)));
            }
        }
    }
    Ok(out)
}

// ---- comparing ----

/// One package of a game that can be copied.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Part {
    /// What the queue installs it from.
    pub src: String,
    pub kind: &'static str,
    pub title: String,
    pub version: String,
    pub size: u64,
}

/// One that has to be installed again.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct LeftOut {
    pub kind: &'static str,
    pub title: String,
    pub why: &'static str,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct MissingGame {
    pub title_id: String,
    pub name: String,
    /// `copy`, or `install_again` (`why`: `locked`, `not_found`, `incomplete`, `unreadable`,
    /// `firmware`, `not_looked_at`).
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<&'static str>,
    /// All of `packages`.
    pub size: u64,
    /// The game, its update, its add-ons: the order they are installed in.
    pub packages: Vec<Part>,
    pub left_out: Vec<LeftOut>,
}

/// "9.00" as numbers.
fn firmware(v: &str) -> Option<(u32, u32)> {
    let (a, b) = v.trim().split_once('.')?;
    Some((a.parse().ok()?, b.get(..2).unwrap_or(b).parse().ok()?))
}

/// Whether a PS4 on `has` runs what needs `needs`. What is not known is not held against it: the
/// PS4's installer has the last word.
fn runs_on(needs: &str, has: &str) -> bool {
    match (firmware(needs), firmware(has)) {
        (Some(n), Some(h)) => h >= n,
        _ => true,
    }
}

/// An installed package, read and found to be one the PS4 `to` (on firmware `fw`) can install.
struct Usable {
    file: Arc<ConsoleSource>,
    package: Package,
}

/// Reads the package at `path` on `from`: Err is why it cannot be copied.
async fn look_at(
    st: &AppState,
    c: &Arc<Client>,
    from: &str,
    path: &str,
    what: What,
    fw: &str,
) -> Result<Usable, &'static str> {
    let src = console_source::link(from, path);
    let named = console_source::parse(&src).ok_or(UNREADABLE)?;
    let open = ConsoleSource::open(c.clone(), from, path).await;
    let file = Arc::new(open.map_err(|e| {
        if crate::is_missing(&e) {
            NOT_FOUND
        } else {
            UNREADABLE
        }
    })?);
    let package =
        crate::library::console_package(&st.library, &src, file.stamp(), path, file.clone())
            .await
            .map_err(|_| UNREADABLE)?;
    if package.incomplete {
        return Err(INCOMPLETE);
    }
    // What its folder says it is: a package of something else there is not understood.
    if package.title_id != named.title_id
        || package.kind != what.kind()
        || package.content_type.is_empty()
    {
        return Err(UNREADABLE);
    }
    match console_source::works_anywhere(file.clone(), package.content_id.clone()).await {
        Ok(true) => {}
        Ok(false) => return Err(LOCKED),
        Err(_) => return Err(UNREADABLE),
    }
    if !runs_on(&package.system_ver, fw) {
        return Err(FIRMWARE);
    }
    Ok(Usable { file, package })
}

/// A game `to` does not have, its packages looked at.
async fn game(
    st: &AppState,
    c: &Arc<Client>,
    from: &str,
    g: &Game,
    fw: &str,
    until: tokio::time::Instant,
) -> MissingGame {
    let mut out = MissingGame {
        title_id: g.title_id.clone(),
        name: if g.name.is_empty() {
            g.title_id.clone()
        } else {
            g.name.clone()
        },
        state: "install_again",
        why: None,
        size: 0,
        packages: Vec::new(),
        left_out: Vec::new(),
    };
    for what in [What::Game, What::Update, What::AddOn] {
        let late = tokio::time::Instant::now() >= until;
        let found = if late {
            Err("not_looked_at")
        } else {
            packages_of(c, from, &g.title_id, what)
                .await
                .map_err(|_| UNREADABLE)
        };
        let paths = match found {
            // One file is the game; two are something this does not know.
            Ok(p) if what != What::AddOn && p.len() > 1 => Err(UNREADABLE),
            Ok(p) if what == What::Game && p.is_empty() => Err(NOT_FOUND),
            r => r,
        };
        let paths = match paths {
            Ok(p) => p,
            Err(why) if what == What::Game => {
                out.why = Some(why);
                return out;
            }
            Err(why) => {
                out.left_out.push(LeftOut {
                    kind: what.kind(),
                    title: String::new(),
                    why,
                });
                continue;
            }
        };
        for (path, _, _) in paths {
            match look_at(st, c, from, &path, what, fw).await {
                Ok(u) => {
                    out.size += u.package.size;
                    out.packages.push(Part {
                        src: console_source::link(from, &path),
                        kind: what.kind(),
                        title: u.package.title,
                        version: u.package.version,
                        size: u.package.size,
                    });
                }
                Err(why) if what == What::Game => {
                    out.why = Some(why);
                    return out;
                }
                Err(why) => {
                    // An add-on's name is on the PS4's own list, by the end of its content ID.
                    let label = path.rsplit('/').nth(1).unwrap_or_default();
                    let title = g
                        .add_ons
                        .iter()
                        .find(|a| what == What::AddOn && a.content_id.ends_with(label))
                        .map(|a| a.title.clone())
                        .unwrap_or_default();
                    out.left_out.push(LeftOut {
                        kind: what.kind(),
                        title,
                        why,
                    });
                }
            }
        }
    }
    out.state = "copy";
    out
}

/// A user of the first PS4 and the one on the other with the same account.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct UserPair {
    pub user: String,
    pub name: String,
    pub to_user: Option<String>,
    pub to_name: Option<String>,
}

/// A save the other PS4's user does not have.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct MissingSave {
    pub title_id: String,
    pub user: String,
    /// `copy` (its slots can be written there), `first_save` (that user never saved in this game
    /// there: a USB drive takes it) or `no_user` (no user there has the same account).
    pub state: &'static str,
    /// The slots that are not there.
    pub slots: Vec<String>,
    pub size: u64,
}

/// The whole saves of `t`, without the PS4's own backup copies.
fn own(t: &TitleSaves) -> impl Iterator<Item = &Save> {
    t.saves
        .iter()
        .filter(|s| s.complete && !s.name.starts_with("sce_bu_"))
}

/// The slots of `from` that `to` has nothing of, not even half. (`to` is one user's save folder.)
fn new_slots(from: &TitleSaves, to: Option<&TitleSaves>) -> Vec<Save> {
    own(from)
        .filter(|s| !to.is_some_and(|t| t.saves.iter().any(|o| o.name == s.name)))
        .cloned()
        .collect()
}

pub fn missing_saves(
    from: &[TitleSaves],
    to: &[TitleSaves],
    users: &[(String, Option<String>)],
) -> Vec<MissingSave> {
    let mut out: Vec<MissingSave> = from
        .iter()
        .filter_map(|t| {
            let pair = users.iter().find(|(u, _)| *u == t.user)?;
            let there = pair
                .1
                .as_ref()
                .and_then(|u| to.iter().find(|o| o.user == *u && o.title_id == t.title_id));
            let slots = new_slots(t, there);
            (!slots.is_empty()).then(|| MissingSave {
                title_id: t.title_id.clone(),
                user: t.user.clone(),
                state: match (&pair.1, there) {
                    (None, _) => "no_user",
                    (Some(_), None) => "first_save",
                    (Some(_), Some(_)) => "copy",
                },
                size: slots.iter().map(|s| s.size).sum(),
                slots: slots.into_iter().map(|s| s.name).collect(),
            })
        })
        .collect();
    out.sort_by(|a, b| (&a.title_id, &a.user).cmp(&(&b.title_id, &b.user)));
    out
}

/// The PS4's users: folder, name, account.
async fn users(
    c: &Client,
    addr: &str,
) -> Result<Vec<(String, String, Option<String>)>, ava1::Ava1Error> {
    let raw = c
        .call(
            addr,
            gen::METHOD_USER_LIST,
            b"{}",
            ps4upload_ava1::CALL_TIMEOUT,
        )
        .await?;
    let v: Value = serde_json::from_slice(&raw).unwrap_or_default();
    let names = v["users"].as_array().cloned().unwrap_or_default();
    Ok(saves_usb::users_from(&v)
        .into_iter()
        .map(|(folder, account)| {
            let name = names
                .iter()
                .find(|u| {
                    u["user_id"]
                        .as_i64()
                        .is_some_and(|id| format!("{:08x}", id as u32) == folder)
                })
                .and_then(|u| u["name"].as_str())
                .unwrap_or_default();
            (folder, name.to_string(), account)
        })
        .collect())
}

/// Every save on a PS4, or those of one game; none where nobody has a folder yet.
async fn saves_on(
    c: &Client,
    addr: &str,
    title: Option<&str>,
) -> Result<Vec<TitleSaves>, ava1::Ava1Error> {
    match crate::saves::collect(c, addr, title).await {
        Err(e) if crate::is_missing(&e) => Ok(Vec::new()),
        r => r,
    }
}

#[derive(Deserialize)]
pub struct MatchQuery {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// The other PS4's address.
    pub to: Option<String>,
}

/// `GET /api/ps4/match?addr=&to=` → `{firmware, free_bytes, usb, games:[{title_id, name, state, why?,
/// size, packages:[{src, kind, title, version, size}], left_out:[{kind, title, why}]}],
/// users:[{user, name, to_user, to_name}], saves:[{title_id, user, state, slots, size}]}`: what the
/// PS4 `addr` has that `to` does not. A game with `state` `copy` is copied by queueing its
/// `packages` for `to` in that order; `install_again` ones cannot be copied. A save is `copy`,
/// `first_save` or `no_user`. `free_bytes` and `usb` (the USB drives plugged in) are `to`'s. Reads
/// both PS4s and changes nothing.
pub async fn compare(State(st): State<AppState>, Query(q): Query<MatchQuery>) -> Response {
    let (c, from, to) = match two(&st, q.addr, q.to).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let here = match crate::games::installed(&st, &c, &from).await {
        Ok(g) => g,
        Err(r) => return *r,
    };
    let there = match crate::games::installed(&st, &c, &to).await {
        Ok(g) => g,
        Err(r) => return *r,
    };
    let status = match c.node_status(&to).await {
        Ok(s) => s,
        Err(e) => return side_err(&e, TO_GONE),
    };
    let fw = status.ps5_kernel;
    let free = c.fs_freespace(&to, "/user").await.ok().map(|f| f.usable);

    // On its home screen, or only on a drive (its home screen lost it).
    let mut has: BTreeSet<String> = there.iter().map(|g| g.title_id.clone()).collect();
    for g in &here {
        if has.contains(&g.title_id) {
            continue;
        }
        match packages_of(&c, &to, &g.title_id, What::Game).await {
            Ok(p) if p.is_empty() => {}
            Ok(_) => {
                has.insert(g.title_id.clone());
            }
            Err(e) => return side_err(&e, TO_GONE),
        }
    }
    let until = tokio::time::Instant::now() + READ_FOR;
    let missing: Vec<Game> = here
        .into_iter()
        .filter(|g| crate::games::title_id_ok(&g.title_id) && !has.contains(&g.title_id))
        .collect();
    let mut looks = Vec::with_capacity(missing.len());
    for g in &missing {
        looks.push(game(&st, &c, &from, g, &fw, until));
    }
    let mut games: Vec<MissingGame> = futures_util::stream::iter(looks)
        .buffered(AT_ONCE)
        .collect()
        .await;
    games.sort_by(|a, b| {
        (a.state != "copy", a.name.to_lowercase()).cmp(&(b.state != "copy", b.name.to_lowercase()))
    });

    let (mine, theirs) = match (users(&c, &from).await, users(&c, &to).await) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) => return side_err(&e, FROM_GONE),
        (_, Err(e)) => return side_err(&e, TO_GONE),
    };
    let accounts = |l: &[(String, String, Option<String>)]| -> Vec<(String, Option<String>)> {
        l.iter().map(|(u, _, a)| (u.clone(), a.clone())).collect()
    };
    let matched = saves_usb::match_users(&accounts(&mine), &accounts(&theirs));
    let saves = match (
        saves_on(&c, &from, None).await,
        saves_on(&c, &to, None).await,
    ) {
        (Ok(a), Ok(b)) => missing_saves(&a, &b, &matched),
        (Err(e), _) => return side_err(&e, FROM_GONE),
        (_, Err(e)) => return side_err(&e, TO_GONE),
    };
    let users: Vec<UserPair> = mine
        .iter()
        .zip(&matched)
        .map(|((user, name, _), (_, other))| UserPair {
            user: user.clone(),
            name: name.clone(),
            to_user: other.clone(),
            to_name: other
                .as_ref()
                .and_then(|o| theirs.iter().find(|(u, _, _)| u == o))
                .map(|(_, n, _)| n.clone()),
        })
        .collect();
    let usb = saves_usb::mounted_usb(&c, &to).await;
    ps4upload_core::clog!(
        Info,
        "match",
        "{from} against {to}: {} game(s), {} save(s) are not there",
        games.len(),
        saves.len()
    );
    Json(json!({
        "firmware": fw,
        "free_bytes": free,
        "usb": usb,
        "games": games,
        "users": users,
        "saves": saves,
    }))
    .into_response()
}

// ---- a game's packages ----

/// The package `src` (`ps4://...`) for an install on `to`: opened, and everything checked that
/// keeps the copy from replacing something, not fitting or not working there.
pub(crate) async fn open_for(
    st: &AppState,
    to: &str,
    src: &str,
    over: bool,
) -> Result<SourcePkg, Box<Response>> {
    let conflict =
        |reason: &'static str, m: String| Box::new(api_err(StatusCode::CONFLICT, reason, m));
    if over {
        return Err(Box::new(never_replaces()));
    }
    let named = console_source::parse(src).ok_or_else(|| {
        bad("src is ps4://<address>/user/app/<title>/app.pkg, an installed package")
    })?;
    let (c, from, to) = two(st, Some(named.addr.clone()), Some(to.to_string())).await?;
    let status = c.node_status(&to).await;
    let fw = status
        .map_err(|e| Box::new(side_err(&e, TO_GONE)))?
        .ps5_kernel;
    let u = match look_at(st, &c, &from, &named.path, named.what, &fw).await {
        Ok(u) => u,
        Err(LOCKED) => {
            return Err(conflict(
                "match_locked",
                format!("{} works only on the PS4 it was downloaded on", named.path),
            ))
        }
        Err(FIRMWARE) => {
            return Err(conflict(
                "match_firmware",
                format!("{} needs newer system software than {fw}", named.path),
            ))
        }
        Err(NOT_FOUND) => {
            return Err(Box::new(api_err(
                StatusCode::NOT_FOUND,
                "not_found",
                format!("{} is no longer on that PS4", named.path),
            )))
        }
        Err(why) => {
            return Err(Box::new(api_err(
                StatusCode::BAD_REQUEST,
                "not_a_package",
                format!("{} cannot be read as a whole package ({why})", named.path),
            )))
        }
    };
    let gone = |e: ava1::Ava1Error| Box::new(side_err(&e, TO_GONE));
    let games = || crate::games::installed(st, &c, &to);
    // Its game first: the PS4 calls it done a moment before it is in place.
    if named.what != What::Game {
        let since = crate::awake::Moment::now();
        while !games().await?.iter().any(|g| g.title_id == named.title_id) {
            if since.elapsed() >= GAME_WAIT {
                return Err(conflict(
                    "match_needs_game",
                    format!("{} is not on that PS4 yet", named.title_id),
                ));
            }
            tokio::time::sleep(GAME_LOOK).await;
        }
    }
    let there = packages_of(&c, &to, &named.title_id, named.what)
        .await
        .map_err(gone)?;
    let listed = games().await?;
    let has = match named.what {
        What::Game => !there.is_empty() || listed.iter().any(|g| g.title_id == named.title_id),
        What::Update => !there.is_empty(),
        What::AddOn => {
            let label = named.label.as_deref().unwrap_or_default();
            there
                .iter()
                .any(|(p, _, _)| p.rsplit('/').nth(1) == Some(label))
                || listed.iter().any(|g| {
                    g.title_id == named.title_id
                        && g.add_ons
                            .iter()
                            .any(|a| a.content_id == u.package.content_id)
                })
        }
    };
    if has {
        return Err(conflict(
            "exists",
            format!(
                "{} is already on that PS4: nothing was replaced",
                named.title_id
            ),
        ));
    }
    let free = c.fs_freespace(&to, "/user").await.map_err(gone)?.usable;
    let size = u.package.size;
    if size > free {
        return Err(conflict(
            "no_room",
            format!("not enough free space: the package needs {size} bytes, {free} are free"),
        ));
    }
    let head =
        crate::sources::RemoteFile::read_at(&*u.file, 0, crate::pkg_host::HEADER_NEED as u64)
            .await
            .ok()
            .and_then(|h| crate::pkg_host::parse_header(&h));
    match head.and_then(|h| h.bgft_type.map(|ty| (h, ty))) {
        Some((info, ty)) => Ok((Src::Console(u.file), info, size, ty)),
        None => Err(Box::new(api_err(
            StatusCode::BAD_REQUEST,
            "not_a_package",
            format!("{} cannot be read", named.path),
        ))),
    }
}

// ---- saves ----

#[derive(Deserialize)]
pub struct SavesBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// The other PS4's address.
    pub to: Option<String>,
    pub title_id: Option<String>,
    /// The user's folder on `addr` (eight hex digits), as the comparison gives it.
    pub user: Option<String>,
    /// For the USB route: a drive in `to` (`/mnt/usb0`).
    pub usb: Option<String>,
}

/// A save about to be copied: read to this computer, its user on the other PS4 known.
struct Copied {
    c: Arc<Client>,
    to: String,
    title_id: String,
    /// The other PS4's user, and the account both have.
    to_user: String,
    account: String,
    slots: Vec<Save>,
    /// On this computer: `<folder>/<to_user>/sdimg_*` and `*.bin`.
    folder: PathBuf,
}

/// Why a save could not be read, or not be written there. `usb`: it goes to a drive, so what the
/// other user has of this game does not matter, but they must have nothing of it.
async fn read_save(st: &AppState, b: SavesBody, usb: bool) -> Result<Copied, Box<Response>> {
    let conflict =
        |reason: &'static str, m: &str| Box::new(api_err(StatusCode::CONFLICT, reason, m));
    let tid = b.title_id.unwrap_or_default();
    if !crate::games::title_id_ok(&tid) {
        return Err(bad("title_id is like CUSA12345"));
    }
    let user = b.user.unwrap_or_default();
    if !crate::saves::is_user_dir(&user) {
        return Err(bad("user is a user folder from the comparison"));
    }
    let (c, from, to) = two(st, b.addr, b.to).await?;
    // Behind them the save would wait until a game may run.
    if !usb && pairs::uploads_on(st, &to) {
        return Err(conflict(
            "uploads_running",
            "uploads to that PS4 are running or waiting: copy the save when they are done",
        ));
    }
    // A game writes its save while it runs: on either side it is left alone.
    if crate::saves_auto::game_open(&c, &from).await {
        return Err(conflict(
            "match_from_game",
            "a game runs on the PS4 the save is on: close it first",
        ));
    }
    if !usb && crate::saves_auto::game_open(&c, &to).await {
        return Err(conflict(
            "game_running",
            "a game runs on the PS4 the save goes to: close it first",
        ));
    }
    let mine = saves_usb::users_of(&c, &from).await?;
    let theirs = saves_usb::users_of(&c, &to).await?;
    let to_user = saves_usb::match_users(&mine, &theirs)
        .into_iter()
        .find(|(u, _)| *u == user)
        .and_then(|(_, o)| o);
    let account = mine
        .into_iter()
        .find(|(u, _)| *u == user)
        .and_then(|(_, a)| a);
    let (Some(to_user), Some(account)) = (to_user, account) else {
        return Err(conflict(
            "no_matching_user",
            "no user on the other PS4 has the same account",
        ));
    };
    let read = |addr: String, user: String| {
        let (c, tid) = (c.clone(), tid.clone());
        async move {
            let l = saves_on(&c, &addr, Some(&tid)).await?;
            Ok::<_, ava1::Ava1Error>(l.into_iter().find(|t| t.user == user))
        }
    };
    let gone = |e: ava1::Ava1Error, side| Box::new(side_err(&e, side));
    let source = read(from.clone(), user.clone())
        .await
        .map_err(|e| gone(e, FROM_GONE))?
        .ok_or_else(|| {
            Box::new(api_err(
                StatusCode::NOT_FOUND,
                "not_found",
                "that user has no save of this game",
            ))
        })?;
    let there = read(to.clone(), to_user.clone())
        .await
        .map_err(|e| gone(e, TO_GONE))?;
    match (&there, usb) {
        (None, false) => {
            return Err(conflict(
                "no_target_save",
                "that user has no save of this game there yet: start it once and save, or use a \
                 USB drive",
            ))
        }
        (Some(_), true) => {
            return Err(conflict("exists", "that user has saves of this game there"))
        }
        _ => {}
    }
    let slots = new_slots(&source, there.as_ref());
    if slots.is_empty() {
        return Err(conflict("exists", "that user has these saves already"));
    }
    let only = TitleSaves {
        size: slots.iter().map(|s| s.size).sum(),
        mtime: source.mtime,
        user: user.clone(),
        title_id: tid.clone(),
        saves: slots.clone(),
    };
    let stamp = crate::saves::chrono_like_stamp();
    let name = format!(
        "{stamp}-from-{}{}",
        crate::accounts::addr_dir_name(&from),
        if usb { "-to-usb" } else { "" }
    );
    let title_dir = saves_usb::saves_base(st).join(&tid);
    // (Two users' saves of one game can be asked for in the same second.)
    let folder = (1..100)
        .map(|n| match n {
            1 => title_dir.join(&name),
            n => title_dir.join(format!("{name}-{n}")),
        })
        .find(|f| !f.exists())
        .unwrap_or_else(|| title_dir.join(&name));
    crate::saves::backup_titles(&c, &from, &tid, &[only], &folder, &stamp)
        .await
        .map_err(|(code, reason, m)| Box::new(api_err(code, reason, m)))?;
    let copy = Copied {
        c: c.clone(),
        to,
        title_id: tid.clone(),
        to_user,
        account,
        slots,
        folder,
    };
    let kept = async {
        // The game was started and saved while it was read: this copy may be half of each.
        let now = read(from.clone(), user.clone())
            .await
            .map_err(|e| gone(e, FROM_GONE))?;
        if now.map(|t| new_slots(&t, there.as_ref())).as_ref() != Some(&copy.slots) {
            return Err(conflict(
                "save_changed",
                "this save changed while it was read: nothing was copied. Try again",
            ));
        }
        let io = |e: std::io::Error| {
            Box::new(api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("{}: {e}", copy.folder.display()),
            ))
        };
        if user != copy.to_user {
            std::fs::rename(copy.folder.join(&user), copy.folder.join(&copy.to_user))
                .map_err(io)?;
        }
        // It is under the other PS4's user now, and says so.
        saves_usb::copied_manifest(&copy.folder, &tid, &copy.to, &from, &stamp).map_err(io)
    }
    .await;
    match kept {
        Ok(()) => Ok(copy),
        Err(r) => {
            let _ = std::fs::remove_dir_all(&copy.folder);
            Err(r)
        }
    }
}

/// Room for `slots` on the drive `path` is on, checked before the first byte.
async fn room(c: &Client, addr: &str, path: &str, slots: &[Save]) -> Result<(), Box<Response>> {
    let need: u64 = slots.iter().map(|s| s.size).sum::<u64>() + SPARE;
    let free = c
        .fs_freespace(addr, path)
        .await
        .map_err(|e| Box::new(side_err(&e, TO_GONE)))?
        .usable;
    if need > free {
        return Err(Box::new(api_err(
            StatusCode::CONFLICT,
            "no_room",
            format!("not enough free space: {need} bytes are needed, {free} are free"),
        )));
    }
    Ok(())
}

fn done(copy: &Copied, ids: &[String]) -> Response {
    Json(json!({
        "ok": true,
        "title_id": copy.title_id,
        "folder": copy.folder.display().to_string(),
        "slots": copy.slots.iter().map(|s| &s.name).collect::<Vec<_>>(),
        "transfers": ids,
    }))
    .into_response()
}

fn internal(e: std::io::Error) -> Box<Response> {
    Box::new(api_err(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        e.to_string(),
    ))
}

/// A half that has to be new there: nothing is at its place, so there is no older one to keep.
async fn new_half(folder: &Path, file: PathBuf) -> std::io::Result<pairs::Half> {
    let none = folder
        .join("nothing-before")
        .join(file.file_name().unwrap_or_default());
    pairs::half(file, none).await
}

/// `POST /api/ps4/match/saves {addr, to, title_id, user}` → `{ok, title_id, slots, folder,
/// transfers}`: copies the save slots of that game that the user with the same account on `to` does
/// not have. The ones there stay as they are. 409 `no_target_save` when that user never saved in
/// this game there, `no_matching_user`, `match_from_game` or `game_running` while a game runs on
/// either, `no_room`, `exists` when there is nothing to copy. Each slot's two files go one after
/// the other and the PS4 is looked at right before each; a break in between is finished later, as
/// for a restore (`save_pairs`). Follow them in `/api/transfers`.
pub async fn copy_saves(State(st): State<AppState>, Json(b): Json<SavesBody>) -> Response {
    let copy = match read_save(&st, b, false).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    match send_saves(&st, &copy).await {
        Ok(ids) => done(&copy, &ids),
        Err(r) => {
            crate::saves::drop_unused_copy(&st.transfers, &copy.folder);
            *r
        }
    }
}

async fn send_saves(st: &AppState, copy: &Copied) -> Result<Vec<String>, Box<Response>> {
    let c = &copy.c;
    let dest = format!(
        "{}/{}/savedata/{}",
        crate::saves::HOME,
        copy.to_user,
        copy.title_id
    );
    room(c, &copy.to, &dest, &copy.slots).await?;
    let here = copy.folder.join(&copy.to_user);
    let mut pairs_to_send = Vec::new();
    for s in &copy.slots {
        pairs_to_send.push(pairs::Pair {
            id: ava1::hex::encode(&ava1::keys::random_bytes::<8>().unwrap_or_default()),
            addr: copy.to.clone(),
            title_id: copy.title_id.clone(),
            user: copy.to_user.clone(),
            save: s.name.clone(),
            dest: dest.clone(),
            image: new_half(&copy.folder, here.join(format!("sdimg_{}", s.name)))
                .await
                .map_err(internal)?,
            key: new_half(&copy.folder, here.join(format!("{}.bin", s.name)))
                .await
                .map_err(internal)?,
            safety: copy.folder.clone(),
            at_ms: crate::logs::now_ms(),
            going_back: false,
            problem: None,
        });
    }
    let (mut ids, mut watched, mut failed) = (Vec::new(), Vec::new(), None);
    for p in pairs_to_send {
        match pairs::send(&st.transfers, c, st.data_dir.as_deref(), p) {
            Ok(sent) => {
                ids.extend([sent.image_id.clone(), sent.key_id.clone()]);
                watched.push(sent);
            }
            Err(e) => {
                failed = Some(e);
                break;
            }
        }
    }
    tokio::spawn(pairs::watch(
        st.transfers.clone(),
        c.clone(),
        st.data_dir.clone(),
        watched,
    ));
    // (After the watch began: the ones already on their way are looked after all the same.)
    if let Some(e) = failed {
        return Err(internal(e));
    }
    ps4upload_core::clog!(
        Info,
        "match",
        "{} save slot(s) of {} to {}",
        copy.slots.len(),
        copy.title_id,
        copy.to
    );
    Ok(ids)
}

/// `POST /api/ps4/match/saves/usb {addr, to, title_id, user, usb}` → as `match/saves`: puts that
/// user's save on a USB drive plugged into `to`, where the PS4's own Settings › Application Saved
/// Data Management › Saved Data on USB Storage Device copies it in. For a game that user has no save
/// of there. 409 `exists` when the drive has saves of that game for that account already: they stay.
pub async fn saves_to_usb(State(st): State<AppState>, Json(b): Json<SavesBody>) -> Response {
    let Some(usb) = b.usb.as_deref().and_then(saves_usb::usb_ok) else {
        return *bad("usb is one of /mnt/usb0 to /mnt/usb7");
    };
    let copy = match read_save(&st, b, true).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    match send_usb(&st, &copy, usb).await {
        Ok(ids) => done(&copy, &ids),
        Err(r) => {
            crate::saves::drop_unused_copy(&st.transfers, &copy.folder);
            *r
        }
    }
}

async fn send_usb(
    st: &AppState,
    copy: &Copied,
    usb: &'static str,
) -> Result<Vec<String>, Box<Response>> {
    let c = &copy.c;
    if !saves_usb::mounted_usb(c, &copy.to).await.contains(&usb) {
        return Err(Box::new(api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "no USB drive there",
        )));
    }
    let account_dir = format!("{usb}/{USB_SAVES}/{}", copy.account);
    for e in listed(c, &copy.to, &account_dir)
        .await
        .map_err(|e| Box::new(ava1_err(&e)))?
    {
        if saves_usb::folder_title(&e.name).as_deref() == Some(copy.title_id.as_str())
            && !listed(c, &copy.to, &format!("{account_dir}/{}", e.name))
                .await
                .map_err(|e| Box::new(ava1_err(&e)))?
                .is_empty()
        {
            return Err(Box::new(api_err(
                StatusCode::CONFLICT,
                "exists",
                "the drive has saves of this game for this account already: nothing was written",
            )));
        }
    }
    room(c, &copy.to, usb, &copy.slots).await?;
    // On the drive the image is named without its sdimg_ prefix: a copy under that name.
    let (here, out) = (copy.folder.join(&copy.to_user), copy.folder.join("usb"));
    std::fs::create_dir_all(&out).map_err(internal)?;
    let dest = format!("{account_dir}/{}", copy.title_id);
    let mut files = Vec::new();
    for s in &copy.slots {
        let key = format!("{}.bin", s.name);
        std::fs::copy(here.join(format!("sdimg_{}", s.name)), out.join(&s.name))
            .map_err(internal)?;
        std::fs::copy(here.join(&key), out.join(&key)).map_err(internal)?;
        let image = new_half(&copy.folder, out.join(&s.name))
            .await
            .map_err(internal)?;
        let k = new_half(&copy.folder, out.join(&key))
            .await
            .map_err(internal)?;
        files.push([(s.name.clone(), image), (key, k)]);
    }
    saves_usb::mkdirs(
        c,
        &copy.to,
        usb,
        &["PS4", "SAVEDATA", &copy.account, &copy.title_id],
    )
    .await;
    let mut ids = Vec::new();
    for pair in files {
        let mut image: Option<String> = None;
        for (name, half) in pair {
            let guard = pairs::guard_new(c, &copy.to, format!("{dest}/{name}"), half.clone());
            let id = st
                .transfers
                .add_guarded(
                    c.clone(),
                    copy.to.clone(),
                    half.new,
                    dest.clone(),
                    image.as_deref(),
                    guard,
                )
                .map_err(internal)?;
            image.get_or_insert_with(|| id.clone());
            ids.push(id);
        }
    }
    ps4upload_core::clog!(
        Info,
        "match",
        "{} save slot(s) of {} to {usb} in {}",
        copy.slots.len(),
        copy.title_id,
        copy.to
    );
    Ok(ids)
}
