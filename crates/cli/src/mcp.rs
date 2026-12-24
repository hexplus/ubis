//! `ubis mcp`: the questions that Ubis answers, as tools for agents, by the
//! Model Context Protocol on standard input and output.
//!
//! Each tool runs this program again with the same arguments that a person
//! would give, so the answers are those of the command line. No tool writes.

use crate::Result;
use serde_json::{Map, Value, json};
use std::io::{BufRead, Read, Write, stdin, stdout};
use std::path::{Component, Path};
use std::process::{Command, Stdio};

/// The newest first.
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// Longer questions are not read.
const MAX_LINE: u64 = 1 << 20;
/// Longer answers are cut, in bytes.
const MAX_ANSWER: usize = 60_000;

const INSTRUCTIONS: &str = "Ubis reads the CSS and markup of the project in the current directory. \
     It writes nothing; to change files, edit them, or run `ubis fix` and `ubis rename`. Before you \
     change a class, custom property or rule, ask `impact`. After a change that should keep the \
     looks, ask `verify` with since=HEAD, and `check` with since=HEAD for new mistakes. `(possible)` \
     and `not proven` mean that something could not be decided, not that it is wrong.";

/// What kind of value an argument is, and how it is passed on.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// `--name=value`
    Text,
    /// The same, and inside of the project.
    File,
    /// `--name`
    Flag,
    /// `--name=value` for each of a list.
    Texts,
    Files,
    /// Without a name.
    Given,
    /// Several of these.
    Paths,
}

struct Tool {
    name: &'static str,
    /// What is run.
    command: &'static [&'static str],
    about: &'static str,
    arguments: &'static [(&'static str, Kind, &'static str)],
    required: &'static [&'static str],
}

const PATHS: (&str, Kind, &str) = (
    "paths",
    Kind::Paths,
    "Files or directories; the whole project if left out",
);
const SINCE: &str = "A branch, tag or commit, as in HEAD or main";

const TOOLS: [Tool; 7] = [
    Tool {
        name: "check",
        command: &["check"],
        about: "Find mistakes in the CSS and markup of a project: names and values that browsers \
                discard, rules that repeat or never match, classes without effect",
        arguments: &[
            PATHS,
            (
                "since",
                Kind::Text,
                "Only what is new since this branch, tag or commit",
            ),
            ("notes", Kind::Flag, "Also what is only worth knowing"),
        ],
        required: &[],
    },
    Tool {
        name: "explain",
        command: &["explain"],
        about: "Say which declaration wins for a property of an element, and why. Name the \
                element by `html` and `select`, or by `css` and `class`",
        arguments: &[
            ("property", Kind::Text, "As in color or --gap"),
            (
                "html",
                Kind::File,
                "An HTML file that has the element; its own stylesheets count",
            ),
            (
                "select",
                Kind::Text,
                "Which element of the HTML file, as a selector",
            ),
            (
                "css",
                Kind::Files,
                "Stylesheets, in the order in which the page loads them",
            ),
            ("tag", Kind::Text, "The type of the element, without `html`"),
            ("class", Kind::Texts, "Its classes, without `html`"),
            ("state", Kind::Texts, "States that it is in, as in hover"),
            ("media", Kind::Texts, "The window, as in `width: 800px`"),
        ],
        required: &["property"],
    },
    Tool {
        name: "impact",
        command: &["impact"],
        about: "List the rules and the places in markup that depend on a class, ID, custom \
                property, animation, rule or file, or on what was changed",
        arguments: &[
            (
                "what",
                Kind::Given,
                "`.class`, `#id`, `--property`, `@animation`, a file, or `file:line`. Leave it \
                 out with `since`",
            ),
            PATHS,
            ("since", Kind::Text, SINCE),
            (
                "of",
                Kind::File,
                "The CSS Module or component that the name is of",
            ),
        ],
        required: &[],
    },
    Tool {
        name: "verify",
        command: &["verify"],
        about: "Prove that changed stylesheets still give every element the same styles, or list \
                what may differ. Compare two files, or everything since a commit",
        arguments: &[
            (
                "paths",
                Kind::Paths,
                "The old and the new stylesheet; with `since`, files or directories to look at",
            ),
            ("since", Kind::Text, SINCE),
        ],
        required: &[],
    },
    Tool {
        name: "preview_fix",
        command: &["fix", "--dry-run"],
        about: "Show, as a diff, the corrections that are proven to change nothing in browsers. \
                Nothing is written",
        arguments: &[
            PATHS,
            (
                "suggested",
                Kind::Flag,
                "Also guesses, such as misspelled names, which change what browsers show",
            ),
        ],
        required: &[],
    },
    Tool {
        name: "preview_rename",
        command: &["rename", "--dry-run"],
        about: "Show, as a diff, what gives a class, ID, custom property or animation another name \
                in styles, markup and scripts, and the places that a person has to look at. \
                Nothing is written",
        arguments: &[
            (
                "old",
                Kind::Given,
                "`.class`, `#id`, `--property` or `@animation`",
            ),
            ("new", Kind::Given, "The new name, written in the same way"),
            PATHS,
            (
                "of",
                Kind::File,
                "The CSS Module or component that the name is of",
            ),
        ],
        required: &["old", "new"],
    },
    Tool {
        name: "doctor",
        command: &["doctor"],
        about: "Say which files of the project are read, which are not, and what would help",
        arguments: &[],
        required: &[],
    },
];

pub fn run() -> Result<bool> {
    let mut input = stdin().lock();
    loop {
        let mut line = Vec::new();
        let read = input.by_ref().take(MAX_LINE).read_until(b'\n', &mut line);
        match read {
            Err(e) => return Err(format!("standard input: {e}")),
            Ok(0) => return Ok(true),
            Ok(_) => {}
        }
        if line.len() as u64 == MAX_LINE && !line.ends_with(b"\n") {
            return Err("a message is too long".into());
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        let answer = match serde_json::from_slice::<Value>(&line) {
            Ok(message) => respond(&message),
            Err(e) => Some(failed(&Value::Null, -32700, &e.to_string())),
        };
        if let Some(a) = answer {
            let mut out = stdout().lock();
            let sent = writeln!(out, "{a}").and_then(|()| out.flush());
            // Whoever asked is gone.
            if sent.is_err() {
                return Ok(true);
            }
        }
    }
}

fn failed(id: &Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn respond(message: &Value) -> Option<Value> {
    let Some(method) = message["method"].as_str() else {
        // An answer to something that was never asked, or no message at all.
        let answer = message.get("result").is_some() || message.get("error").is_some();
        return (!answer).then(|| failed(&Value::Null, -32600, "not a request"));
    };
    // Without an ID, nobody waits.
    let id = message.get("id")?;
    let given = &message["params"];
    let result = match method {
        "initialize" => {
            let asked = given["protocolVersion"].as_str();
            let known = VERSIONS.iter().find(|v| Some(**v) == asked);
            json!({
                "protocolVersion": known.unwrap_or(&VERSIONS[0]),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "ubis", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS,
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": TOOLS.iter().map(described).collect::<Vec<_>>() }),
        "tools/call" => {
            let name = given["name"].as_str().unwrap_or("");
            let Some(tool) = TOOLS.iter().find(|t| t.name == name) else {
                return Some(failed(id, -32602, &format!("there is no tool `{name}`")));
            };
            let none = Map::new();
            let arguments = given["arguments"].as_object().unwrap_or(&none);
            let (text, bad) = match call(tool, arguments) {
                Ok(text) => (text, false),
                Err(text) => (text, true),
            };
            json!({ "content": [{ "type": "text", "text": text }], "isError": bad })
        }
        _ => return Some(failed(id, -32601, &format!("`{method}` is not known"))),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn described(t: &Tool) -> Value {
    let mut properties = Map::new();
    for (name, kind, about) in t.arguments {
        let kind = match kind {
            Kind::Text | Kind::File | Kind::Given => json!({ "type": "string" }),
            Kind::Flag => json!({ "type": "boolean" }),
            Kind::Texts | Kind::Files | Kind::Paths => {
                json!({ "type": "array", "items": { "type": "string" } })
            }
        };
        let mut schema = kind;
        schema["description"] = json!(about);
        properties.insert((*name).into(), schema);
    }
    json!({
        "name": t.name,
        "description": t.about,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": t.required,
            "additionalProperties": false,
        },
        "annotations": { "readOnlyHint": true, "openWorldHint": false },
    })
}

/// The arguments for the command line. The error says what is wrong with them.
fn arguments(t: &Tool, given: &Map<String, Value>) -> Result<Vec<String>> {
    for name in given.keys() {
        if t.arguments.iter().all(|a| a.0 != name) {
            return Err(format!("`{}` has no argument `{name}`", t.name));
        }
    }
    let mut out: Vec<String> = t.command.iter().map(|c| (*c).to_string()).collect();
    // After `--` nothing is an option, whatever it looks like.
    let mut rest = vec!["--".to_string()];
    for (name, kind, _) in t.arguments {
        let value = match given.get(*name) {
            Some(v) if !v.is_null() => v,
            _ if t.required.contains(name) => return Err(format!("`{name}` is missing")),
            _ => continue,
        };
        let wrong = || format!("`{name}` has the wrong type");
        if *kind == Kind::Flag {
            if value.as_bool().ok_or_else(wrong)? {
                out.push(format!("--{name}"));
            }
            continue;
        }
        let list: Vec<&str> = match kind {
            Kind::Texts | Kind::Files | Kind::Paths => {
                let list = value.as_array().ok_or_else(wrong)?;
                let list: Option<_> = list.iter().map(Value::as_str).collect();
                list.ok_or_else(wrong)?
            }
            _ => vec![value.as_str().ok_or_else(wrong)?],
        };
        for v in list {
            if !matches!(kind, Kind::Text | Kind::Texts) && !inside(v) {
                return Err(format!("`{v}` is not in the project"));
            }
            match kind {
                Kind::Given | Kind::Paths => rest.push(v.into()),
                _ => out.push(format!("--{name}={v}")),
            }
        }
    }
    if rest.len() > 1 {
        out.extend(rest);
    }
    Ok(out)
}

/// Only what is below the current directory.
fn inside(path: &str) -> bool {
    let fine = |c| matches!(c, Component::Normal(_) | Component::CurDir);
    Path::new(path).components().all(fine)
}

fn call(t: &Tool, given: &Map<String, Value>) -> Result<String> {
    let arguments = arguments(t, given)?;
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let o = Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    let text = |b: Vec<u8>| String::from_utf8_lossy(&b).trim().to_string();
    let (out, errors) = (text(o.stdout), text(o.stderr));
    // 1 says that something was found.
    if !matches!(o.status.code(), Some(0 | 1)) {
        return Err(if errors.is_empty() { out } else { errors });
    }
    let mut all = match (out.is_empty(), errors.is_empty()) {
        (_, true) => out,
        (true, false) => errors,
        (false, false) => format!("{out}\n{errors}"),
    };
    if all.len() > MAX_ANSWER {
        let mut end = MAX_ANSWER;
        while !all.is_char_boundary(end) {
            end -= 1;
        }
        let end = all[..end].rfind('\n').unwrap_or(end);
        all.truncate(end);
        all += "\n… the rest is cut off; name fewer paths";
    }
    Ok(all)
}
