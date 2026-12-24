//! Talks to `ubis lsp` the way an editor does.

use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

struct Editor {
    dir: PathBuf,
    child: Child,
    input: ChildStdin,
    messages: Receiver<Value>,
    /// The latest findings for each file.
    found: HashMap<String, Vec<Value>>,
    id: u64,
}

const STYLES: &str = "@tokens { --gap: 4px; }\n@recipe btn {\n  @axis tone(plain, danger) default(plain);\n  gap: var(--gap);\n  @variant tone(danger) { color: red }\n}\n";

impl Editor {
    fn new(name: &str, files: &[(&str, &str)]) -> Editor {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("lsp {name}"));
        let _ = fs::remove_dir_all(&dir);
        for (path, text) in files {
            let p = dir.join(path);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }
        let mut child = Command::new(env!("CARGO_BIN_EXE_ubis"))
            .arg("lsp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let (send, messages) = channel();
        std::thread::spawn(move || {
            loop {
                let mut line = String::new();
                if out.read_line(&mut line).unwrap_or(0) == 0 {
                    return;
                }
                let n = line.trim().strip_prefix("Content-Length: ").unwrap();
                let mut body = vec![0; n.parse().unwrap()];
                out.read_line(&mut line).unwrap();
                out.read_exact(&mut body).unwrap();
                if send.send(serde_json::from_slice(&body).unwrap()).is_err() {
                    return;
                }
            }
        });
        let input = child.stdin.take().unwrap();
        let mut e = Editor {
            dir,
            child,
            input,
            messages,
            found: HashMap::new(),
            id: 0,
        };
        let root = e.uri("");
        let r = e.ask(
            "initialize",
            json!({ "workspaceFolders": [{ "uri": root.trim_end_matches('/'), "name": "x" }] }),
        );
        assert_eq!(r["serverInfo"]["name"], "ubis");
        e.tell("initialized", json!({}));
        e
    }

    fn uri(&self, path: &str) -> String {
        let p = self.dir.join(path).to_string_lossy().replace('\\', "/");
        // As VS Code writes it.
        let p = p.replace(' ', "%20").replacen(':', "%3A", 1);
        format!("file://{}{p}", if p.starts_with('/') { "" } else { "/" })
    }

    fn write(&mut self, m: Value) {
        let text = m.to_string();
        write!(self.input, "Content-Length: {}\r\n\r\n{text}", text.len()).unwrap();
        self.input.flush().unwrap();
    }

    fn tell(&mut self, method: &str, params: Value) {
        self.write(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    /// The next message; findings are remembered.
    fn next(&mut self) -> Value {
        let m = self.messages.recv_timeout(Duration::from_secs(20));
        let m = m.expect("the server says something");
        if m["method"] == "textDocument/publishDiagnostics" {
            let p = &m["params"];
            let list = p["diagnostics"].as_array().unwrap().clone();
            let uri = p["uri"].as_str().unwrap().to_lowercase();
            self.found.insert(uri, list);
        }
        m
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let id = self.id;
        self.write(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let m = self.next();
            if m["id"] == id {
                assert!(m.get("error").is_none(), "{method}: {m}");
                return m["result"].clone();
            }
        }
    }

    fn open(&mut self, path: &str) {
        let text = fs::read_to_string(self.dir.join(path)).unwrap();
        let uri = self.uri(path);
        self.tell(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": uri, "languageId": "x", "version": 1, "text": text } }),
        );
    }

    fn change(&mut self, path: &str, text: &str) {
        let uri = self.uri(path);
        self.tell(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": text }] }),
        );
    }

    /// Wait until the findings for a file have these codes.
    fn until(&mut self, path: &str, codes: &[&str]) -> Vec<Value> {
        let uri = self.uri(path).to_lowercase();
        loop {
            let list = self.found.get(&uri).cloned().unwrap_or_default();
            let now = list.iter().map(|d| d["code"].as_str().unwrap_or("-"));
            if now.eq(codes.iter().copied()) {
                return list;
            }
            self.next();
        }
    }

    fn at(&mut self, method: &str, path: &str, line: usize, character: usize) -> Value {
        let uri = self.uri(path);
        self.ask(
            &format!("textDocument/{method}"),
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": line, "character": character },
            }),
        )
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

const CONFIG: &str = r#"{ "input": ["styles"], "markup": ["src"], "externalCss": [] }"#;

#[test]
fn a_session() {
    let mut e = Editor::new(
        "session",
        &[
            ("app/ubis.config.json", CONFIG),
            ("app/styles/a.ubis.css", STYLES),
            ("app/styles/b.ubis.css", "@recipe card { @compose btn; }"),
            (
                "app/src/x.html",
                "<b class=\"btn dnager\">é</b>\n<b class=\"btn \">",
            ),
        ],
    );
    let (styles, page) = ("app/styles/a.ubis.css", "app/src/x.html");
    e.open(page);
    let found = e.until(page, &["UB4002"]);
    assert_eq!(
        found[0]["range"]["start"],
        json!({ "line": 0, "character": 14 })
    );

    // The misspelling can be corrected.
    let uri = e.uri(page);
    let fixes = e.ask(
        "textDocument/codeAction",
        json!({ "textDocument": { "uri": uri }, "context": { "diagnostics": found } }),
    );
    assert_eq!(fixes[0]["edit"]["changes"][&uri][0]["newText"], "danger");
    e.change(page, "<b class=\"btn danger\">é</b>\n<b class=\"btn \">");
    e.until(page, &[]);

    let list = e.at("completion", page, 1, 14);
    assert_eq!(list[1]["label"], "danger");
    assert_eq!(
        list[1]["textEdit"]["range"]["start"],
        json!({ "line": 1, "character": 14 })
    );
    let h = e.at("hover", page, 0, 15);
    assert!(
        h["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("color: red")
    );
    let to = e.at("definition", page, 0, 15);
    assert_eq!(
        to[0]["range"]["start"],
        json!({ "line": 4, "character": 11 })
    );
    assert!(to[0]["uri"].as_str().unwrap().ends_with("a.ubis.css"));

    // An unsaved change in one file shows in another, and in the markup.
    e.open(styles);
    e.change(styles, &STYLES.replace("btn", "knob"));
    e.until("app/styles/b.ubis.css", &["UB1107"]);
    // Broken text keeps what is known for completion.
    e.change(styles, &STYLES.replace("var(--gap);", "var(--"));
    let list = e.at("completion", styles, 3, 13);
    assert_eq!(list[0]["label"], "--gap");
    e.change(styles, STYLES);
    e.until("app/styles/b.ubis.css", &[]);

    let list = e.at("documentSymbol", styles, 0, 0);
    assert_eq!(list[1]["name"], "btn");
    let uri = e.uri(styles);
    let css = e.ask("ubis/css", json!({ "textDocument": { "uri": uri } }));
    assert!(css.as_str().unwrap().contains("gap: var(--gap);"));

    // Changes behind the editor's back.
    fs::write(e.dir.join("app/ubis.config.json"), "{").unwrap();
    let config = e.uri("app/ubis.config.json");
    e.tell(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": config, "type": 2 }] }),
    );
    e.until("app/ubis.config.json", &["-"]);
    assert!(
        e.at("hover", page, 0, 15)["contents"].is_object(),
        "the last good state"
    );

    e.ask("shutdown", Value::Null);
    e.tell("exit", Value::Null);
    assert!(e.child.wait().unwrap().success());
}

#[test]
fn ignoring_a_finding() {
    let mut e = Editor::new(
        "ignore",
        &[
            ("ubis.config.json", r#"{ "input": ["s"] }"#),
            ("s/a.ubis.css", "@recipe a {\n  colr: red;\n}\n"),
        ],
    );
    let file = "s/a.ubis.css";
    e.open(file);
    let found = e.until(file, &["UB0004"]);
    let uri = e.uri(file);
    let fixes = e.ask(
        "textDocument/codeAction",
        json!({ "textDocument": { "uri": uri }, "context": { "diagnostics": found } }),
    );
    assert_eq!(fixes[0]["title"], "Change to `color`");
    let edit = &fixes[1]["edit"]["changes"][&uri][0];
    let comment = edit["newText"].as_str().unwrap();
    assert_eq!(edit["range"]["start"], json!({ "line": 1, "character": 0 }));
    e.change(file, &format!("@recipe a {{\n{comment}  colr: red;\n}}\n"));
    e.until(file, &[]);
}

#[test]
fn projects_that_share_styles_and_files_without_a_project() {
    let shared = r#"{ "input": ["../shared"], "markup": ["src"] }"#;
    let mut e = Editor::new(
        "shared",
        &[
            ("one/ubis.config.json", shared),
            (
                "two/ubis.config.json",
                r#"{ "input": ["../shared"], "namespace": "two" }"#,
            ),
            ("shared/a.ubis.css", STYLES),
            (
                "shared/b.ubis.css",
                "@recipe card { @compose btn; top: var(--gpa) }",
            ),
            ("one/src/x.html", "<b class=\"btn\">"),
            ("two/x.html", "<b class=\"two-btn\">"),
            (
                "alone/x.ubis.css",
                "@import './y.ubis.css'; @recipe x { @compose y; }",
            ),
            ("alone/y.ubis.css", "@recipe y { @axis a(b); }"),
            ("alone/below/z.ubis.css", "@recipe y {}"),
        ],
    );
    // Not an error: `btn` is in the other file of the same input.
    e.open("shared/b.ubis.css");
    let found = e.until("shared/b.ubis.css", &["UB1201"]);
    assert_eq!(found[0]["data"]["text"], "--gap");
    for page in ["one/src/x.html", "two/x.html"] {
        e.open(page);
        assert!(e.at("hover", page, 0, 12)["contents"].is_object(), "{page}");
    }
    e.open("alone/x.ubis.css");
    e.until("alone/y.ubis.css", &["UB1104"]);
    // It stays open when it is deleted.
    fs::remove_file(e.dir.join("alone/x.ubis.css")).unwrap();
    e.change("alone/x.ubis.css", "@recipe x {}");
    let list = e.at("documentSymbol", "alone/x.ubis.css", 0, 0);
    assert_eq!(list[0]["name"], "x");
}
