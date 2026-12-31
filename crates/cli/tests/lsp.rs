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
    // Not where something else stands by now.
    e.change(page, "é <b class=\"btn dnager\">é</b>\n<b class=\"btn \">");
    let late = e.ask(
        "textDocument/codeAction",
        json!({ "textDocument": { "uri": uri }, "context": { "diagnostics": found } }),
    );
    assert_eq!(late, json!([]));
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

#[test]
fn ordinary_css_without_a_configuration() {
    let mut e = Editor::new(
        "ordinary",
        &[
            ("package.json", "{}"),
            (
                "src/a.css",
                ".p-4 { top: 1px }\n.p-8 { top: 2px; colr: red }\n",
            ),
            ("src/b.module.css", ".title { top: 0 }"),
            ("src/x.html", "<p class='p-4 p-8'>\n<p class='p-4 p-8'>"),
            (
                "src/y.jsx",
                "import s from './b.module.css';\n<b className={s.titel} />;",
            ),
        ],
    );
    let (css, page, script) = ("src/a.css", "src/x.html", "src/y.jsx");
    // Each place is a finding of its own.
    e.open(page);
    let found = e.until(page, &["UB5001", "UB5001"]);
    assert_eq!(
        found[1]["range"]["start"],
        json!({ "line": 1, "character": 10 })
    );
    let related = found[1]["relatedInformation"].as_array().unwrap();
    assert!(
        related[0]["location"]["uri"]
            .as_str()
            .unwrap()
            .ends_with("a.css")
    );
    // Only for what is open, and in the words of the folder.
    let uri = e.uri(css).to_lowercase();
    assert!(!e.found.contains_key(&uri));
    e.open(script);
    let found = e.until(script, &["UB5002"]);
    let message = found[0]["message"].as_str().unwrap();
    assert!(
        message.starts_with("`s.titel`: `src/b.module.css`"),
        "{message}"
    );
    e.open(css);
    let found = e.until(css, &["UB0004"]);

    // Corrections and comments work as in the other files.
    let uri = e.uri(css);
    let fixes = e.ask(
        "textDocument/codeAction",
        json!({ "textDocument": { "uri": uri }, "context": { "diagnostics": found } }),
    );
    assert_eq!(fixes[0]["title"], "Change to `color`");
    assert_eq!(fixes[1]["title"], "Ignore UB0004 here");
    // Before it is saved, a change in one file shows in another.
    e.change(css, ".p-4 { top: 1px }\n.p-8 { left: 2px }");
    e.until(css, &[]);
    e.until(page, &[]);
    e.change(css, ".p-4 { top: 1px }\n.p-8 { top: 2px }");
    e.until(page, &["UB5001", "UB5001"]);
    // Files that nobody opened, after a change on the disk.
    fs::write(e.dir.join("src/b.module.css"), ".titel { top: 0 }").unwrap();
    let changed = e.uri("src/b.module.css");
    e.tell(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": changed, "type": 2 }] }),
    );
    e.until(script, &[]);
}

#[test]
fn settings_for_ordinary_css() {
    let config =
        r#"{ "browsers": ["firefox"], "exclude": ["old"], "severity": {"UB3003": "off"} }"#;
    let css = ".a { width: stretch }\n.b { widht: 1px }";
    let mut e = Editor::new(
        "settings",
        &[
            ("ubis.config.json", config),
            ("a.css", css),
            ("old/a.css", css),
        ],
    );
    e.open("old/a.css");
    e.open("a.css");
    e.until("a.css", &["UB0015", "UB0004"]);
    // An answer comes after all that was found.
    e.at("hover", "old/a.css", 0, 0);
    e.until("old/a.css", &[]);
}

#[test]
fn a_folder_that_is_no_project_is_not_read() {
    let mut e = Editor::new("loose", &[("a.css", "a { colr: red }"), ("b.css", "")]);
    // The tests run inside of a repository, which counts.
    let outside = std::env::temp_dir().join("ubis lsp loose");
    let _ = fs::remove_dir_all(&outside);
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("a.css"), "a { colr: red }").unwrap();
    e.dir = outside.clone();
    let root = e.uri("");
    e.tell(
        "workspace/didChangeWorkspaceFolders",
        json!({ "event": { "removed": [], "added": [{ "uri": root.trim_end_matches('/') }] } }),
    );
    e.open("a.css");
    e.until("a.css", &["UB0004"]);
    let _ = fs::remove_dir_all(&outside);
}

const PAGE: &[(&str, &str)] = &[
    ("package.json", "{}"),
    (
        "src/a.css",
        "@media print {\n  .btn:hover { color: var(--ink); top: 0 }\n}\n:root { --ink: red }\n",
    ),
    (
        "src/x.jsx",
        "const é = 'btn';\nexport const A = ({ on }) => <b className={on ? \"btn\" : \"\"} data-x=\"btn\" />;\n",
    ),
    ("src/y.html", "<p class='btn' style='color: var(--ink)'>"),
];

#[test]
fn names_in_ordinary_files() {
    let mut e = Editor::new("names", PAGE);
    let (css, script, page) = ("src/a.css", "src/x.jsx", "src/y.html");
    e.open(css);
    e.open(page);
    let h = e.at("hover", page, 0, 11);
    let text = h["contents"]["value"].as_str().unwrap();
    assert!(
        text.starts_with("**.btn**: in 1 selector, used in 2 places, and perhaps in 2 more"),
        "{text}"
    );
    assert!(
        text.contains(
            "src/a.css:2\n```css\n@media print {\n  .btn:hover {\n    color: var(--ink);"
        ),
        "{text}"
    );
    let to = e.at("definition", page, 0, 34);
    assert_eq!(
        to[0]["range"]["start"],
        json!({ "line": 3, "character": 8 })
    );
    assert_eq!(to[0]["uri"], e.uri(css));

    // An unsaved change counts, and files that nobody opened.
    e.change(page, "<p class='x btn'>");
    let uri = e.uri(css);
    let list = e.ask(
        "textDocument/references",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 1, "character": 4 },
            "context": { "includeDeclaration": false },
        }),
    );
    let at = |r: &Value| {
        let file = r["uri"]
            .as_str()
            .unwrap()
            .rsplit('/')
            .next()
            .unwrap()
            .to_string();
        let start = &r["range"]["start"];
        format!("{file}:{}:{}", start["line"], start["character"])
    };
    let list: Vec<String> = list.as_array().unwrap().iter().map(at).collect();
    // First what is certain.
    assert_eq!(
        list,
        ["x.jsx:1:49", "y.html:0:12", "x.jsx:0:11", "x.jsx:1:68"]
    );

    let place = e.at("prepareRename", css, 1, 4);
    assert_eq!(place["placeholder"], "btn");
    let rename = |e: &mut Editor, new: &str| {
        let uri = e.uri(css);
        e.id += 1;
        let id = e.id;
        e.write(
            json!({ "jsonrpc": "2.0", "id": id, "method": "textDocument/rename", "params": {
                "textDocument": { "uri": uri },
                "position": { "line": 1, "character": 4 },
                "newName": new,
            }}),
        );
        let mut said = String::new();
        loop {
            let m = e.next();
            if m["method"] == "window/showMessage" {
                said = m["params"]["message"].as_str().unwrap().to_string();
            }
            if m["id"] == id {
                return (m, said);
            }
        }
    };
    let (refused, _) = rename(&mut e, "x y");
    assert_eq!(refused["error"]["code"], -32803);
    let (answer, said) = rename(&mut e, "card");
    let changes = answer["result"]["changes"].as_object().unwrap();
    assert_eq!(changes.len(), 3);
    assert_eq!(changes[&e.uri(script)].as_array().unwrap().len(), 1);
    assert!(
        said.contains("src/x.jsx:1: a string has this word"),
        "{said}"
    );
}

#[test]
fn an_editor_that_asks_about_doubts() {
    let mut e = Editor::new("doubts", PAGE);
    let root = e.uri("");
    let edits = json!({ "documentChanges": true, "changeAnnotationSupport": {} });
    e.ask(
        "initialize",
        json!({
            "rootUri": root.trim_end_matches('/'),
            "capabilities": { "workspace": { "workspaceEdit": edits } },
        }),
    );
    e.open("src/a.css");
    let uri = e.uri("src/a.css");
    let r = e.ask(
        "textDocument/rename",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 1, "character": 4 },
            "newName": "card",
        }),
    );
    assert_eq!(
        r["changeAnnotations"]["possible"]["needsConfirmation"],
        true
    );
    let all = r["documentChanges"].as_array().unwrap().iter();
    let all: Vec<&Value> = all.flat_map(|d| d["edits"].as_array().unwrap()).collect();
    let asked = all
        .iter()
        .filter(|e| e["annotationId"] == "possible")
        .count();
    assert_eq!((all.len(), asked), (5, 2));
}
