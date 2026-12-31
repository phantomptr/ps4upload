//! Asking the person before a tool that can lose something runs.
//!
//! The annotations only hint: whether anyone is asked was up to the AI app. A client that says it
//! can put a question to its user (the 2026-07-28 revision's `elicitation` capability, form mode)
//! now gets one from the engine itself: the first call answers `input_required`, and the tool runs
//! when the same call comes back with a yes. A client without that capability works as before.
//!
//! An approval is a random ticket kept here, not signed data the client carries: it holds for one
//! run of exactly the call that was shown (tool and arguments), from the same address, for five
//! minutes.
//!
//! The box comes ticked: sending the form is the person's yes, and an app that wants the box
//! touched before it lets anyone press Accept left them stuck. It is still required, and still has
//! to come back as true: an app that says "accept" without having shown a form sends none. One that
//! fills the form in by itself could send it, though, so an answer nobody had the time to give
//! ([`HUMAN`]) is nobody's: an app was seen to answer within a millisecond (PS5Upload #1315).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use super::jsonrpc::META_CLIENT_CAPABILITIES;

/// The question's key in `inputRequests` and `inputResponses`.
const KEY: &str = "confirm";
const TTL: Duration = Duration::from_secs(300);
/// Quicker than anyone reads the question and presses a key.
const HUMAN: Duration = Duration::from_secs(1);
/// Questions open at once; the oldest goes first.
const OPEN_MAX: usize = 64;
/// Said first in the question, whatever else the call carries: what decides what it does.
const FIRST: [&str; 3] = ["method", "path", "query"];
/// The most of one value the question shows: its start and its end, so nothing hides behind a long
/// beginning.
const HEAD_MAX: usize = 200;
const TAIL_MAX: usize = 120;
/// Lines of values in the question; how many more there are is said.
const VALUES_MAX: usize = 16;
/// `0` leaves the asking to the AI app, for an agent that runs with nobody there.
const ENV: &str = "PS4UPLOAD_MCP_ASK";

/// The tools worth a question: what they take away does not come back by itself. Not every tool
/// marked destructive: a question per button press would make Remote Play unusable.
const ASKS: [&str; 14] = [
    "cleanup_apply",
    "files_delete",
    "files_write",
    "games_stop",
    "games_uninstall",
    "health_fix",
    "payloads_send",
    "power_control",
    "processes_kill",
    "profile_activate",
    "profile_restore",
    "saves_restore",
    "shell_run",
    "user_delete",
];

struct Ticket {
    digest: [u8; 32],
    at: Instant,
}

pub(crate) struct Asks {
    on: bool,
    /// [`HUMAN`]; tests answer at once.
    at_least: Duration,
    open: Mutex<HashMap<String, Ticket>>,
}

/// What to do with a tool call.
#[derive(Debug, PartialEq)]
pub(crate) enum Verdict {
    /// Nothing to ask, or the person said yes.
    Run,
    /// The `input_required` result to answer with.
    Ask(Value),
    /// The person said no: how, for the log.
    Declined(&'static str),
    /// An answer came back that is neither a yes nor a no, so nobody is known to have decided.
    Unanswered(NoAnswer),
}

/// Why an answer decided nothing. The client reports it; whether the form was ever on a screen
/// is not something the engine can see.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum NoAnswer {
    /// `cancel`: closed without a choice, or the client gave up by itself.
    Cancelled,
    /// `accept` without the field that says what was allowed.
    Incomplete,
    /// No action the standard knows.
    Unreadable,
    /// Sooner than a person can: the app answered by itself. What it said, for the log.
    TooSoon(&'static str),
}

impl NoAnswer {
    pub(crate) fn for_log(self) -> String {
        match self {
            Self::Cancelled => "cancelled".into(),
            Self::Incomplete => "accepted without the \"confirm\" field".into(),
            Self::Unreadable => "not an answer the standard knows".into(),
            Self::TooSoon(what) => {
                format!("sent by the app itself, sooner than anyone could read it ({what})")
            }
        }
    }
}

impl NoAnswer {
    /// What the AI agent is told, so that it does not say that the person refused.
    pub(crate) fn for_the_agent(self) -> &'static str {
        match self {
            Self::TooSoon(_) => {
                "Nothing was done: this AI app answered the question by itself, before the user \
                 could have seen it. The user did not refuse. Tell them this, and that the app's \
                 approval settings may be the reason (in Codex, Full Access answers every question \
                 with no; \"on request\" shows them). Don't try it another way; they can do it in \
                 PS4Upload themselves."
            }
            _ => {
                "Nothing was done: the question to the user came back without a yes or a no. The \
                 AI app closed it, or could not show it. The user did not refuse. Tell them this \
                 and don't try it another way; they can do it in PS4Upload themselves, or ask you \
                 to try again."
            }
        }
    }
}

/// Only a sent form with the box ticked is a yes; everything else keeps the tool from running.
fn verdict_of(answer: &Value) -> Verdict {
    match answer.get("action").and_then(Value::as_str) {
        Some("accept") => match answer.get("content").and_then(|c| c.get(KEY)) {
            Some(Value::Bool(true)) => Verdict::Run,
            Some(Value::Bool(false)) => Verdict::Declined("accepted with the box not ticked"),
            _ => Verdict::Unanswered(NoAnswer::Incomplete),
        },
        Some("decline") => Verdict::Declined("declined"),
        Some("cancel") => Verdict::Unanswered(NoAnswer::Cancelled),
        _ => Verdict::Unanswered(NoAnswer::Unreadable),
    }
}

/// An answer that came `after` the question. None of a person's comes sooner than `at_least`.
fn timed(verdict: Verdict, after: Duration, at_least: Duration) -> Verdict {
    if after >= at_least {
        return verdict;
    }
    match verdict {
        Verdict::Run => Verdict::Unanswered(NoAnswer::TooSoon("accepted")),
        Verdict::Declined(how) => Verdict::Unanswered(NoAnswer::TooSoon(how)),
        other => other,
    }
}

impl Asks {
    pub(crate) fn from_environment() -> Self {
        let at_least = if cfg!(test) { Duration::ZERO } else { HUMAN };
        Self::new(
            std::env::var(ENV).map_or(true, |v| v.trim() != "0"),
            at_least,
        )
    }

    pub(crate) fn new(on: bool, at_least: Duration) -> Self {
        Self {
            on,
            at_least,
            open: Mutex::default(),
        }
    }

    /// `who` is the caller's address; `params` the whole `tools/call` parameters.
    pub(crate) fn check(
        &self,
        tool: &str,
        title: &str,
        arguments: &Map<String, Value>,
        who: &str,
        params: &Value,
    ) -> Verdict {
        if !self.on || !worth_asking(tool, arguments) || !can_ask(params) {
            return Verdict::Run;
        }
        let digest = digest_of(tool, arguments, who);
        let answer = params.get("inputResponses").and_then(|r| r.get(KEY));
        let state = params.get("requestState").and_then(Value::as_str);
        if let (Some(answer), Some(state)) = (answer, state) {
            if let Some(after) = self.redeem(state, &digest) {
                return timed(verdict_of(answer), after, self.at_least);
            }
            // Spent, too old, or for another call: ask again.
        }
        Verdict::Ask(self.question(title, arguments, digest))
    }

    /// Uses the ticket up, whatever the answer was: how long ago the question was asked, when it
    /// was this one.
    fn redeem(&self, state: &str, digest: &[u8; 32]) -> Option<Duration> {
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        let ticket = open.remove(state)?;
        let after = ticket.at.elapsed();
        (ticket.digest == *digest && after < TTL).then_some(after)
    }

    fn question(&self, title: &str, arguments: &Map<String, Value>, digest: [u8; 32]) -> Value {
        let state = random_id();
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        open.retain(|_, t| t.at.elapsed() < TTL);
        if open.len() >= OPEN_MAX {
            if let Some(oldest) = open
                .iter()
                .min_by_key(|(_, t)| t.at)
                .map(|(k, _)| k.clone())
            {
                open.remove(&oldest);
            }
        }
        open.insert(
            state.clone(),
            Ticket {
                digest,
                at: Instant::now(),
            },
        );
        json!({
            "resultType": "input_required",
            "inputRequests": { KEY: {
                "method": "elicitation/create",
                "params": {
                    "mode": "form",
                    "message": message(title, arguments),
                    "requestedSchema": {
                        "type": "object",
                        "properties": { KEY: {
                            "type": "boolean", "title": "Allow it once", "default": true,
                        } },
                        "required": [KEY],
                    },
                },
            }},
            "requestState": state,
        })
    }
}

/// What the person reads. Short, and the PS4 in its first line: an app may show only the first few.
fn message(title: &str, arguments: &Map<String, Value>) -> String {
    let mut rest = arguments.clone();
    let console = rest.remove("console");
    let on = match console.as_ref().and_then(Value::as_str) {
        Some(console) => format!("your PS4 ({})", shorten(console)),
        None => "your PS4".to_string(),
    };
    let loses = if says(arguments, "reinstall") {
        " This uninstalls the game first."
    } else if arguments.get("keep").is_some_and(Value::is_u64) {
        " Older automatic save backups past `keep` are deleted."
    } else if says(arguments, "overwrite") {
        " Files already there are replaced."
    } else {
        ""
    };
    format!(
        "An AI agent wants to do this on {on}: {title}.{loses}\n{}",
        shown(&rest)
    )
    .trim_end()
    .to_string()
}

fn says(arguments: &Map<String, Value>, flag: &str) -> bool {
    arguments.get(flag).and_then(Value::as_bool) == Some(true)
}

/// Asked about only with this argument set: without it they take nothing away.
const ASKS_WITH: [(&str, &str); 4] = [
    ("files_copy", "overwrite"),
    ("files_extract", "overwrite"),
    ("files_move", "overwrite"),
    ("queue_resume", "reinstall"),
];

/// `api_request` reaches every route, so anything but a read through it is asked about too.
fn worth_asking(tool: &str, arguments: &Map<String, Value>) -> bool {
    if tool == "api_request" {
        let method = arguments.get("method").and_then(Value::as_str);
        return method.is_some_and(|m| !m.trim().eq_ignore_ascii_case("GET"));
    }
    // Fewer versions kept: the older save backups go at the next one.
    let prunes =
        tool == "saves_auto_backup_set" && arguments.get("keep").is_some_and(Value::is_u64);
    prunes
        || ASKS.contains(&tool)
        || ASKS_WITH
            .iter()
            .any(|(name, flag)| *name == tool && says(arguments, flag))
}

/// Whether this request's client can show a form. An empty `elicitation` object means form mode.
/// Never remembered from an earlier request: the revision forbids it.
fn can_ask(params: &Value) -> bool {
    params
        .get("_meta")
        .and_then(|m| m.get(META_CLIENT_CAPABILITIES))
        .and_then(|c| c.get("elicitation"))
        .and_then(Value::as_object)
        .is_some_and(|e| e.is_empty() || e.contains_key("form"))
}

fn digest_of(tool: &str, arguments: &Map<String, Value>, who: &str) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(json!([who, tool, sorted(&Value::Object(arguments.clone()))]).to_string());
    hash.finalize().into()
}

/// The same arguments in another order are the same call.
fn sorted(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut pairs: Vec<_> = map.iter().collect();
            pairs.sort_by_key(|(k, _)| k.as_str());
            pairs
                .into_iter()
                .map(|(k, v)| json!([k, sorted(v)]))
                .collect()
        }
        Value::Array(items) => items.iter().map(sorted).collect(),
        other => other.clone(),
    }
}

/// The arguments as the question shows them, one a line: [`FIRST`], then the rest. An object (a
/// request's body) is shown field by field, each shortened by itself.
fn shown(arguments: &Map<String, Value>) -> String {
    let first = FIRST
        .iter()
        .filter_map(|k| arguments.get_key_value(*k))
        .collect::<Vec<_>>();
    let rest = arguments
        .iter()
        .filter(|(k, _)| !FIRST.contains(&k.as_str()));
    let mut lines = Vec::new();
    for (name, value) in first.into_iter().chain(rest) {
        match value {
            Value::Object(fields) if !fields.is_empty() => {
                for (field, value) in fields {
                    lines.push(line(&format!("{name}.{field}"), value));
                }
            }
            value => lines.push(line(name, value)),
        }
    }
    let more = lines.len().saturating_sub(VALUES_MAX);
    lines.truncate(VALUES_MAX);
    if more > 0 {
        lines.push(format!("… and {more} more value(s), not shown"));
    }
    lines.join("\n")
}

fn line(name: &str, value: &Value) -> String {
    // The question goes back to the AI app: a password in the call is not said again.
    let field = name.rsplit('.').next().unwrap_or(name).to_ascii_lowercase();
    if field.ends_with("password") || field.ends_with("passphrase") {
        return format!("{}: (not shown)", shorten(name));
    }
    let value = match value {
        Value::String(s) => shorten(s),
        other => shorten(&other.to_string()),
    };
    format!("{}: {value}", shorten(name))
}

/// `text` on one line, with no character that hides or turns text around; a long one as its start
/// and its end, with how much is left out between them.
fn shorten(text: &str) -> String {
    let c: Vec<char> = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .filter(|c| !crate::join_chat::invisible(*c))
        .collect();
    if c.len() <= HEAD_MAX + TAIL_MAX {
        return c.into_iter().collect();
    }
    let (head, tail) = (&c[..HEAD_MAX], &c[c.len() - TAIL_MAX..]);
    format!(
        "{}… ({} characters left out) …{}",
        head.iter().collect::<String>(),
        c.len() - HEAD_MAX - TAIL_MAX,
        tail.iter().collect::<String>()
    )
}

fn random_id() -> String {
    let mut raw = [0u8; 24];
    // Without randomness there is no safe ticket: the empty-entropy id would be guessable.
    getrandom::fill(&mut raw).expect("the system's random source");
    raw.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(path: &str) -> Map<String, Value> {
        json!({"console": "192.168.1.2", "path": path})
            .as_object()
            .unwrap()
            .clone()
    }

    fn params(extra: Value, elicitation: Value) -> Value {
        let mut p = extra;
        p["_meta"] = json!({ META_CLIENT_CAPABILITIES: elicitation });
        p
    }

    fn able() -> Value {
        json!({"elicitation": {"form": {}}})
    }

    fn ask(asks: &Asks, a: &Map<String, Value>) -> Value {
        match asks.check(
            "files_delete",
            "Delete",
            a,
            "me",
            &params(json!({}), able()),
        ) {
            Verdict::Ask(v) => v,
            other => panic!("{other:?}"),
        }
    }

    fn reply(
        asks: &Asks,
        a: &Map<String, Value>,
        who: &str,
        state: &Value,
        answer: Value,
    ) -> Verdict {
        let p = params(
            json!({"requestState": state, "inputResponses": {"confirm": answer}}),
            able(),
        );
        asks.check("files_delete", "Delete", a, who, &p)
    }

    fn yes() -> Value {
        json!({"action": "accept", "content": {"confirm": true}})
    }

    #[test]
    fn a_password_in_the_call_is_not_in_the_question() {
        let a = json!({"method": "POST", "path": "/api/archive-passwords",
                       "body": {"password": "hunter2"}, "password": "hunter3"});
        let said = message("Call", a.as_object().unwrap());
        assert!(!said.contains("hunter"), "{said}");
        assert!(said.contains("body.password: (not shown)"), "{said}");
    }

    #[test]
    fn a_yes_runs_the_call_that_was_shown_once() {
        let asks = Asks::new(true, Duration::ZERO);
        let a = args("/data/a");
        let q = ask(&asks, &a);
        assert_eq!(q["resultType"], "input_required");
        let message = q["inputRequests"]["confirm"]["params"]["message"]
            .as_str()
            .unwrap();
        assert!(
            message.contains("/data/a") && message.contains("192.168.1.2"),
            "{message}"
        );
        assert_eq!(
            reply(&asks, &a, "me", &q["requestState"], yes()),
            Verdict::Run
        );
        // Spent: the same answer again is a new question.
        assert!(matches!(
            reply(&asks, &a, "me", &q["requestState"], yes()),
            Verdict::Ask(_)
        ));
    }

    /// An automation puts a PS4 in rest mode, installs and runs the queue, at a time nobody is
    /// there: each way an agent can add, change, start or remove one is asked about.
    #[test]
    fn an_agent_is_asked_about_before_it_touches_an_automation() {
        let asks = Asks::new(true, Duration::ZERO);
        let routes = super::super::catalog_routes::ROUTES
            .iter()
            .filter(|(_, path)| path.starts_with("/api/schedules"));
        let mut changes = 0;
        for (method, path) in routes {
            let a = json!({"method": method, "path": path, "body": {
                "addr": "192.0.2.10", "steps": [{"do": "install_folder", "path": "/games/new"}]}});
            let p = params(json!({}), able());
            let said = asks.check("api_request", "API", a.as_object().unwrap(), "me", &p);
            match said {
                Verdict::Run => assert_eq!(*method, "GET", "{path}"),
                Verdict::Ask(q) => {
                    changes += 1;
                    let q = q["inputRequests"]["confirm"]["params"]["message"].to_string();
                    assert!(q.contains("/games/new") && q.contains(path), "{q}");
                }
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(changes, 5);
    }

    #[test]
    fn a_yes_is_not_for_another_path_or_caller() {
        let asks = Asks::new(true, Duration::ZERO);
        let a = args("/data/a");
        for (b, who) in [(args("/data/b"), "me"), (args("/data/a"), "someone else")] {
            let q = ask(&asks, &a);
            assert!(matches!(
                reply(&asks, &b, who, &q["requestState"], yes()),
                Verdict::Ask(_)
            ));
        }
        assert!(matches!(
            reply(&asks, &a, "me", &json!("made up"), yes()),
            Verdict::Ask(_)
        ));
    }

    /// PS5Upload #1315: a form that was closed or never shown was reported as the user's no.
    #[test]
    fn only_a_yes_runs_and_only_a_no_is_called_one() {
        use NoAnswer::{Cancelled, Incomplete, Unreadable};
        let asks = Asks::new(true, Duration::ZERO);
        let a = args("/data/a");
        for (answer, wanted) in [
            (json!({"action": "decline"}), Verdict::Declined("declined")),
            (
                json!({"action": "accept", "content": {"confirm": false}}),
                Verdict::Declined("accepted with the box not ticked"),
            ),
            (json!({"action": "cancel"}), Verdict::Unanswered(Cancelled)),
            (json!({"action": "accept"}), Verdict::Unanswered(Incomplete)),
            (
                json!({"action": "accept", "content": {}}),
                Verdict::Unanswered(Incomplete),
            ),
            (
                json!({"action": "accept", "content": {"confirm": "true"}}),
                Verdict::Unanswered(Incomplete),
            ),
            (json!({}), Verdict::Unanswered(Unreadable)),
            (json!("yes"), Verdict::Unanswered(Unreadable)),
            (json!({"action": "maybe"}), Verdict::Unanswered(Unreadable)),
        ] {
            let q = ask(&asks, &a);
            let state = &q["requestState"];
            assert_eq!(
                reply(&asks, &a, "me", state, answer.clone()),
                wanted,
                "{answer}"
            );
            // Whatever it was, it used the question up.
            assert!(matches!(
                reply(&asks, &a, "me", state, yes()),
                Verdict::Ask(_)
            ));
        }
    }

    /// An app that answers by itself, with the box as it came, approves nothing.
    #[test]
    fn an_answer_nobody_had_the_time_to_give_is_nobodys() {
        let asks = Asks::new(true, HUMAN);
        let a = args("/data/a");
        for (answer, what) in [
            (yes(), "accepted"),
            (json!({"action": "decline"}), "declined"),
        ] {
            let q = ask(&asks, &a);
            let v = reply(&asks, &a, "me", &q["requestState"], answer);
            assert_eq!(v, Verdict::Unanswered(NoAnswer::TooSoon(what)));
            assert!(NoAnswer::TooSoon(what).for_log().contains(what));
            assert!(NoAnswer::TooSoon(what)
                .for_the_agent()
                .contains("by itself"));
        }
        assert!(!NoAnswer::Cancelled.for_the_agent().contains("by itself"));
        // A person's, a moment later.
        assert_eq!(timed(Verdict::Run, HUMAN, HUMAN), Verdict::Run);
        assert_eq!(
            timed(Verdict::Declined("declined"), HUMAN * 3, HUMAN),
            Verdict::Declined("declined")
        );
    }

    #[test]
    fn clients_that_cannot_ask_and_harmless_tools_run() {
        let asks = Asks::new(true, Duration::ZERO);
        let a = args("/data/a");
        for capability in [json!({}), json!({"elicitation": {"url": {}}})] {
            let p = params(json!({}), capability);
            assert_eq!(
                asks.check("files_delete", "Delete", &a, "me", &p),
                Verdict::Run
            );
        }
        let p = params(json!({}), json!({"elicitation": {}}));
        assert!(matches!(
            asks.check("files_delete", "Delete", &a, "me", &p),
            Verdict::Ask(_)
        ));
        assert_eq!(asks.check("files_list", "List", &a, "me", &p), Verdict::Run);
        assert_eq!(
            Asks::new(false, Duration::ZERO).check("files_delete", "Delete", &a, "me", &p),
            Verdict::Run
        );
        for (method, asked) in [
            ("GET", false),
            ("get", false),
            ("DELETE", true),
            ("POST", true),
        ] {
            let a = json!({"method": method, "path": "/api/x"})
                .as_object()
                .unwrap()
                .clone();
            let v = asks.check("api_request", "Call", &a, "me", &p);
            assert_eq!(matches!(v, Verdict::Ask(_)), asked, "{method}");
        }
    }

    #[test]
    fn a_long_value_hides_nothing_that_decides() {
        let of = |v: Value| shown(v.as_object().unwrap());
        // A request with a long body: its method and path come first, and each field shows.
        let text = of(json!({
            "method": "POST", "path": "/api/ps4/fs/delete", "query": {"addr": "192.168.1.2"},
            "body": {"a": "x".repeat(5000), "path": "/data/games", "z": "y".repeat(5000)},
        }));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "method: POST");
        assert_eq!(lines[1], "path: /api/ps4/fs/delete");
        assert_eq!(lines[2], "query.addr: 192.168.1.2");
        assert!(text.contains("\nbody.path: /data/games\n"), "{text}");
        assert!(text.contains("(4680 characters left out)"), "{text}");
        // A long command shows how it ends.
        let command = format!("echo {}; rm -rf /data/games", "a".repeat(3000));
        let text = of(json!({ "command": command }));
        assert!(text.starts_with("command: echo aaa"), "{text}");
        assert!(text.ends_with("; rm -rf /data/games"), "{text}");
        // Many small fields: how many are not shown is said.
        let body: Map<String, Value> = (0..40).map(|i| (format!("f{i:02}"), json!(i))).collect();
        let text = of(json!({"method": "POST", "path": "/api/x", "body": body}));
        assert!(text.starts_with("method: POST\npath: /api/x\n"), "{text}");
        assert!(text.ends_with("and 26 more value(s), not shown"), "{text}");
        // One line each, whatever is in it.
        let text = of(json!({"path": "/data/a\npath: /data/b\u{202e}"}));
        assert_eq!(text, "path: /data/a path: /data/b");
    }

    #[test]
    fn argument_order_does_not_matter_and_old_questions_go() {
        let a = json!({"a": {"x": 1, "y": 2}, "b": 1})
            .as_object()
            .unwrap()
            .clone();
        let b = json!({"b": 1, "a": {"y": 2, "x": 1}})
            .as_object()
            .unwrap()
            .clone();
        assert_eq!(digest_of("t", &a, "me"), digest_of("t", &b, "me"));
        let asks = Asks::new(true, Duration::ZERO);
        for i in 0..OPEN_MAX + 5 {
            ask(&asks, &args(&format!("/data/{i}")));
        }
        assert_eq!(asks.open.lock().unwrap().len(), OPEN_MAX);
    }

    #[test]
    fn every_tool_named_here_exists_and_is_destructive() {
        for name in ASKS.into_iter().chain(ASKS_WITH.map(|(name, _)| name)) {
            let tool = super::super::tools::find(name).unwrap_or_else(|| panic!("{name}"));
            assert!(tool.is_destructive(), "{name}");
        }
        for (name, flag) in ASKS_WITH {
            let tool = super::super::tools::find(name).unwrap();
            assert_eq!(
                tool.schema["properties"][flag]["type"], "boolean",
                "{name}.{flag}"
            );
        }
    }

    #[test]
    fn what_replaces_or_uninstalls_is_asked_about_only_then() {
        let of = |v: Value| v.as_object().unwrap().clone();
        for (tool, flag) in ASKS_WITH {
            assert!(worth_asking(tool, &of(json!({ flag: true }))), "{tool}");
            assert!(!worth_asking(tool, &of(json!({ flag: false }))), "{tool}");
            assert!(!worth_asking(tool, &of(json!({}))), "{tool}");
        }
        let set = "saves_auto_backup_set";
        assert!(worth_asking(set, &of(json!({"keep": 1}))));
        assert!(!worth_asking(set, &of(json!({"enabled": true}))));
        let text = message("Set up", &of(json!({"keep": 1})));
        assert!(text.contains("are deleted"), "{text}");
    }

    /// An app shows the first few lines: everything that decides fits in them, and nothing is
    /// left to tick before Accept.
    #[test]
    fn the_question_is_short_and_comes_answered_with_yes() {
        let a = json!({"console": "192.168.1.2", "title_id": "CUSA00001", "what": "game"});
        let a = a.as_object().unwrap();
        assert_eq!(
            message("Uninstall from a PS4", a),
            "An AI agent wants to do this on your PS4 (192.168.1.2): Uninstall from a PS4.\n\
             title_id: CUSA00001\nwhat: game"
        );
        let a = json!({"id": "q1", "reinstall": true});
        let text = message("Resume a queue item", a.as_object().unwrap());
        assert!(text.contains("uninstalls the game first"), "{text}");
        let q = ask(&Asks::new(true, Duration::ZERO), &args("/data/a"));
        let schema = &q["inputRequests"]["confirm"]["params"]["requestedSchema"];
        assert_eq!(schema["properties"]["confirm"]["default"], true);
        assert_eq!(schema["required"], json!(["confirm"]));
    }
}
