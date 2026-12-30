//! Where an update comes from: GitHub at its usual address, the same release at GitHub's other
//! one, and mirrors.
//!
//! Some networks don't let github.com through while api.github.com and GitHub's file host answer.
//! So when github.com gives no answer, the release's `latest.json` and its files are asked for at
//! `api.github.com` instead: the same bytes, checked in the same way. "No answer" is a connection
//! that fails, breaks or stays silent. A 404, a rate limit or a server error is an answer, and is
//! reported as before. With github.com answering nobody else is asked. The API allows 60 requests
//! an hour per address: a check spends at most two, a download at most two more.
//!
//! A mirror ([`MIRRORS`]) holds copies of the full releases. It is asked when neither of GitHub's
//! addresses gives an answer, or first when the person chose it in Settings. What it says is
//! believed only when we signed it: its `latest.json` counts only with `latest.json.sig`, a
//! signature by the key that signs the release files (`update_signature`), over its exact bytes
//! and for exactly the version it names. Anything else counts as "this place did not answer".
//! That signature is what makes the SHA-256 of each file in it trustworthy; the file's own
//! signature is still checked on a computer, as for any other (`updates::update_download`). An APK
//! has none in latest.json, so there the signed manifest vouches for the SHA-256, and Android
//! itself checks who signed the APK (`update_android`).
//!
//! An old `latest.json` carries a good signature too. It never leads back (`updates::is_newer`),
//! and it can't hide a newer release: one older than this app, or than what GitHub said before,
//! counts as no answer, and with a mirror chosen GitHub is still asked whether it has a newer one.
//!
//! Addresses: a mirror's manifest gives only file names. What a check offers is always the
//! address on github.com ([`GitHub::file_url`]), and the address on a mirror is built from the
//! mirror's own base, the version and the name. So nothing a page or a mirror says adds a host.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use crate::update_fetch::Route;
use crate::updates::{is_newer, Manifest};

/// How long github.com alone gets before the other address is asked as well. It keeps its own
/// longer limit: whichever answers first counts, so a slow github.com still does.
const PATIENCE: Duration = Duration::from_secs(8);

/// The mirrors, in the order they are asked. A new one is one entry here and its name in the
/// page's list (client/src/lib/updateSource.ts).
const MIRRORS: &[Mirror] = &[Mirror {
    id: "sourceforge",
    base: "https://downloads.sourceforge.net/project/phantomptr/PS4Upload",
    hosts: &["downloads.sourceforge.net", ".dl.sourceforge.net"],
}];

/// What the page and the log call GitHub, at either address.
pub(crate) const GITHUB: &str = "github";

/// How long the API is asked first after it worked and github.com did not. Not for the whole run:
/// an app stays open for days, and github.com is the one to ask once it answers again.
const REMEMBER_FOR: Duration = Duration::from_secs(60 * 60);

/// The API refuses a request that doesn't say who asks.
const USER_AGENT: &str = "ps4upload-updater";

/// The name of a release's update manifest among its files.
const MANIFEST: &str = "latest.json";

/// Hard cap on the manifest body size. A latest.json holds a release's notes and some 30
/// signatures (tens of KiB); a misconfigured or hostile endpoint must not be able to fill the
/// memory.
pub(crate) const MANIFEST_MAX_BYTES: usize = 1024 * 1024;

/// The same for its signature: about 400 bytes.
const SIGNATURE_MAX_BYTES: usize = 4 * 1024;

/// The same for a release list or one release: with notes and file lists some tens of KiB.
const RELEASE_MAX_BYTES: usize = 4 * 1024 * 1024;

/// A place with copies of the release files: `latest.json` and `latest.json.sig` at the top, a
/// release's files in a folder named after its version.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Mirror {
    /// The setting's value for it, and its name in the log.
    id: &'static str,
    base: &'static str,
    /// The hosts it may redirect to; one that starts with a dot is any name under it.
    hosts: &'static [&'static str],
}

impl Mirror {
    fn manifest_url(&self) -> String {
        format!("{}/{MANIFEST}", self.base)
    }

    fn file_url(&self, version: &str, name: &str) -> String {
        format!("{}/{version}/{name}", self.base)
    }

    /// Whether a request to this mirror may go to `url`: one of its hosts, and never from HTTPS
    /// down to anything else.
    fn allows(&self, url: &reqwest::Url) -> bool {
        let host = url.host_str().unwrap_or("");
        self.base.split(':').next() == Some(url.scheme())
            && self
                .hosts
                .iter()
                .any(|h| *h == host || (h.starts_with('.') && host.ends_with(*h)))
    }

    /// Redirects only to the mirror's own hosts. (GitHub's are not limited, as before: it has
    /// changed the host of its files, and the apps in use then had to follow.)
    fn redirects(&self) -> reqwest::redirect::Policy {
        let mirror = *self;
        reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() > 5 {
                attempt.error("too many redirects")
            } else if mirror.allows(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("redirected to a host that is not the mirror's")
            }
        })
    }
}

/// Everything an update can come from. Tests make their own; the app has one ([`sources`]).
#[derive(Debug, Clone)]
pub(crate) struct Sources {
    pub(crate) github: GitHub,
    mirrors: &'static [Mirror],
    /// The public key a mirror's `latest.json` must be signed with.
    key: String,
}

pub(crate) fn sources() -> &'static Sources {
    static SOURCES: OnceLock<Sources> = OnceLock::new();
    SOURCES.get_or_init(|| Sources {
        github: GitHub::at(
            "https://github.com/phantomptr/ps4upload",
            "https://api.github.com/repos/phantomptr/ps4upload",
        ),
        #[cfg(not(feature = "update-test"))]
        mirrors: MIRRORS,
        #[cfg(feature = "update-test")]
        mirrors: for_a_test().unwrap_or(MIRRORS),
        key: crate::update_signature::pubkey(),
    })
}

/// A build with the feature `update-test` (no release has it): the mirror at
/// `PS4UPLOAD_TEST_MIRROR` stands in for the real one, with everything else as it is.
#[cfg(feature = "update-test")]
fn for_a_test() -> Option<&'static [Mirror]> {
    let base = std::env::var("PS4UPLOAD_TEST_MIRROR").ok()?;
    let host = reqwest::Url::parse(&base).ok()?.host_str()?.to_owned();
    let host: &'static str = Box::leak(host.into_boxed_str());
    let base = base.trim_end_matches('/').to_owned();
    Some(Box::leak(Box::new([Mirror {
        id: MIRRORS[0].id,
        base: Box::leak(base.into_boxed_str()),
        hosts: Box::leak(Box::new([host])),
    }])))
}

impl Sources {
    /// The mirror the person chose. Anything that isn't one of ours is Automatic, whoever says it.
    fn chosen(&self, choice: Option<&str>) -> Option<&'static Mirror> {
        self.mirrors.iter().find(|m| Some(m.id) == choice)
    }
}

/// The mirrors the person can choose from ("Update from" in Settings).
#[tauri::command]
pub fn update_mirrors() -> Vec<&'static str> {
    sources().mirrors.iter().map(|m| m.id).collect()
}

/// Where the log lines of a check or a download go.
pub(crate) type Log<'a> = &'a (dyn Fn(&str) + Send + Sync);

/// Why a place gave no manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Miss {
    /// It never answered, or the connection ended on the way: another place may.
    Silent(String),
    /// It answered, with something that is no manifest: a 404, a rate limit, broken JSON.
    Answer(String),
}

impl Miss {
    pub(crate) fn into_message(self) -> String {
        match self {
            Self::Silent(m) | Self::Answer(m) => m,
        }
    }
}

/// The two addresses of this project on GitHub, and what is known about them so far.
#[derive(Debug, Clone)]
pub(crate) struct GitHub {
    web: String,
    api: String,
    pub(crate) patience: Duration,
    known: Arc<Mutex<Known>>,
}

#[derive(Debug, Default)]
struct Known {
    /// When the API last worked and github.com did not.
    api_worked: Option<Instant>,
    /// The tag of the release last read from the API and the ids of its files: a download after a
    /// check then needs one request, not two.
    release: Option<(String, HashMap<String, u64>)>,
    /// The newest full release GitHub named in this run.
    newest: Option<String>,
}

impl GitHub {
    pub(crate) fn at(web: &str, api: &str) -> Self {
        Self {
            web: web.into(),
            api: api.into(),
            patience: PATIENCE,
            known: Arc::default(),
        }
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Remember which address to ask first: the API when `yes`.
    pub(crate) fn api_worked(&self, yes: bool) {
        self.known().api_worked = yes.then(Instant::now);
    }

    fn api_first(&self) -> bool {
        self.known()
            .api_worked
            .is_some_and(|at| at.elapsed() < REMEMBER_FOR)
    }

    fn keep_release(&self, release: &Release) {
        let ids = release.assets.iter().map(|a| (a.name.clone(), a.id));
        self.known().release = Some((release.tag_name.clone(), ids.collect()));
    }

    /// Read the release again next time: a file of it was gone (published anew under another id).
    pub(crate) fn forget_release(&self) {
        self.known().release = None;
    }

    fn kept_id(&self, tag: &str, name: &str) -> Option<u64> {
        let known = self.known();
        let (kept_tag, ids) = known.release.as_ref()?;
        (kept_tag == tag).then(|| ids.get(name).copied())?
    }

    fn keep_newest(&self, version: &str) {
        let newest = &mut self.known().newest;
        if newest.as_ref().is_none_or(|kept| is_newer(kept, version)) {
            *newest = Some(version.into());
        }
    }

    /// Whether GitHub named a newer full release than `version` in this run.
    fn knows_newer_than(&self, version: &str) -> bool {
        let known = self.known();
        known.newest.as_ref().is_some_and(|n| is_newer(version, n))
    }

    /// GitHub redirects this to the newest full release's file: `/releases/latest` leaves out
    /// pre-releases.
    pub(crate) fn manifest_url(&self) -> String {
        format!("{}/releases/latest/download/{MANIFEST}", self.web)
    }

    /// The newest releases, pre-releases included, newest first, without drafts.
    pub(crate) fn list_url(&self) -> String {
        format!("{}/releases?per_page=10", self.api)
    }

    fn asset_url(&self, id: u64) -> String {
        format!("{}/releases/assets/{id}", self.api)
    }

    /// The address of a release file on github.com.
    fn file_url(&self, version: &str, name: &str) -> String {
        format!("{}/releases/download/v{version}/{name}", self.web)
    }

    /// The tag and file name in the address of one of this project's release files.
    fn release_file<'a>(&self, url: &'a str) -> Option<(&'a str, &'a str)> {
        let (tag, name) = url
            .strip_prefix(&self.web)?
            .strip_prefix("/releases/download/")?
            .split_once('/')?;
        (is_plain(tag) && is_plain(name)).then_some((tag, name))
    }
}

/// One part of a path, with nothing in it that an address could take for something else.
fn is_plain(part: &str) -> bool {
    !part.is_empty()
        && !part.starts_with('.')
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
}

#[derive(serde::Deserialize)]
struct Asset {
    id: u64,
    name: String,
    browser_download_url: String,
}

#[derive(serde::Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    assets: Vec<Asset>,
}

/// A request that says who asks: the API wants it, and a file host may answer a browser with a
/// page.
pub(crate) fn named_get(client: &reqwest::Client, url: &str) -> reqwest::RequestBuilder {
    client
        .get(url)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
}

/// A request to the API for one of its JSON answers.
fn api_json(client: &reqwest::Client, url: &str) -> reqwest::RequestBuilder {
    named_get(client, url).header(reqwest::header::ACCEPT, "application/vnd.github+json")
}

/// A request to the API for a release file's bytes: it redirects to GitHub's file host.
pub(crate) fn api_file(client: &reqwest::Client, url: &str) -> reqwest::RequestBuilder {
    named_get(client, url).header(reqwest::header::ACCEPT, "application/octet-stream")
}

/// The whole body of a success answer, at most `max` bytes.
pub(crate) async fn body_of(request: reqwest::RequestBuilder, max: usize) -> Result<Vec<u8>, Miss> {
    let resp = request
        .send()
        .await
        .map_err(|e| Miss::Silent(crate::updates::network_error(&e)))?;
    if !resp.status().is_success() {
        return Err(Miss::Answer(crate::updates::http_error(&resp)));
    }
    crate::updates::read_capped(resp, max).await
}

fn read_json<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Miss> {
    serde_json::from_slice(body).map_err(|e| Miss::Answer(crate::updates::bad_manifest(&e)))
}

fn no_manifest() -> Miss {
    Miss::Answer(crate::shell_error::code_only("update_no_manifest"))
}

/// Ask `usual` (github.com); when it stays silent, ask `other` (the API) as well. The first is not
/// given up when the patience runs out, only when it ends: the first of the two to succeed
/// counts. An answer from github.com is final, whatever it is. When the API was the one that
/// worked last, the two change places, and github.com is asked after any failure of the API's (its
/// rate limit says nothing about github.com). When neither has it, the reason is github.com's.
async fn either_address<T>(
    github: &GitHub,
    usual: impl Future<Output = Result<T, Miss>>,
    other: impl Future<Output = Result<T, Miss>>,
    log: Log<'_>,
) -> Result<T, Miss> {
    tokio::pin!(usual);
    tokio::pin!(other);
    let patience = tokio::time::sleep(github.patience);
    tokio::pin!(patience);
    let mut ask_other = github.api_first();
    let mut ask_usual = !ask_other;
    // github.com's reason once it ended without the file, and whether the API did.
    let (mut why, mut other_failed) = (None, false);
    loop {
        tokio::select! {
            biased;
            out = &mut usual, if ask_usual && why.is_none() => match out {
                Ok(v) => {
                    github.api_worked(false);
                    return Ok(v);
                }
                Err(miss @ Miss::Answer(_)) => return Err(miss),
                Err(miss) => {
                    why = Some(miss);
                    ask_other = true;
                }
            },
            out = &mut other, if ask_other && !other_failed => match out {
                Ok(v) => {
                    log("latest.json from api.github.com: github.com gave no answer");
                    github.api_worked(true);
                    return Ok(v);
                }
                Err(_) => {
                    other_failed = true;
                    ask_usual = true;
                }
            },
            _ = &mut patience, if !(ask_usual && ask_other) => {
                ask_usual = true;
                ask_other = true;
            }
        }
        if other_failed {
            if let Some(why) = why {
                github.api_worked(false);
                return Err(why);
            }
        }
    }
}

/// The newest full release's `latest.json`.
async fn stable_manifest(
    client: &reqwest::Client,
    github: &GitHub,
    log: Log<'_>,
) -> Result<Vec<u8>, Miss> {
    let usual = body_of(client.get(github.manifest_url()), MANIFEST_MAX_BYTES);
    let other = async {
        let latest = format!("{}/releases/latest", github.api);
        let body = body_of(api_json(client, &latest), RELEASE_MAX_BYTES).await?;
        let release: Release = read_json(&body)?;
        github.keep_release(&release);
        let id = github
            .kept_id(&release.tag_name, MANIFEST)
            .ok_or_else(no_manifest)?;
        body_of(api_file(client, &github.asset_url(id)), MANIFEST_MAX_BYTES).await
    };
    either_address(github, usual, other, log).await
}

/// The newest release's `latest.json`, pre-releases included. The list only comes from the API.
///
/// A failure is reported rather than answered with the stable release: someone who opted into
/// pre-releases and is quietly served a stable manifest has no way to tell.
async fn prerelease_manifest(
    client: &reqwest::Client,
    github: &GitHub,
    log: Log<'_>,
) -> Result<Vec<u8>, Miss> {
    let body = body_of(api_json(client, &github.list_url()), RELEASE_MAX_BYTES).await?;
    let releases: Vec<Release> = read_json(&body)?;
    let (release, manifest) = releases
        .iter()
        .filter(|r| !r.draft)
        .find_map(|r| Some((r, r.assets.iter().find(|a| a.name == MANIFEST)?)))
        .ok_or_else(no_manifest)?;
    github.keep_release(release);
    let url = &manifest.browser_download_url;
    if !crate::updates::is_safe_update_url(url) {
        return Err(Miss::Answer(crate::updates::unsafe_url(url)));
    }
    let usual = body_of(client.get(url), MANIFEST_MAX_BYTES);
    let other = body_of(
        api_file(client, &github.asset_url(manifest.id)),
        MANIFEST_MAX_BYTES,
    );
    either_address(github, usual, other, log).await
}

/// A `latest.json` and where it came from ([`GITHUB`] or a mirror's id).
#[derive(Debug)]
pub(crate) struct Found {
    pub(crate) manifest: Manifest,
    pub(crate) source: &'static str,
}

/// The client for a manifest: 15 seconds for all of it.
pub(crate) fn manifest_client(
    redirects: reqwest::redirect::Policy,
) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(redirects)
        .build()
        .map_err(|e| crate::updates::network_error(&e))
}

async fn github_manifest(github: &GitHub, prerelease: bool, log: Log<'_>) -> Result<Found, Miss> {
    let client = manifest_client(Default::default()).map_err(Miss::Answer)?;
    let body = if prerelease {
        prerelease_manifest(&client, github, log).await?
    } else {
        stable_manifest(&client, github, log).await?
    };
    let manifest: Manifest = read_json(&body)?;
    if !prerelease {
        github.keep_newest(&manifest.version);
    }
    Ok(Found {
        manifest,
        source: GITHUB,
    })
}

/// The newest `latest.json` for a copy of version `current`: GitHub's; from a mirror when GitHub
/// gives no answer at either address, or when `choice` names one and GitHub has nothing newer.
/// When all fail the reason is GitHub's. The mirrors hold full releases only, so pre-releases come
/// from GitHub alone.
pub(crate) async fn newest_manifest(
    sources: &Sources,
    prerelease: bool,
    choice: Option<&str>,
    current: &str,
    log: Log<'_>,
) -> Result<Found, String> {
    let github = &sources.github;
    let ours = github_manifest(github, prerelease, log);
    if prerelease {
        return ours.await.map_err(Miss::into_message);
    }
    tokio::pin!(ours);
    let chosen = sources.chosen(choice);
    let mut got = None;
    if let Some(mirror) = chosen {
        // Both at once: the mirror's may be an old one. GitHub gets the time its other address
        // needs, and no more once the mirror has answered.
        let limit = github.patience + github.patience / 2;
        let (theirs, answer) = tokio::join!(
            mirror_manifest(sources, mirror, current, log),
            tokio::time::timeout(limit, &mut ours)
        );
        match (theirs, answer) {
            (Some(theirs), Ok(Ok(ours)))
                if is_newer(&theirs.manifest.version, &ours.manifest.version) =>
            {
                log(&format!("{} has an older release than GitHub", mirror.id));
                return Ok(ours);
            }
            (Some(theirs), _) => return Ok(theirs),
            (None, answer) => got = answer.ok(),
        }
    }
    let got = match got {
        Some(got) => got,
        None => ours.await,
    };
    let why = match got {
        Ok(found) => return Ok(found),
        Err(Miss::Answer(why)) => return Err(why),
        Err(Miss::Silent(why)) => why,
    };
    log(&format!("GitHub gave no answer: {why}"));
    for mirror in sources.mirrors {
        if chosen.is_some_and(|c| c.id == mirror.id) {
            continue;
        }
        if let Some(found) = mirror_manifest(sources, mirror, current, log).await {
            return Ok(found);
        }
    }
    Err(why)
}

/// A mirror's `latest.json`, when it has one we signed that is not behind what is known already.
async fn mirror_manifest(
    sources: &Sources,
    mirror: &Mirror,
    current: &str,
    log: Log<'_>,
) -> Option<Found> {
    let got = async {
        let client = manifest_client(mirror.redirects())?;
        let url = mirror.manifest_url();
        let body = body_of(named_get(&client, &url), MANIFEST_MAX_BYTES)
            .await
            .map_err(Miss::into_message)?;
        let signature = named_get(&client, &format!("{url}.sig"));
        let signature = body_of(signature, SIGNATURE_MAX_BYTES)
            .await
            .map_err(Miss::into_message)?;
        let manifest = signed_manifest(sources, &body, &signature)?;
        let version = &manifest.version;
        if is_newer(version, current) || sources.github.knows_newer_than(version) {
            return Err(format!("its latest.json is an old one, for {version}"));
        }
        Ok(manifest)
    };
    match got.await {
        Ok(manifest) => {
            log(&format!("latest.json from {}", mirror.id));
            Some(Found {
                manifest,
                source: mirror.id,
            })
        }
        Err(why) => {
            log(&format!("{} not used: {why}", mirror.id));
            None
        }
    }
}

/// The manifest in `body`, when `signature` is ours over these bytes for the version it names. Its
/// addresses are replaced: of them only the file names count.
fn signed_manifest(sources: &Sources, body: &[u8], signature: &[u8]) -> Result<Manifest, String> {
    let mut manifest: Manifest = read_json(body).map_err(Miss::into_message)?;
    let signature = std::str::from_utf8(signature).map_err(|e| e.to_string())?;
    let version = manifest.version.clone();
    crate::update_signature::check_manifest(&sources.key, body, signature, &version)?;
    if !is_plain(&version) {
        return Err(format!("not a version: {version}"));
    }
    manifest.assets.retain(|_, url| {
        let name = crate::updates::offered_file_name(url).to_owned();
        *url = sources.github.file_url(&version, &name);
        is_plain(&name)
    });
    Ok(manifest)
}

/// The places to download the release file at `url` from, in the order to try them. `url` is the
/// one a check offered: GitHub's, whichever place the check itself used. A pre-release is on no
/// mirror.
pub(crate) fn routes_for(
    url: &str,
    sources: &Sources,
    choice: Option<&str>,
    prerelease: bool,
) -> Result<Vec<Route>, String> {
    let github = &sources.github;
    let client = crate::update_fetch::client(Default::default())?;
    let Some((tag, name)) = github.release_file(url) else {
        return Ok(vec![Route::to(&client, url)]);
    };
    let mut routes = vec![
        Route::usual_address(&client, github, url),
        Route::other_address(&client, github, tag, name),
    ];
    if github.api_first() {
        routes.swap(0, 1);
    }
    if prerelease {
        return Ok(routes);
    }
    let chosen = sources.chosen(choice).map(|m| m.id);
    for mirror in sources.mirrors {
        let client = crate::update_fetch::client(mirror.redirects())?;
        let url = mirror.file_url(tag.strip_prefix('v').unwrap_or(tag), name);
        let route = Route::mirror(&client, github, mirror.id, url);
        if chosen == Some(mirror.id) {
            routes.insert(0, route);
        } else {
            routes.push(route);
        }
    }
    Ok(routes)
}

/// The API address of the file `name` in the release `tag`. A release already read is not asked
/// for again.
pub(crate) async fn asset_address(
    client: &reqwest::Client,
    github: &GitHub,
    tag: &str,
    name: &str,
) -> Result<String, Miss> {
    if let Some(id) = github.kept_id(tag, name) {
        return Ok(github.asset_url(id));
    }
    let url = format!("{}/releases/tags/{tag}", github.api);
    let body = body_of(api_json(client, &url), RELEASE_MAX_BYTES).await?;
    github.keep_release(&read_json::<Release>(&body)?);
    github
        .kept_id(tag, name)
        .map(|id| github.asset_url(id))
        .ok_or_else(no_manifest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update_fetch::{download_verified, Verified};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::path::{Path, PathBuf};

    // A key made for these tests (`tauri signer generate`) and what it signed (`tauri signer sign
    // --app-version`), as publish.yml signs latest.json: LATEST for its version, for another one
    // and for none, and an older release's manifest. The last is another key's signature.
    const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDA0QjRCNENEOUY0NkI1NzEKUldSeHRVYWZ6YlMwQkFxWDFJWlJIYUpnaEhVaG01S2E1S2dSZ3VQbGdQSlhBekFKZWd6TERHL0QK";
    const LATEST: &[u8] = br#"{"version":"9.9.9","assets":{"linux-x86_64":"https://evil.example/PS4Upload-9.9.9-linux-x64.zip","android":"https://evil.example/a/PS4Upload-9.9.9-android.apk"},"sha256":{"linux-x86_64":"6bc14bdc4517a7a682c6910de2e2946eb8e1ecd04090728fef6d092a7ceb62c5","android":"6bc14bdc4517a7a682c6910de2e2946eb8e1ecd04090728fef6d092a7ceb62c5"},"signatures":{"linux-x86_64":"c2ln"}}"#;
    const LATEST_SIG: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSeHRVYWZ6YlMwQkJ3L1pMMHVGRXlHMWg3TEg4MGxOTW9TV09HM2tsYitzR2o0VW5HM3NGaEFiWWRTNFQ4OUw0ZWx3Z2RPNUM5Y0dwWmdyZGZlZUo0b3dXQVlvTFFnNmdrPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4NTc1NDMyCWZpbGU6bGF0ZXN0Lmpzb24JdmVyc2lvbjo5LjkuOQpidGhKb0N3bEZQTzlTd2k4RmZQVnRUK3Z6QW5sNWVEcnRWb0wzM0J4RWFnTUhhNzZnWklnTTNhL2l1VlJ6VmtQd2tWQnZDVmpBZURkSWZCM2VkcnpEZz09Cg==";
    const FOR_ANOTHER_VERSION: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSeHRVYWZ6YlMwQk9EVk52bGErRHF1b1dNckxSMUxxWXkzaHFocFd0eUlHRTJhVG1jd21yNXJSWTNzWUZyZldNdGlCZDVKR3poNDJIWmJ4Sll0QXg5eWVpdXBxemtJSEFBPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4NTc1NDMyCWZpbGU6bGF0ZXN0Lmpzb24JdmVyc2lvbjo5LjkuOApKREM1dFd4Q1pSaGhnY2RmWDhPMVUyVFZLMkpQWDVaekZDZE1SeU1jUHlaK0tzVWIyd204QkYweXdibVowOFpuU0ZsSXBnOXpsRld0bHR6SUZtZzFEUT09Cg==";
    const FOR_NO_VERSION: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSeHRVYWZ6YlMwQkN2V2w4eDBnd2xUb1BHb1loME0vQnZQWW1yU0pjTkJteG5lajJxR2dBUnI2SEJUV1hPdURnK1ZHQmZhYXIwYk5aR2h5Qi9kSlNPZkZpbnFzMVh1OFFzPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4NTc1NDI1CWZpbGU6bGF0ZXN0Lmpzb24KdkllUFVwTytRRWFSZGxYNjh5bnlaeXg2aVc2UTdWRk1XTjhTWXUvbHJDd1d2a25qTFVaaGtyNDltMkJtTjcvNDFmWFpDb3RBajRpaGZuWFE2MjFKQ3c9PQo=";
    const OLD: &[u8] = br#"{"version":"9.9.8","assets":{"linux-x86_64":"https://evil.example/PS4Upload-9.9.8-linux-x64.zip","android":"https://evil.example/a/PS4Upload-9.9.8-android.apk"},"sha256":{"linux-x86_64":"6bc14bdc4517a7a682c6910de2e2946eb8e1ecd04090728fef6d092a7ceb62c5","android":"6bc14bdc4517a7a682c6910de2e2946eb8e1ecd04090728fef6d092a7ceb62c5"},"signatures":{"linux-x86_64":"c2ln"}}"#;
    const OLD_SIG: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSeHRVYWZ6YlMwQkhjczFhc0pZMzhMY29Tam9IMEJFMWd1VVJJc25ubmQ4UHR0V1A4a0pXVDdWY3FaMktBSXNZWTVUZkhIcTRqbkt1YitoWGd1eHUrNktuUGMycUlDK1FzPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4NTc1NDMzCWZpbGU6b2xkLmpzb24JdmVyc2lvbjo5LjkuOAo5UTIyTFRJVXpGdktkUHlsRStmWVFiZnZtaVhiN3lJZWxXZmV0QkFDSTZIcGpUdzlQMzdEODF2b1JVOTFaOGI4U3ZiMGlnUXJ6ZE5qbEt2M0VXUnJDdz09Cg==";
    const STRANGERS: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSN0ZRckQyZ2lkQXI2eUNLTjNCcUtxWXpHUDRhN1NCVHJRc0NuODRxaWhkVElLbDRWM2tRcTI4SXBRbkJ3K1pLbDlNalowempsVFhvTFAydkJpRnk1UWN1dUR6cjByNEFrPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4NTc1NDM0CWZpbGU6bGF0ZXN0Lmpzb24JdmVyc2lvbjo5LjkuOQo0YW5QS3VsSlo2VnRIMW1iRndNVW9vQnNveHd3Ry9QSkhSS0tpdFlWSHZmTWxDRjhyL1RpUjMzQlRSWjhGS3hpYzBiaTFJeUxseUdzWFdqYUFHTlFBQT09Cg==";

    /// The version these tests run as, unless they say otherwise.
    const CURRENT: &str = "9.9.0";
    const FILE: &[u8] = b"0123456789abcdefghij";
    const NAME: &str = "PS4Upload-9.9.9-linux-x64.zip";
    const MIRRORED: &str = "/PS4Upload/9.9.9/PS4Upload-9.9.9-linux-x64.zip";
    const CHOSEN: Option<&str> = Some("sourceforge");

    /// What a fake server does with a request: its path, the start of its `Range`, its headers.
    type Answer = Box<dyn Fn(&str, Option<usize>, &str) -> Option<Vec<u8>> + Send + Sync>;
    type Seen = Arc<Mutex<Vec<String>>>;

    /// A server on this machine; `None` from `answer` keeps the connection open and says nothing.
    /// Returns its address and the paths it was asked for.
    fn serve(answer: Answer) -> (String, Seen) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Seen::default();
        let (log, answer) = (seen.clone(), Arc::new(answer));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let (log, answer) = (log.clone(), answer.clone());
                std::thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let text = String::from_utf8_lossy(&buf[..n]).into_owned();
                    let path = text.split(' ').nth(1).unwrap_or("").to_string();
                    let headers = text.to_ascii_lowercase();
                    let start = headers
                        .lines()
                        .find_map(|l| l.strip_prefix("range: bytes="))
                        .and_then(|v| v.trim().trim_end_matches('-').parse().ok());
                    let shown = match start {
                        Some(s) => format!("{path} from {s}"),
                        None => path.clone(),
                    };
                    log.lock().unwrap().push(shown);
                    match answer(&path, start, &headers) {
                        Some(bytes) => drop(stream.write_all(&bytes)),
                        // Until the other side gives up.
                        None => while stream.read(&mut buf).is_ok_and(|n| n > 0) {},
                    }
                });
            }
        });
        (base, seen)
    }

    fn reply(status: &str, extra: &str, body: &[u8]) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        out.extend_from_slice(body);
        out
    }

    fn not_found() -> Vec<u8> {
        reply("404 Not Found", "", b"")
    }

    /// `body`, or the rest of it, as a server that honours Range sends it.
    fn file(body: &[u8], start: Option<usize>) -> Vec<u8> {
        match start {
            Some(s) => reply(
                "206 Partial Content",
                &format!(
                    "Content-Range: bytes {s}-{}/{}\r\n",
                    body.len() - 1,
                    body.len()
                ),
                &body[s..],
            ),
            None => reply("200 OK", "", body),
        }
    }

    /// The rest of `body` promised, then the connection ends after `n` bytes.
    fn cut_off(body: &[u8], start: Option<usize>, n: usize) -> Vec<u8> {
        let mut out = file(body, start);
        out.truncate(out.len() - (body.len() - start.unwrap_or(0)) + n);
        out
    }

    /// github.com, with everything it should have.
    fn web() -> (String, Seen) {
        serve(Box::new(|path, start, _| {
            Some(file(
                if path.ends_with(".zip") { FILE } else { LATEST },
                start,
            ))
        }))
    }

    /// The API side, as GitHub answers: the release, then its files by id behind a redirect.
    fn api() -> (String, Seen) {
        serve(Box::new(|path, start, headers| {
            assert!(
                headers.contains("user-agent: ps4upload-updater"),
                "{headers}"
            );
            let release = format!(
                r#"{{"tag_name":"v9.9.9","draft":false,"assets":[
                    {{"id":1,"name":"latest.json","browser_download_url":"x"}},
                    {{"id":2,"name":"{NAME}","browser_download_url":"x"}}]}}"#
            );
            Some(match path {
                "/releases/latest" | "/releases/tags/v9.9.9" => {
                    reply("200 OK", "", release.as_bytes())
                }
                "/releases/assets/1" | "/releases/assets/2" => {
                    assert!(headers.contains("accept: application/octet-stream"));
                    reply("302 Found", &format!("Location: /files{path}\r\n"), b"")
                }
                "/files/releases/assets/1" => file(LATEST, start),
                "/files/releases/assets/2" => file(FILE, start),
                _ => not_found(),
            })
        }))
    }

    /// A mirror whose latest.json and latest.json.sig are these.
    fn mirror_of(manifest: &'static [u8], signature: &'static str) -> (String, Seen) {
        serve(Box::new(move |path, start, _| {
            Some(match path {
                "/PS4Upload/latest.json" => file(manifest, start),
                "/PS4Upload/latest.json.sig" => file(signature.as_bytes(), start),
                MIRRORED => file(FILE, start),
                _ => not_found(),
            })
        }))
    }

    fn good_mirror() -> (String, Seen) {
        mirror_of(LATEST, LATEST_SIG)
    }

    /// Accepts the connection and never says a word: a filter on the name.
    fn silent() -> (String, Seen) {
        serve(Box::new(|_, _, _| None))
    }

    /// Every connection there ends before an answer. (The port stays taken: a free one is soon
    /// another test's server.)
    fn nobody() -> String {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || listener.incoming().for_each(drop));
        base
    }

    /// GitHub with these servers behind its two names, and little patience: for one that keeps
    /// silent. The others have the app's own, so that a busy computer changes nothing.
    fn impatient(web: &str, api: &str) -> GitHub {
        let mut github = GitHub::at(web, api);
        github.patience = Duration::from_millis(500);
        github
    }

    fn only_github(github: &GitHub) -> Sources {
        Sources {
            github: github.clone(),
            mirrors: &[],
            key: KEY.into(),
        }
    }

    /// Everything the app has, with a mirror at `mirror` that the test key signs for.
    fn with_mirror(github: GitHub, mirror: &str) -> Sources {
        let base = Box::leak(format!("{mirror}/PS4Upload").into_boxed_str());
        let mirror = Mirror {
            id: "sourceforge",
            base,
            hosts: &["127.0.0.1"],
        };
        Sources {
            github,
            mirrors: Box::leak(Box::new([mirror])),
            key: KEY.into(),
        }
    }

    /// The version a check finds and where, for a copy of [`CURRENT`].
    async fn check(
        sources: &Sources,
        choice: Option<&str>,
    ) -> Result<(String, &'static str), String> {
        let found = newest_manifest(sources, false, choice, CURRENT, &|_| {}).await?;
        Ok((found.manifest.version, found.source))
    }

    fn found(version: &str, source: &'static str) -> Result<(String, &'static str), String> {
        Ok((version.to_string(), source))
    }

    fn scratch(name: &str) -> PathBuf {
        let d = crate::test_tmp::temp_path(format!("ps4u-sources-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.join("file.part")
    }

    fn sha_of(bytes: &[u8]) -> String {
        use sha2::Digest;
        let sum = sha2::Sha256::digest(bytes);
        sum.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Downloads the file a check offered; the place the last bytes came from.
    async fn download(
        sources: &Sources,
        choice: Option<&str>,
        part: &Path,
    ) -> Result<&'static str, String> {
        let url = sources.github.file_url("9.9.9", NAME);
        let mut from = "";
        let Verified { bytes, sha256 } = download_verified(
            routes_for(&url, sources, choice, false).unwrap(),
            part,
            1 << 20,
            Some(&sha_of(FILE)),
            &tokio::sync::Notify::new(),
            &mut |source, _, _| from = source,
            &|_| {},
        )
        .await?;
        assert_eq!((bytes, sha256), (FILE.len() as u64, sha_of(FILE)));
        assert_eq!(std::fs::read(part).unwrap(), FILE);
        Ok(from)
    }

    fn paths(seen: &Seen) -> Vec<String> {
        std::mem::take(&mut *seen.lock().unwrap())
    }

    /// Byte for byte what the app sent before there were other places to ask.
    #[tokio::test]
    async fn with_github_answering_the_requests_are_the_ones_they_always_were() {
        let heads = Seen::default();
        let log = heads.clone();
        let (web, web_seen) = serve(Box::new(move |path, start, headers| {
            log.lock().unwrap().push(headers.to_string());
            let body = if path.ends_with(".zip") { FILE } else { LATEST };
            Some(file(body, start))
        }));
        let host = web.trim_start_matches("http://").to_string();
        let (api, api_seen) = api();
        let (mirror, mirror_seen) = good_mirror();
        let sources = with_mirror(GitHub::at(&web, &api), &mirror);
        assert_eq!(check(&sources, None).await, found("9.9.9", GITHUB));
        assert_eq!(
            download(&sources, None, &scratch("usual")).await.unwrap(),
            GITHUB
        );
        let part = scratch("usual-rest");
        std::fs::write(&part, &FILE[..5]).unwrap();
        download(&sources, None, &part).await.unwrap();
        let latest = "/releases/latest/download/latest.json";
        let zip = format!("/releases/download/v9.9.9/{NAME}");
        assert_eq!(
            paths(&web_seen),
            [latest.to_string(), zip.clone(), format!("{zip} from 5")]
        );
        let zip = zip.to_ascii_lowercase();
        assert_eq!(
            paths(&heads),
            [
                format!("get {latest} http/1.1\r\naccept: */*\r\nhost: {host}\r\n\r\n"),
                format!("get {zip} http/1.1\r\naccept: */*\r\nhost: {host}\r\n\r\n"),
                format!(
                    "get {zip} http/1.1\r\nrange: bytes=5-\r\naccept: */*\r\nhost: {host}\r\n\r\n"
                ),
            ]
        );
        assert!(paths(&api_seen).is_empty());
        assert!(paths(&mirror_seen).is_empty());
    }

    #[tokio::test]
    async fn a_silent_github_is_answered_by_its_other_address() {
        // One that accepts and says nothing, and one that hangs up.
        let (quiet, quiet_seen) = silent();
        for web in [quiet, nobody()] {
            let (api, api_seen) = api();
            let (mirror, mirror_seen) = good_mirror();
            let sources = with_mirror(impatient(&web, &api), &mirror);
            assert_eq!(check(&sources, None).await, found("9.9.9", GITHUB));
            assert_eq!(
                paths(&api_seen),
                [
                    "/releases/latest",
                    "/releases/assets/1",
                    "/files/releases/assets/1"
                ]
            );
            // The file: one more API request, the release is known, and no wait for github.com.
            paths(&quiet_seen);
            let from = download(&sources, None, &scratch("other")).await;
            assert_eq!(from.unwrap(), GITHUB);
            assert!(paths(&quiet_seen).is_empty());
            assert_eq!(
                paths(&api_seen),
                ["/releases/assets/2", "/files/releases/assets/2"]
            );
            assert!(paths(&mirror_seen).is_empty());
        }
    }

    #[tokio::test]
    async fn a_download_alone_finds_the_other_address_too() {
        // The check went through, github.com went silent before the download.
        let (api, api_seen) = api();
        let sources = only_github(&impatient(&silent().0, &api));
        download(&sources, None, &scratch("alone")).await.unwrap();
        assert_eq!(
            paths(&api_seen)[..2],
            ["/releases/tags/v9.9.9", "/releases/assets/2"]
        );
    }

    #[tokio::test]
    async fn an_answer_that_is_no_file_is_not_silence() {
        for (status, extra, code) in [
            ("404 Not Found", "", "update_http"),
            (
                "429 Too Many Requests",
                "Retry-After: 60\r\n",
                "update_rate_limited",
            ),
            ("503 Service Unavailable", "", "update_http"),
        ] {
            let (web, _) = serve(Box::new(move |_, _, _| Some(reply(status, extra, b""))));
            let (api, api_seen) = api();
            let (mirror, mirror_seen) = good_mirror();
            let sources = with_mirror(GitHub::at(&web, &api), &mirror);
            let e = check(&sources, None).await.unwrap_err();
            assert!(e.contains(code), "{e}");
            let e = download(&sources, None, &scratch("answer")).await;
            assert!(e.unwrap_err().contains("update_http"));
            assert!(paths(&api_seen).is_empty(), "{status}");
            assert!(paths(&mirror_seen).is_empty(), "{status}");
        }
    }

    #[tokio::test]
    async fn a_slow_github_still_counts_when_the_other_address_fails() {
        // Slower than the patience, and the API is blocked: worked before, works now.
        let (web, _) = serve(Box::new(|path, start, _| {
            std::thread::sleep(Duration::from_millis(1500));
            Some(file(
                if path.ends_with(".zip") { FILE } else { LATEST },
                start,
            ))
        }));
        let sources = only_github(&impatient(&web, &nobody()));
        assert_eq!(check(&sources, None).await, found("9.9.9", GITHUB));
        download(&sources, None, &scratch("slow")).await.unwrap();
    }

    #[tokio::test]
    async fn a_remembered_address_that_stops_working_gives_way_to_github() {
        // It worked, then the API's rate limit: github.com is asked, and is the first from then.
        let (web, web_seen) = web();
        let (api, api_seen) = serve(Box::new(|_, _, _| {
            Some(reply("403 Forbidden", "x-ratelimit-remaining: 0\r\n", b""))
        }));
        let sources = only_github(&GitHub::at(&web, &api));
        sources.github.api_worked(true);
        assert_eq!(check(&sources, None).await, found("9.9.9", GITHUB));
        assert_eq!(paths(&api_seen).len(), 1);
        sources.github.api_worked(true);
        let part = scratch("gives-way");
        download(&sources, None, &part).await.unwrap();
        assert_eq!(paths(&api_seen).len(), 1);
        assert_eq!(paths(&web_seen).len(), 2);
        download(&sources, None, &part).await.unwrap();
        assert!(paths(&api_seen).is_empty());
    }

    #[tokio::test]
    async fn a_transfer_that_breaks_off_goes_on_from_the_next_place_and_the_next() {
        let (web, web_seen) = serve(Box::new(|_, start, _| Some(cut_off(FILE, start, 8))));
        let (whole_api, whole_api_seen) = api();
        let sources = only_github(&GitHub::at(&web, &whole_api));
        download(&sources, None, &scratch("half")).await.unwrap();
        assert_eq!(paths(&web_seen).len(), 1);
        // The Range goes through the redirect.
        assert_eq!(
            paths(&whole_api_seen)[1..],
            [
                "/releases/assets/2 from 8",
                "/files/releases/assets/2 from 8"
            ]
        );

        let (api, _) = serve(Box::new(|path, start, _| {
            Some(match path {
                "/releases/tags/v9.9.9" => reply(
                    "200 OK",
                    "",
                    format!(
                        r#"{{"tag_name":"v9.9.9","assets":[{{"id":2,"name":"{NAME}","browser_download_url":"x"}}]}}"#
                    )
                    .as_bytes(),
                ),
                _ => cut_off(FILE, start, 4),
            })
        }));
        let (mirror, mirror_seen) = good_mirror();
        let sources = with_mirror(GitHub::at(&web, &api), &mirror);
        let from = download(&sources, None, &scratch("thirds")).await;
        assert_eq!(from.unwrap(), "sourceforge");
        assert_eq!(paths(&mirror_seen), [format!("{MIRRORED} from 12")]);
    }

    #[tokio::test]
    async fn with_nobody_answering_the_reason_is_githubs_own() {
        let sources = with_mirror(GitHub::at(&nobody(), &nobody()), &nobody());
        for choice in [None, CHOSEN] {
            let e = check(&sources, choice).await.unwrap_err();
            assert!(e.contains("update_network"), "{e}");
            let part = scratch("nobody");
            std::fs::write(&part, &FILE[..5]).unwrap();
            let e = download(&sources, choice, &part).await.unwrap_err();
            assert!(e.contains("update_interrupted"), "{e}");
            assert_eq!(std::fs::read(&part).unwrap(), &FILE[..5], "kept");
        }
    }

    #[tokio::test]
    async fn the_prerelease_channel_is_githubs_alone_at_either_address() {
        let list = |web: &str| {
            format!(
                r#"[{{"tag_name":"v10","draft":true,"assets":[]}},
                    {{"tag_name":"v9.9.9","assets":[{{"id":1,"name":"latest.json",
                      "browser_download_url":"{web}/releases/download/v9.9.9/latest.json"}}]}}]"#
            )
        };
        let (mirror, mirror_seen) = good_mirror();
        let (up, up_seen) = serve(Box::new(|_, _, _| {
            Some(reply("200 OK", "", br#"{"version":"9.9.9-rc1"}"#))
        }));
        for (web, want) in [(up, "9.9.9-rc1"), (nobody(), "9.9.9")] {
            let list = list(&web);
            let (api, api_seen) = serve(Box::new(move |path, _, _| {
                Some(match path {
                    "/releases?per_page=10" => reply("200 OK", "", list.as_bytes()),
                    "/releases/assets/1" => reply("200 OK", "", LATEST),
                    _ => not_found(),
                })
            }));
            let sources = with_mirror(GitHub::at(&web, &api), &mirror);
            let got = newest_manifest(&sources, true, CHOSEN, CURRENT, &|_| {}).await;
            let got = got.unwrap();
            assert_eq!((got.manifest.version.as_str(), got.source), (want, GITHUB));
            if want == "9.9.9-rc1" {
                assert_eq!(paths(&api_seen), ["/releases?per_page=10"]);
                assert_eq!(paths(&up_seen), ["/releases/download/v9.9.9/latest.json"]);
            }
        }
        // And nobody else when GitHub is out of reach.
        let sources = with_mirror(GitHub::at(&nobody(), &nobody()), &mirror);
        let got = newest_manifest(&sources, true, CHOSEN, CURRENT, &|_| {}).await;
        assert!(got.unwrap_err().contains("update_network"));
        let url = sources.github.file_url("9.9.9", NAME);
        let places = |prerelease| {
            routes_for(&url, &sources, CHOSEN, prerelease)
                .unwrap()
                .len()
        };
        assert_eq!((places(true), places(false)), (2, 3));
        assert!(paths(&mirror_seen).is_empty());
    }

    #[test]
    fn only_this_projects_release_files_have_another_address() {
        let g = &sources().github;
        let ours = "https://github.com/phantomptr/ps4upload/releases/download/";
        assert_eq!(
            g.release_file(&g.file_url("14.0.17", NAME)),
            Some(("v14.0.17", NAME))
        );
        assert!(g.file_url("14.0.17", NAME).starts_with(ours));
        for other in [
            "https://github.com/someone/else/releases/download/v1/a.zip".to_string(),
            "https://github.com/phantomptr/ps4upload.evil/releases/download/v1/a.zip".into(),
            format!("{ours}v1/a/b.zip"),
            format!("{ours}../a.zip"),
            format!("{ours}v1/a.zip?x=1"),
            format!("{ours}v1/"),
        ] {
            assert_eq!(g.release_file(&other), None, "{other}");
        }
    }

    #[tokio::test]
    async fn a_mirror_is_asked_only_when_github_is_silent_at_both_addresses() {
        for (web, api) in [(silent().0, silent().0), (nobody(), nobody())] {
            let (mirror, mirror_seen) = good_mirror();
            let sources = with_mirror(impatient(&web, &api), &mirror);
            let from = download(&sources, None, &scratch("mirror-used")).await;
            assert_eq!(from.unwrap(), "sourceforge");
            assert_eq!(paths(&mirror_seen), [MIRRORED]);
        }
        let (mirror, mirror_seen) = good_mirror();
        let sources = with_mirror(GitHub::at(&nobody(), &nobody()), &mirror);
        assert_eq!(check(&sources, None).await, found("9.9.9", "sourceforge"));
        assert_eq!(
            paths(&mirror_seen),
            ["/PS4Upload/latest.json", "/PS4Upload/latest.json.sig"]
        );
    }

    /// Everything takes the connection and says nothing, until the requests' own limits.
    #[tokio::test]
    async fn a_check_gets_to_the_mirror_when_all_of_github_says_nothing() {
        let (mirror, _) = good_mirror();
        let sources = with_mirror(impatient(&silent().0, &silent().0), &mirror);
        assert_eq!(check(&sources, None).await, found("9.9.9", "sourceforge"));
    }

    #[tokio::test]
    async fn a_mirror_without_our_signature_over_its_manifest_did_not_answer() {
        let changed: &'static [u8] = Box::leak(
            String::from_utf8_lossy(LATEST)
                .replace("6bc14bdc", "00000000")
                .into_bytes()
                .into_boxed_slice(),
        );
        assert_ne!(changed, LATEST);
        for (what, manifest, signature) in [
            ("another version's", LATEST, FOR_ANOTHER_VERSION),
            ("one for no version", LATEST, FOR_NO_VERSION),
            ("a stranger's", LATEST, STRANGERS),
            ("an older manifest's", LATEST, OLD_SIG),
            ("over other bytes", changed, LATEST_SIG),
            ("no base64", LATEST, "<html>"),
            ("empty", LATEST, ""),
        ] {
            let (mirror, _) = mirror_of(manifest, signature);
            let sources = with_mirror(GitHub::at(&nobody(), &nobody()), &mirror);
            for choice in [None, CHOSEN] {
                let e = check(&sources, choice).await.unwrap_err();
                assert!(e.contains("update_network"), "{what}: {e}");
            }
            // GitHub has it: that one counts, whatever was chosen.
            let sources = with_mirror(GitHub::at(&web().0, &nobody()), &mirror);
            assert_eq!(check(&sources, CHOSEN).await, found("9.9.9", GITHUB));
        }
        // No latest.json.sig at all.
        let (mirror, _) = serve(Box::new(|path, _, _| {
            Some(match path {
                "/PS4Upload/latest.json" => reply("200 OK", "", LATEST),
                _ => not_found(),
            })
        }));
        let sources = with_mirror(GitHub::at(&nobody(), &nobody()), &mirror);
        let e = check(&sources, None).await.unwrap_err();
        assert!(e.contains("update_network"), "{e}");
        // The app's own key, not the one these tests made up.
        let (mirror, _) = good_mirror();
        let mut ours = with_mirror(GitHub::at(&nobody(), &nobody()), &mirror);
        ours.key = super::sources().key.clone();
        assert!(check(&ours, None).await.is_err());
    }

    /// A release is being copied: the new latest.json.sig is there, latest.json is still the old
    /// one (or the other way round). No answer for now, said only in the log.
    #[tokio::test]
    async fn a_mirror_between_two_uploads_did_not_answer_and_the_next_check_works() {
        for (manifest, signature) in [(OLD, LATEST_SIG), (LATEST, OLD_SIG)] {
            let complete = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let now = complete.clone();
            let (mirror, _) = serve(Box::new(move |path, start, _| {
                let done = now.load(std::sync::atomic::Ordering::SeqCst);
                Some(match path {
                    "/PS4Upload/latest.json" => file(if done { LATEST } else { manifest }, start),
                    "/PS4Upload/latest.json.sig" => {
                        file(if done { LATEST_SIG } else { signature }.as_bytes(), start)
                    }
                    _ => not_found(),
                })
            }));
            let lines = Seen::default();
            let log = |line: &str| lines.lock().unwrap().push(line.to_string());
            // Chosen, and GitHub answers: its release, and no error.
            let up = with_mirror(GitHub::at(&web().0, &nobody()), &mirror);
            let got = newest_manifest(&up, false, CHOSEN, CURRENT, &log).await;
            assert_eq!(got.unwrap().source, GITHUB);
            let said = paths(&lines);
            assert_eq!(said.len(), 1);
            assert!(said[0].starts_with("sourceforge not used: "), "{said:?}");
            assert!(said[0].contains("update_bad_signature"), "{said:?}");
            // GitHub is out too: the same as with no mirror at all, not a word about signatures.
            let out = with_mirror(GitHub::at(&nobody(), &nobody()), &mirror);
            let e = newest_manifest(&out, false, None, CURRENT, &log).await;
            let e = e.unwrap_err();
            assert!(e.contains("update_network"), "{e}");
            assert!(!e.contains("signature"), "{e}");
            assert!(paths(&lines).iter().any(|l| l.contains("bad_signature")));
            // The copy is complete: the same app, the next check.
            complete.store(true, std::sync::atomic::Ordering::SeqCst);
            assert_eq!(check(&up, CHOSEN).await, found("9.9.9", "sourceforge"));
            assert_eq!(check(&out, None).await, found("9.9.9", "sourceforge"));
        }
    }

    /// An old manifest carries a good signature for its version. GitHub's newer one wins, now and
    /// for the rest of the run; and an app newer than the manifest learns nothing from it.
    #[tokio::test]
    async fn an_old_signed_manifest_hides_nothing_newer() {
        let (mirror, _) = mirror_of(OLD, OLD_SIG);
        for web in [web().0, silent().0] {
            // The second is github.com silent: its other address says it.
            let sources = with_mirror(impatient(&web, &api().0), &mirror);
            for choice in [None, CHOSEN] {
                assert_eq!(check(&sources, choice).await, found("9.9.9", GITHUB));
            }
        }

        // GitHub said 9.9.9, then went silent.
        let up = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let still = up.clone();
        let (web, _) = serve(Box::new(move |_, start, _| {
            let up = still.load(std::sync::atomic::Ordering::SeqCst);
            Some(if up { file(LATEST, start) } else { Vec::new() })
        }));
        let sources = with_mirror(GitHub::at(&web, &nobody()), &mirror);
        assert_eq!(check(&sources, None).await, found("9.9.9", GITHUB));
        up.store(false, std::sync::atomic::Ordering::SeqCst);
        for choice in [None, CHOSEN] {
            let e = check(&sources, choice).await.unwrap_err();
            assert!(e.contains("update_network"), "{e}");
        }

        // Nothing newer known: it is what there is, but not for a copy that is newer itself.
        let sources = with_mirror(GitHub::at(&nobody(), &nobody()), &mirror);
        assert_eq!(check(&sources, None).await, found("9.9.8", "sourceforge"));
        for (current, good) in [("9.9.8", true), ("9.9.9", false), ("10.0.0", false)] {
            let got = newest_manifest(&sources, false, None, current, &|_| {}).await;
            assert_eq!(got.is_ok(), good, "{current}");
        }
    }

    /// The signed manifest in these tests names files on another host. Only the names count.
    #[tokio::test]
    async fn a_mirrors_manifest_gives_names_and_no_addresses() {
        assert!(String::from_utf8_lossy(LATEST).contains("https://evil.example/"));
        let (mirror, _) = good_mirror();
        let sources = with_mirror(GitHub::at(&nobody(), &nobody()), &mirror);
        let got = newest_manifest(&sources, false, None, CURRENT, &|_| {}).await;
        let assets = got.unwrap().manifest.assets;
        let at = |name: &str| sources.github.file_url("9.9.9", name);
        assert_eq!(assets["linux-x86_64"], at(NAME));
        assert_eq!(assets["android"], at("PS4Upload-9.9.9-android.apk"));
        // What a check then offers is on github.com, and allowed there.
        let real = super::sources().github.file_url("9.9.9", NAME);
        assert!(crate::updates::is_safe_update_url(&real));
    }

    /// An APK has no signature of ours in latest.json: its SHA-256 is as good as the manifest it
    /// is in, so one changed on a mirror has to fail there, before anything is offered.
    #[test]
    fn a_phones_checksum_is_covered_by_the_signature_of_the_manifest() {
        let sources = only_github(&sources().github);
        let good = signed_manifest(&sources, LATEST, LATEST_SIG.as_bytes()).unwrap();
        let (sha256, signature) = crate::updates::published(&good, "android");
        assert_eq!((sha256, signature), (sha_of(FILE), String::new()));
        let forged = String::from_utf8_lossy(LATEST).replace(
            &format!(r#""android":"{}""#, sha_of(FILE)),
            &format!(r#""android":"{}""#, sha_of(b"another APK")),
        );
        assert_ne!(forged.as_bytes(), LATEST);
        let e = signed_manifest(&sources, forged.as_bytes(), LATEST_SIG.as_bytes()).unwrap_err();
        assert!(e.contains("update_bad_signature"), "{e}");
    }

    #[tokio::test]
    async fn a_chosen_mirror_goes_first_and_anything_else_said_is_automatic() {
        let (web, web_seen) = web();
        let (mirror, mirror_seen) = good_mirror();
        let sources = with_mirror(GitHub::at(&web, &nobody()), &mirror);
        let part = scratch("chosen");
        assert_eq!(check(&sources, CHOSEN).await, found("9.9.9", "sourceforge"));
        // GitHub was asked too, whether it has a newer one. For the file it is not.
        assert_eq!(paths(&web_seen).len(), 1);
        let from = download(&sources, CHOSEN, &part).await.unwrap();
        assert_eq!(from, "sourceforge");
        assert!(paths(&web_seen).is_empty());
        // A page can only name a mirror of ours, not bring one.
        paths(&mirror_seen);
        for said in [
            "github",
            "",
            "SourceForge",
            "https://evil.example/latest.json",
        ] {
            assert_eq!(check(&sources, Some(said)).await, found("9.9.9", GITHUB));
            assert_eq!(download(&sources, Some(said), &part).await.unwrap(), GITHUB);
        }
        assert!(paths(&mirror_seen).is_empty());
        // The chosen one is out: GitHub.
        let sources = with_mirror(GitHub::at(&web, &nobody()), &nobody());
        assert_eq!(check(&sources, CHOSEN).await, found("9.9.9", GITHUB));
        assert_eq!(download(&sources, CHOSEN, &part).await.unwrap(), GITHUB);
        // GitHub is out: the chosen one, without waiting for GitHub's own long limits.
        let sources = with_mirror(impatient(&silent().0, &silent().0), &mirror);
        let started = Instant::now();
        assert_eq!(check(&sources, CHOSEN).await, found("9.9.9", "sourceforge"));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[tokio::test]
    async fn a_mirrors_wrong_file_is_refused_and_github_asked() {
        let (mirror, mirror_seen) = serve(Box::new(|_, start, _| {
            Some(file(b"not the release's", start))
        }));
        let (web, web_seen) = web();
        let sources = with_mirror(GitHub::at(&web, &nobody()), &mirror);
        let from = download(&sources, CHOSEN, &scratch("wrong")).await;
        assert_eq!(from.unwrap(), GITHUB);
        assert_eq!(paths(&mirror_seen).len(), 1);
        let zip = format!("/releases/download/v9.9.9/{NAME}");
        assert_eq!(paths(&web_seen), [zip], "from the start, not the rest");
        // Nobody else has it: nothing is kept.
        let sources = with_mirror(GitHub::at(&nobody(), &nobody()), &mirror);
        let part = scratch("wrong-only");
        assert!(download(&sources, None, &part).await.is_err());
        assert!(!part.exists());
    }

    #[tokio::test]
    async fn a_mirror_can_not_send_the_app_to_another_host() {
        // The same server under a name that is not the mirror's.
        let (elsewhere, elsewhere_seen) = good_mirror();
        let elsewhere = elsewhere.replace("127.0.0.1", "localhost");
        let (mirror, mirror_seen) = serve(Box::new(move |path, _, _| {
            let to = format!("Location: {elsewhere}{path}\r\n");
            Some(reply("302 Found", &to, b""))
        }));
        let sources = with_mirror(GitHub::at(&nobody(), &nobody()), &mirror);
        assert!(check(&sources, None).await.is_err());
        let part = scratch("elsewhere");
        assert!(download(&sources, None, &part).await.is_err());
        assert_eq!(paths(&mirror_seen), ["/PS4Upload/latest.json", MIRRORED]);
        assert!(paths(&elsewhere_seen).is_empty());
    }

    #[test]
    fn a_mirrors_hosts_are_its_own_names_over_https() {
        let sourceforge = &MIRRORS[0];
        let allows = |url: &str| sourceforge.allows(&reqwest::Url::parse(url).unwrap());
        assert!(allows(&sourceforge.manifest_url()));
        assert!(allows(&sourceforge.file_url("14.1.0", NAME)));
        assert!(allows("https://zenlayer.dl.sourceforge.net/project/x"));
        for other in [
            "http://zenlayer.dl.sourceforge.net/project/x",
            "https://dl.sourceforge.net.evil.example/x",
            "https://evildl.sourceforge.net/x",
            "https://sourceforge.net/projects/x",
            "https://downloads.sourceforge.net@evil.example/x",
        ] {
            assert!(!allows(other), "{other}");
        }
    }

    #[cfg(feature = "update-test")]
    #[test]
    fn a_test_build_takes_its_mirror_from_the_environment() {
        std::env::set_var("PS4UPLOAD_TEST_MIRROR", "http://127.0.0.1:8000/PS4Upload/");
        let mirror = for_a_test().unwrap()[0];
        std::env::remove_var("PS4UPLOAD_TEST_MIRROR");
        assert_eq!(
            mirror.manifest_url(),
            "http://127.0.0.1:8000/PS4Upload/latest.json"
        );
        let allows = |url: &str| mirror.allows(&reqwest::Url::parse(url).unwrap());
        assert!(allows(&mirror.file_url("9.9.9", NAME)));
        assert!(!allows("http://127.0.0.2:8000/x"));
        assert!(for_a_test().is_none());
    }

    #[tokio::test]
    async fn a_page_in_place_of_the_file_costs_nothing_of_what_is_there() {
        let (mirror, _) = serve(Box::new(|_, _, _| {
            Some(reply(
                "200 OK",
                "Content-Type: text/html; charset=utf-8\r\n",
                b"<html>your download starts soon",
            ))
        }));
        let sources = with_mirror(GitHub::at(&nobody(), &nobody()), &mirror);
        let part = scratch("page");
        std::fs::write(&part, &FILE[..5]).unwrap();
        assert!(download(&sources, None, &part).await.is_err());
        assert_eq!(std::fs::read(&part).unwrap(), &FILE[..5]);
    }
}
