//! Ready-made starting points a client can offer its user. Each names the tools to use, in the
//! order that works, and what must not be done without asking.

use serde_json::{json, Value};

use super::jsonrpc::RpcError;

const CONSOLE_ARGUMENT: &str = "The PS4's address, like 192.168.1.50. Left out, consoles_discover \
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
        None => "the PS4 the user means (consoles_discover finds the PS4s on the network; if it \
                 is not clear which, ask)"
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
        "diagnose_connection" => ("Diagnose a PS4 connection", diagnose_connection(&console)),
        "back_up_saves" => (
            "Back up save data",
            back_up_saves(&console, argument("title")),
        ),
        other => {
            return Err(RpcError::invalid_params(format!("Unknown prompt: {other}")));
        }
    };
    Ok(json!({
        "description": description,
        "messages": [{ "role": "user", "content": { "type": "text", "text": text } }],
    }))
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
                "arguments": {"source": "/data/a.pkg"},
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
            text.contains("CUSA07211") && text.contains("consoles_discover"),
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
