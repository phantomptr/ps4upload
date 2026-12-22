//! Ready-made starting points a client can offer its user. Each names the tools to use, in the
//! order that works, and what must not be done without asking.

use serde_json::{json, Value};

use super::jsonrpc::RpcError;

const CONSOLE_ARGUMENT: &str = "The PS4's address, like 192.168.1.50. Left out, consoles_list \
                                helps to find it.";

/// The answer to `prompts/list`.
pub(crate) fn list() -> Value {
    json!({
        "prompts": [
            {
                "name": "install_game",
                "title": "Install a game",
                "description": "Install a .pkg on a PS4 and follow it to the end.",
                "arguments": [
                    {
                        "name": "source",
                        "description": "The .pkg: a full path on the engine's computer, or a path \
                                        on the PS4.",
                        "required": true,
                    },
                    { "name": "console", "description": CONSOLE_ARGUMENT, "required": false },
                ],
            },
            {
                "name": "play_session",
                "title": "Play through Remote Play",
                "description": "Watch a Remote Play session and press buttons, one look at a \
                                time, toward a goal.",
                "arguments": [
                    {
                        "name": "goal",
                        "description": "What to do in the game, in the user's words.",
                        "required": true,
                    },
                    { "name": "console", "description": CONSOLE_ARGUMENT, "required": false },
                ],
            },
            {
                "name": "free_up_space",
                "title": "Free up space on a PS4",
                "description": "See what takes the space on a PS4 and suggest what could go. \
                                Deletes only what the user confirms, one thing at a time.",
                "arguments": [
                    { "name": "console", "description": CONSOLE_ARGUMENT, "required": false },
                    {
                        "name": "target_gb",
                        "description": "How many GB the user wants free.",
                        "required": false,
                    },
                ],
            },
            {
                "name": "diagnose_connection",
                "title": "Diagnose a PS4 connection",
                "description": "Find out why a PS4 does not answer, without changing anything.",
                "arguments": [
                    { "name": "console", "description": CONSOLE_ARGUMENT, "required": false },
                ],
            },
            {
                "name": "back_up_saves",
                "title": "Back up save data",
                "description": "Back up the saves of one game, or of every game, from a PS4 to \
                                the engine's computer.",
                "arguments": [
                    {
                        "name": "title",
                        "description": "The game, by name or title id. Left out, every game with \
                                        saves.",
                        "required": false,
                    },
                    { "name": "console", "description": CONSOLE_ARGUMENT, "required": false },
                ],
            },
            {
                "name": "explain_failed_install",
                "title": "Why did my install fail?",
                "description": "Find out why the last install on a PS4 failed and say what would \
                                fix it. Changes nothing.",
                "arguments": [
                    {
                        "name": "game",
                        "description": "The game or package, if not the last one.",
                        "required": false,
                    },
                    { "name": "console", "description": CONSOLE_ARGUMENT, "required": false },
                ],
            },
            {
                "name": "tidy_library",
                "title": "Tidy my library",
                "description": "Look for broken games and for leftovers, and suggest \
                                what to do. Changes only what the user confirms.",
                "arguments": [
                    { "name": "console", "description": CONSOLE_ARGUMENT, "required": false },
                ],
            },
        ],
    })
}

/// The answer to `prompts/get`.
pub(crate) fn get(params: &Value) -> Result<Value, RpcError> {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return Err(RpcError::invalid_params("prompts/get needs a \"name\"."));
    };
    let argument = |key: &str| {
        params
            .get("arguments")
            .and_then(|arguments| arguments.get(key))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
    };
    let console = match argument("console") {
        Some(console) => format!("the PS4 at {console}"),
        None => "the PS4 the user means (consoles_list shows the saved ones; if it is not \
                 clear which, ask)"
            .to_string(),
    };
    let (description, text) = match name {
        "install_game" => {
            let Some(source) = argument("source") else {
                return Err(RpcError::invalid_params(
                    "The install_game prompt needs a \"source\".",
                ));
            };
            ("Install a game", install_game(&console, source))
        }
        "play_session" => {
            let Some(goal) = argument("goal") else {
                return Err(RpcError::invalid_params(
                    "The play_session prompt needs a \"goal\".",
                ));
            };
            ("Play through Remote Play", play_session(&console, goal))
        }
        "free_up_space" => (
            "Free up space on a PS4",
            free_up_space(&console, argument("target_gb")),
        ),
        "diagnose_connection" => ("Diagnose a PS4 connection", diagnose_connection(&console)),
        "back_up_saves" => (
            "Back up save data",
            back_up_saves(&console, argument("title")),
        ),
        "explain_failed_install" => (
            "Why did my install fail?",
            explain_failed_install(&console, argument("game")),
        ),
        "tidy_library" => ("Tidy my library", tidy_library(&console)),
        other => {
            return Err(RpcError::invalid_params(format!("Unknown prompt: {other}")));
        }
    };
    Ok(json!({
        "description": description,
        "messages": [{ "role": "user", "content": { "type": "text", "text": text } }],
    }))
}

fn play_session(console: &str, goal: &str) -> String {
    format!(
        "Play through Remote Play on {console}. The goal: {goal}\n\n\
         1. Call rp_session. If nothing streams, call rp_start for that PS4: asking you to play \
         is asking for a stream. If it says the PS4 is not registered, ask me to pair it under \
         Play in the PS4Upload app. If it wants a passcode, ask me for it and send it with \
         rp_passcode.\n\
         2. Call rp_frame to see the screen. If `frame_age_ms` is large, the stream stalled or \
         the app window is hidden: say so.\n\
         3. Decide one small step toward the goal and send it with rp_input, naming the \
         `session` from step 1: short holds, 100 to 200 ms for a menu.\n\
         4. Call rp_frame with `after` set to the last `frame_id` to see what happened. Only \
         then decide the next step: a sent input does not mean the game reacted.\n\
         5. If a call fails, look at a new frame before you send anything again. If the session \
         changes (`stale_session`), go back to step 1.\n\
         6. When the goal is reached or you are stuck, call rp_input_release and tell me where \
         things stand. If you started the stream, ask me before you stop it.\n\n\
         Do not buy anything, delete saves, or change system settings on screen unless I say so."
    )
}

fn free_up_space(console: &str, target_gb: Option<&str>) -> String {
    let target = match target_gb {
        Some(target) => format!("I want {target} GB free."),
        None => "Tell me how much could be freed.".to_string(),
    };
    format!(
        "Help me free up space on {console}. {target}\n\n\
         1. Call files_volumes for every drive and its free space.\n\
         2. Call games_list, then find what takes the space: disk_usage_start walks a folder, \
         like /data; disk_usage_status follows it until it ends. cleanup_scan finds leftovers \
         the PS4 no longer needs (cleanup_scan_status follows it).\n\
         3. Show me a short list, largest first: what it is, how big, and what is lost if it \
         goes. Leave out anything you cannot explain. Never suggest system folders.\n\
         4. Delete only what I confirm by name, one thing at a time, with files_delete or \
         cleanup_apply: it cannot be undone. If it answers with a job, follow it with \
         jobs_wait.\n\
         5. Call files_volumes again and tell me what was gained."
    )
}

fn install_game(console: &str, source: &str) -> String {
    format!(
        "Install this package on {console}: {source}\n\n\
         1. Call consoles_status. If the helper does not answer, say why and stop: do not send \
         anything to the PS4 unless I say so.\n\
         2. When the package is on the computer the engine runs on, call install_preflight with \
         it. If a check is not ok, tell me what it says and wait for my answer.\n\
         3. Call install_pkg: with `src` when the package is on the computer the engine runs on, \
         with `path` when it is already on the PS4.\n\
         4. Follow it with install_wait, calling it again while `finished` is false.\n\
         5. Say how it ended, in plain words. If the PS4 refused it (0x80990088 means it is \
         already installed), do not retry on your own: say what you would change, and ask.\n\n\
         Do not uninstall anything to make room, and do not launch the game afterwards."
    )
}

fn diagnose_connection(console: &str) -> String {
    format!(
        "Find out why {console} does not answer as it should, and tell me what to do about it. \
         Only look: change nothing.\n\n\
         1. Call consoles_discover. If the PS4 is not there, it is off, on another network, or \
         its discovery is blocked.\n\
         2. Call consoles_status and read `reason`. helper_not_running: the PS4Upload helper is \
         not running (GoldHEN's ELF loader must be on to send it). not_paired: pair it in the app. \
         unreachable: the address or the network is wrong.\n\
         3. Call logs_recent for what the engine saw, and logs_helper if the helper answers.\n\
         4. Say in plain words what you found and the one next step that would help most. Send \
         the helper, or rest or reboot the PS4, only if I ask."
    )
}

fn back_up_saves(console: &str, title: Option<&str>) -> String {
    let which = match title {
        Some(title) => format!("the saves of {title}"),
        None => "the saves of every game that has some".to_string(),
    };
    format!(
        "Back up {which} from {console} to the computer the engine runs on.\n\n\
         1. Call saves_list, and games_list to match names to title ids.\n\
         2. Call saves_backup once per title. Each makes a new dated folder; nothing is \
         replaced, and the PS4 is only read.\n\
         3. Say what was backed up, with each backup's `folder`.\n\n\
         Never call saves_restore unless I ask for a restore."
    )
}

fn explain_failed_install(console: &str, game: Option<&str>) -> String {
    let which = game.map_or("the last install that failed".to_string(), |g| {
        format!("the install of {g}")
    });
    format!(
        "Find out why {which} on {console} did not work, and tell me what to do about it. Only \
         look: change nothing.\n\n\
         1. Call install_history for the console and find it: read its `verdict`, `hint` and \
         error.\n\
         2. Call install_status. If an install is still running, it has not failed: say how far it \
         is and stop.\n\
         3. Check what usually stops one: consoles_status (does the helper answer), \
         files_volumes (is there room on the drive it went to), and logs_recent for what was \
         logged around that time.\n\
         4. Say in plain words what went wrong, how sure you are, and the one next step that \
         would help most. If you cannot tell, say so: I can make a Bug Report in the app.\n\n\
         Do not install it again unless I ask."
    )
}

fn tidy_library(console: &str) -> String {
    format!(
        "Help me tidy the games on {console}.\n\n\
         1. Call games_list for the list, games_missing for game folders the home \
         screen does not show, and health_scan for broken or damaged games.\n\
         2. Call health_junk and cleanup_scan for leftovers that belong to no game.\n\
         3. Show me one short list: what it is, what is wrong or left over, how big it is, and \
         what you suggest. Leave out anything you cannot explain.\n\
         4. Do only what I confirm by name, one thing at a time. Say first what is lost if it \
         goes: a deleted game or save does not come back.\n\
         5. Tell me at the end what changed."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(answer: &Value) -> &str {
        answer["messages"][0]["content"]["text"].as_str().unwrap()
    }

    #[test]
    fn each_listed_prompt_answers() {
        let prompts = list();
        for prompt in prompts["prompts"].as_array().unwrap() {
            let name = prompt["name"].as_str().unwrap();
            let answer = get(&json!({
                "name": name,
                "arguments": {"goal": "open the menu", "source": "/data/a.pkg"},
            }))
            .unwrap();
            assert_eq!(answer["messages"][0]["role"], "user", "{name}");
            assert!(text_of(&answer).len() > 100, "{name}");
        }
    }

    #[test]
    fn arguments_reach_the_text() {
        let answer = get(&json!({
            "name": "install_game",
            "arguments": {"source": "/x/game.pkg", "console": "1.2.3.4"},
        }))
        .unwrap();
        let text = text_of(&answer);
        assert!(
            text.contains("/x/game.pkg") && text.contains("1.2.3.4"),
            "{text}"
        );
        let answer =
            get(&json!({"name": "back_up_saves", "arguments": {"title": "CUSA07211"}})).unwrap();
        let text = text_of(&answer);
        assert!(
            text.contains("CUSA07211") && text.contains("consoles_list"),
            "{text}"
        );
    }

    #[test]
    fn a_missing_required_argument_or_unknown_prompt_is_invalid_params() {
        let no_source = get(&json!({"name": "install_game"})).unwrap_err();
        assert_eq!(no_source.code, crate::mcp::jsonrpc::INVALID_PARAMS);
        let unknown = get(&json!({"name": "nope"})).unwrap_err();
        assert_eq!(unknown.code, crate::mcp::jsonrpc::INVALID_PARAMS);
        assert!(unknown.message.contains("nope"));
        assert!(get(&json!({})).is_err());
    }

    #[test]
    fn every_tool_a_prompt_names_exists() {
        for text in [
            install_game("c", "s"),
            diagnose_connection("c"),
            back_up_saves("c", None),
            free_up_space("c", None),
            play_session("c", "g"),
            explain_failed_install("c", None),
            tidy_library("c"),
        ] {
            for word in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
                let looks_like_a_tool = word.contains('_')
                    && word.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                    && [
                        "consoles_",
                        "install_",
                        "saves_",
                        "games_",
                        "logs_",
                        "files_",
                        "api_",
                        "health_",
                        "cleanup_",
                    ]
                    .iter()
                    .any(|family| word.starts_with(family));
                if looks_like_a_tool {
                    assert!(
                        crate::mcp::tools::find(word).is_some(),
                        "a prompt names {word}, which is no tool"
                    );
                }
            }
        }
    }
}
