//! Language server: `ubis lsp`.
//!
//! One thread reads messages, the other answers them. Everything is checked
//! again shortly after the last change, from the files as the editor has
//! them. Works from the same configuration as the command line, so both say
//! the same.

mod features;
mod names;
mod place;
mod shape;
mod sites;

use features::{Kind, Symbol, Target, View};
use place::{key, offset, path, range, uri};
use serde_json::{Value, json};
use sites::{Folder, Open};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};
use ubis_analysis::{Diagnostic, Edit, Label, Severity, Source};
use ubis_compiler::{Compilation, MARKUP, compile};
use ubis_project::index::{Index, Place};
use ubis_project::{Config, Settings, files, fix::removal};

const CONFIG: &str = "ubis.config.json";
const DOCS: &str = "https://github.com/hexplus/ubis/blob/main/docs/diagnostics.md";
/// Quiet time after which a change is checked.
const PAUSE: Duration = Duration::from_millis(120);
/// A check that takes longer than this is not repeated before answering.
const QUICK: Duration = Duration::from_millis(60);
/// Findings that are shown for one file.
const MOST: usize = 1000;

/// Serve until the editor says `exit` or closes the input.
pub fn run() -> Result<(), String> {
    let (send, receive) = channel();
    std::thread::spawn(move || {
        let mut input = std::io::stdin().lock();
        while let Some(message) = read(&mut input) {
            if send.send(message).is_err() {
                break;
            }
        }
    });
    let mut server = Server::default();
    loop {
        let next = if server.stale {
            // Not again and again while somebody types, if it takes long.
            receive.recv_timeout(PAUSE.max(server.last_took / 2))
        } else {
            receive.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match next {
            Ok(m) if m["method"] == "exit" => return Ok(()),
            Ok(m) => server.message(&m),
            Err(RecvTimeoutError::Timeout) => server.refresh(),
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

/// `None` at the end of the input, or when it is not the protocol.
fn read(input: &mut impl BufRead) -> Option<Value> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<u64>().ok().filter(|n| *n < 1 << 28);
        }
    }
    let mut body = Vec::new();
    input.take(length?).read_to_end(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

fn send(message: &Value) {
    let text = message.to_string();
    let mut out = std::io::stdout().lock();
    // If the editor is gone, reading will end too.
    let _ = write!(out, "Content-Length: {}\r\n\r\n{text}", text.len());
    let _ = out.flush();
}

fn notify(method: &str, params: Value) {
    send(&json!({ "jsonrpc": "2.0", "method": method, "params": params }));
}

/// A name in an open file.
struct Named {
    symbol: ubis_project::index::Symbol,
    range: Value,
    text: String,
    /// The folder, with a slash.
    prefix: String,
}

fn address(known: &HashMap<String, String>, s: &Source) -> String {
    let path = Path::new(&s.path);
    known.get(&key(path)).cloned().unwrap_or_else(|| uri(path))
}

struct Document {
    uri: String,
    path: PathBuf,
    text: String,
    /// The project it is checked with.
    project: Option<usize>,
}

impl Document {
    /// Not a file with recipes.
    fn markup(&self) -> bool {
        !self.path.to_string_lossy().ends_with(".ubis.css")
    }

    fn css(&self) -> bool {
        self.path.to_string_lossy().ends_with(".css")
    }
}

/// A directory with a configuration, or without one where a stylesheet is
/// open that belongs to no configuration.
struct Project {
    dir: PathBuf,
    configured: bool,
    /// Read the files again.
    dirty: bool,
    settings: Option<Settings>,
    compiled: Option<Compilation>,
    /// Why it could not be read. What was read before stays.
    problem: Option<String>,
}

#[derive(Default)]
struct Server {
    folders: Vec<Folder>,
    projects: Vec<Project>,
    documents: BTreeMap<String, Document>,
    /// Something changed since the last check.
    stale: bool,
    last_took: Duration,
    /// Addresses with findings that the editor shows.
    published: HashSet<String>,
    registers: bool,
    /// The editor can ask about some of the changes of a renaming.
    annotates: bool,
    /// The editor wants nothing about ordinary CSS.
    recipes_only: bool,
}

impl Server {
    fn message(&mut self, m: &Value) {
        let method = m["method"].as_str().unwrap_or("");
        let p = &m["params"];
        let Some(id) = m.get("id") else {
            self.notification(method, p);
            return;
        };
        if method.is_empty() {
            return; // an answer to us
        }
        if self.stale
            && p["textDocument"].is_object()
            && (self.last_took < QUICK || self.first_time(p))
        {
            self.refresh();
        }
        // A bug in one answer must not take the others along.
        let answer = catch_unwind(AssertUnwindSafe(|| self.request(method, p)));
        send(&match answer {
            Ok(Some(Ok(result))) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            // Such as a name that exists already.
            Ok(Some(Err(why))) => json!({ "jsonrpc": "2.0", "id": id, "error": {
                "code": -32803, "message": why,
            }}),
            Ok(None) => json!({ "jsonrpc": "2.0", "id": id, "error": {
                "code": -32601, "message": format!("`{method}` is not supported"),
            }}),
            Err(_) => json!({ "jsonrpc": "2.0", "id": id, "error": {
                "code": -32603, "message": format!("ubis failed on `{method}`; this is a bug"),
            }}),
        });
    }

    fn notification(&mut self, method: &str, p: &Value) {
        let doc = &p["textDocument"];
        let address = doc["uri"].as_str().unwrap_or("");
        match method {
            "initialized" => {
                if self.registers {
                    let watchers: Vec<_> = [
                        "**/*.css",
                        "**/*.{html,htm,jsx,tsx,js,mjs,ts,vue,svelte,astro}",
                        &format!("**/{CONFIG}"),
                    ]
                    .iter()
                    .map(|g| json!({ "globPattern": g }))
                    .collect();
                    send(&json!({
                        "jsonrpc": "2.0", "id": "watch", "method": "client/registerCapability",
                        "params": { "registrations": [{
                            "id": "watch", "method": "workspace/didChangeWatchedFiles",
                            "registerOptions": { "watchers": watchers },
                        }]},
                    }));
                }
            }
            "textDocument/didOpen" => {
                let Some(path) = path(address) else { return };
                let mut document = Document {
                    uri: address.into(),
                    text: doc["text"].as_str().unwrap_or("").into(),
                    project: None,
                    path,
                };
                let k = key(&document.path);
                // Questions can come before the next check.
                document.project = owner(&self.projects, &k, &document);
                self.documents.insert(k, document);
                self.touch();
            }
            "textDocument/didChange" => {
                // Whole documents, as announced in `initialize`.
                let changes = p["contentChanges"].as_array();
                let text = changes
                    .and_then(|c| c.last())
                    .and_then(|c| c["text"].as_str());
                let Some((path, text)) = path(address).zip(text) else {
                    return;
                };
                let k = key(&path);
                if let Some(d) = self.documents.get_mut(&k) {
                    d.text = text.into();
                    if !d.markup() {
                        for x in &mut self.projects {
                            x.dirty |= x.has(&k);
                        }
                    }
                    self.folders.iter_mut().for_each(Folder::changed);
                    self.stale = true;
                }
            }
            "textDocument/didClose" => {
                if let Some(path) = path(address) {
                    self.documents.remove(&key(&path));
                    self.touch();
                }
            }
            "textDocument/didSave" => {
                self.folders.iter_mut().for_each(Folder::touch);
                self.touch();
            }
            "workspace/didChangeWatchedFiles" => {
                let changes = p["changes"].as_array().into_iter().flatten();
                let mut uris = changes.filter_map(|c| c["uri"].as_str());
                if uris.any(|u| u.ends_with(CONFIG)) {
                    self.discover();
                }
                self.folders.iter_mut().for_each(Folder::touch);
                self.touch();
            }
            "workspace/didChangeWorkspaceFolders" => {
                let list = |v: &Value| -> Vec<PathBuf> {
                    let all = v.as_array().into_iter().flatten();
                    all.filter_map(|f| path(f["uri"].as_str()?)).collect()
                };
                let gone = list(&p["event"]["removed"]);
                self.folders.retain(|f| !gone.contains(&f.dir));
                let added = list(&p["event"]["added"]);
                self.folders.extend(added.into_iter().map(Folder::new));
                self.discover();
            }
            _ => {}
        }
    }

    fn touch(&mut self) {
        self.projects.iter_mut().for_each(|p| p.dirty = true);
        self.folders.iter_mut().for_each(Folder::changed);
        self.stale = true;
    }

    /// Is this about a project of which nothing is known yet? It is compiled
    /// when one of its files is open.
    fn first_time(&self, p: &Value) -> bool {
        let project = self.document(p).and_then(|d| self.projects.get(d.project?));
        project.is_some_and(|p| p.compiled.is_none() && p.problem.is_none())
    }

    /// `None` if there is no such method.
    fn request(&mut self, method: &str, p: &Value) -> Option<Result<Value, String>> {
        Some(Ok(match method {
            "initialize" => self.initialize(p),
            "shutdown" => Value::Null,
            "textDocument/completion" => self.completion(p).unwrap_or_default(),
            "textDocument/hover" => self.hover(p).unwrap_or_default(),
            "textDocument/definition" => self.definition(p).unwrap_or_default(),
            "textDocument/documentSymbol" => self.symbols(p).unwrap_or_default(),
            "textDocument/codeAction" => self.actions(p),
            "textDocument/references" => self.references(p).unwrap_or_default(),
            "textDocument/prepareRename" => self.prepare(p).unwrap_or_default(),
            "textDocument/rename" => return Some(self.rename(p)),
            "ubis/css" => {
                let css = |d: &Document| (!d.markup()).then(|| shape::as_css(&d.text));
                json!(self.document(p).and_then(css))
            }
            _ => return None,
        }))
    }

    fn initialize(&mut self, p: &Value) -> Value {
        let folders = p["workspaceFolders"].as_array();
        let one = p["rootUri"].as_str();
        let folders: Vec<PathBuf> = match folders {
            Some(l) => l.iter().filter_map(|f| path(f["uri"].as_str()?)).collect(),
            None => one.and_then(path).into_iter().collect(),
        };
        self.folders = folders.into_iter().map(Folder::new).collect();
        let watch = &p["capabilities"]["workspace"]["didChangeWatchedFiles"];
        self.registers = watch["dynamicRegistration"] == true;
        let edits = &p["capabilities"]["workspace"]["workspaceEdit"];
        self.recipes_only = p["initializationOptions"]["ordinaryCss"] == false;
        self.annotates =
            edits["documentChanges"] == true && edits["changeAnnotationSupport"].is_object();
        self.discover();
        json!({
            "serverInfo": { "name": "ubis", "version": env!("CARGO_PKG_VERSION") },
            "capabilities": {
                "positionEncoding": "utf-16",
                "textDocumentSync": { "openClose": true, "change": 1, "save": true },
                "completionProvider": {
                    "triggerCharacters": ["-", "@", "(", " ", "\"", "'", ":", "_"],
                },
                "hoverProvider": true,
                "definitionProvider": true,
                "referencesProvider": true,
                "renameProvider": { "prepareProvider": true },
                "documentSymbolProvider": true,
                "codeActionProvider": { "codeActionKinds": ["quickfix"] },
                "workspace": { "workspaceFolders": {
                    "supported": true, "changeNotifications": true,
                }},
            },
        })
    }

    /// Find the configurations. Known projects keep their state.
    fn discover(&mut self) {
        let mut old = std::mem::take(&mut self.projects);
        for f in &self.folders {
            for config in files::find(&f.dir, CONFIG) {
                let dir = config.parent().unwrap_or(&f.dir).to_path_buf();
                if self.projects.iter().any(|p| p.dir == dir) {
                    continue; // folders can contain each other
                }
                let known = old.iter().position(|p| p.dir == dir && p.configured);
                self.projects.push(match known {
                    Some(i) => old.swap_remove(i),
                    None => Project::new(dir, true),
                });
            }
        }
        for d in self.documents.values_mut() {
            d.project = None; // the numbers have changed
        }
        self.touch();
    }

    /// Read and compile what needs it, and publish all findings.
    fn refresh(&mut self) {
        let start = Instant::now();
        self.stale = false;
        // Should this fail, the next change gets another chance.
        let _ = catch_unwind(AssertUnwindSafe(|| self.check()));
        self.last_took = start.elapsed();
    }

    fn check(&mut self) {
        let open: HashMap<String, String> = self
            .documents
            .iter()
            .map(|(k, d)| (k.clone(), d.text.clone()))
            .collect();
        for p in &mut self.projects {
            p.read(&open);
        }
        for (k, d) in &mut self.documents {
            d.project = owner(&self.projects, k, d);
            if d.project.is_none() && !d.markup() {
                let dir = d.path.parent().unwrap_or(Path::new("")).to_path_buf();
                let alone = |p: &Project| p.dir == dir && !p.configured;
                d.project = self.projects.iter().position(alone).or_else(|| {
                    let mut p = Project::new(dir, false);
                    p.read(&open);
                    self.projects.push(p);
                    Some(self.projects.len() - 1)
                });
            }
        }
        let used: HashSet<usize> = self.documents.values().filter_map(|d| d.project).collect();
        // By address; the first project to speak of a shared file decides.
        let mut found: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        for (i, p) in self.projects.iter_mut().enumerate() {
            if !used.contains(&i) {
                continue;
            }
            p.compile();
            let mut round: BTreeMap<String, Vec<Value>> = BTreeMap::new();
            let config = p.dir.join(CONFIG);
            let mut problem = p.problem.clone();
            if let (Some(s), Some(c)) = (&p.settings, &p.compiled) {
                let mut address = |source: &Source| {
                    let path = Path::new(&source.path);
                    let open = self.documents.get(&key(path));
                    open.map_or_else(|| uri(path), |d| d.uri.clone())
                };
                for x in &s.sources {
                    round.entry(address(x)).or_default();
                }
                let mut sources = s.sources.clone();
                let mut diagnostics = c.diagnostics.clone();
                if c.artifacts.is_some() {
                    let docs = self.documents.values();
                    let markup: Vec<Source> = docs
                        .filter(|d| d.project == Some(i) && d.markup() && p.checks(&d.path))
                        .map(|d| Source {
                            path: files::display(&d.path),
                            text: d.text.clone(),
                        })
                        .collect();
                    match s.check_markup(c, &markup) {
                        Ok((more, _)) => diagnostics.extend(more),
                        Err(e) => problem = problem.or(Some(e)),
                    }
                    sources.extend(markup);
                }
                for d in &diagnostics {
                    let source = &sources[d.labels[0].source];
                    let shown = diagnostic(d, &sources, &mut address);
                    round.entry(address(source)).or_default().push(shown);
                }
            }
            if let Some(e) = problem {
                let at = if p.configured {
                    uri(&config)
                } else {
                    continue; // about the file itself, which says it better
                };
                let zero = json!({ "line": 0, "character": 0 });
                round.entry(at).or_default().push(json!({
                    "range": { "start": zero, "end": zero },
                    "severity": 1, "source": "ubis", "message": e,
                }));
            }
            for (at, list) in round {
                found.entry(at).or_insert(list);
            }
        }
        if !self.recipes_only {
            self.ordinary(&mut found);
        }
        found.retain(|_, l| !l.is_empty());
        for gone in self.published.iter().filter(|u| !found.contains_key(*u)) {
            notify(
                "textDocument/publishDiagnostics",
                json!({ "uri": gone, "diagnostics": [] }),
            );
        }
        self.published = found.keys().cloned().collect();
        for (at, list) in found {
            notify(
                "textDocument/publishDiagnostics",
                json!({ "uri": at, "diagnostics": list }),
            );
        }
    }

    /// Adds what is found in the open files that are not about recipes.
    fn ordinary(&mut self, found: &mut BTreeMap<String, Vec<Value>>) {
        let plain = self.documents.iter().filter(|(_, d)| d.markup());
        let open: HashMap<String, (PathBuf, String)> = plain
            .map(|(k, d)| (k.clone(), (d.path.clone(), d.text.clone())))
            .collect();
        let mut done: HashSet<&String> = HashSet::new();
        for f in &mut self.folders {
            let ours = |d: &Document| within(&d.path, &f.dir);
            if !open.keys().any(|k| ours(&self.documents[k])) {
                continue;
            }
            // A file is in one folder; one inside of another has its own.
            let site = catch_unwind(AssertUnwindSafe(|| f.check(&open)));
            let Ok(Ok(site)) = site else { continue };
            let prefix = format!("{}/", files::display(&f.dir));
            let mut address = |s: &Source| {
                let path = Path::new(&s.path);
                let known = self.documents.get(&key(path));
                known.map_or_else(|| uri(path), |d| d.uri.clone())
            };
            let mut seen: HashMap<&String, Vec<Value>> = HashMap::new();
            for d in &site.diagnostics {
                // Projects speak of recipes, with their own settings.
                let recipes = ["UB1", "UB2", "UB4"].iter().any(|c| d.code.starts_with(c));
                if recipes {
                    continue;
                }
                let of = |l: &Label| {
                    let k = key(Path::new(&site.sources[l.source].path));
                    open.get_key_value(&k).map(|(k, _)| k)
                };
                // Each place is one of its own here.
                let mut left = MOST;
                let mut wanted = |l: &Label| {
                    let fine = left > 0 && of(l).is_some();
                    left -= usize::from(fine);
                    fine
                };
                d.each(&mut wanted, &mut |one| {
                    let list = of(&one.labels[0]).map(|k| seen.entry(k).or_default());
                    let Some(list) = list.filter(|l| l.len() < MOST) else {
                        return;
                    };
                    let mut shown = diagnostic(one, &site.sources, &mut address);
                    let message = shown["message"].as_str().unwrap_or("");
                    shown["message"] = json!(message.replace(&prefix, ""));
                    if d.severity == Severity::Info {
                        shown["severity"] = json!(4); // `ubis check` only counts them
                    }
                    list.push(shown);
                });
            }
            for (k, list) in seen {
                if !done.insert(k) {
                    continue;
                }
                let all = found.entry(self.documents[k].uri.clone()).or_default();
                let same =
                    |a: &Value, b: &Value| a["code"] == b["code"] && a["range"] == b["range"];
                let list: Vec<Value> = list
                    .into_iter()
                    .filter(|d| !all.iter().any(|a| same(a, d)))
                    .collect();
                all.extend(list);
            }
        }
    }

    fn document(&self, p: &Value) -> Option<&Document> {
        let path = path(p["textDocument"]["uri"].as_str()?)?;
        self.documents.get(&key(&path))
    }

    /// The document, its project's state, and the offset of the cursor.
    fn cursor(&self, p: &Value) -> Option<(&Document, View<'_>, usize)> {
        let d = self.document(p)?;
        let project = &self.projects.get(d.project?)?;
        let view = View {
            sources: &project.settings.as_ref()?.sources,
            compiled: project.compiled.as_ref()?,
        };
        let number = |v: &Value| v.as_u64().unwrap_or(0) as usize;
        let at = &p["position"];
        let at = offset(&d.text, number(&at["line"]), number(&at["character"]));
        Some((d, view, at))
    }

    fn completion(&self, p: &Value) -> Option<Value> {
        let (d, v, at) = self.cursor(p)?;
        let list = features::complete(&v, &d.text, at, d.markup())?;
        // Replace the whole name that the cursor is in.
        let mut span = shape::word(&d.text, at);
        if d.text[..span.start].ends_with('@') {
            span.start -= 1;
        }
        // `tone:danger` is one name in markup.
        if d.markup() && d.text[..span.start].ends_with(':') {
            let axis = shape::word(&d.text, span.start - 1);
            if axis.start < axis.end {
                span.start = axis.start;
            }
        }
        let at = range(&d.text, span);
        let items: Vec<Value> = list
            .into_iter()
            .enumerate()
            .map(|(i, c)| {
                let mut v = json!({
                    "label": c.label,
                    "kind": match c.kind {
                        Kind::Token => 6,
                        Kind::Color => 16,
                        Kind::Recipe => 7,
                        Kind::Slot => 5,
                        Kind::Axis => 10,
                        Kind::Value => 20,
                        Kind::Keyword => 14,
                    },
                    "detail": c.detail,
                    // In the order of the source, which is often one of size.
                    "sortText": format!("{i:05}"),
                    "textEdit": { "range": at, "newText": c.insert },
                });
                if c.kind == Kind::Color {
                    v["documentation"] = json!(c.text); // shown as a swatch
                }
                v
            })
            .collect();
        Some(json!(items))
    }

    /// What the name under the cursor is, where it stands, and the names of
    /// the folder.
    fn name(&mut self, p: &Value) -> Option<(Named, &Index)> {
        if self.recipes_only {
            return None;
        }
        let d = self.document(p)?;
        let at = &p["position"];
        let (line, character) = (at["line"].as_u64()?, at["character"].as_u64()?);
        let at = offset(&d.text, line as usize, character as usize);
        let (path, text) = (d.path.clone(), d.text.clone());
        let all: Open = self
            .documents
            .iter()
            .map(|(k, d)| (k.clone(), (d.path.clone(), d.text.clone())))
            .collect();
        let folders = self.folders.iter_mut();
        let folder = folders
            .filter(|f| within(&path, &f.dir))
            .max_by_key(|f| f.dir.as_os_str().len())?;
        let prefix = format!("{}/", files::display(&folder.dir));
        let index = folder.index(&all)?;
        let source = index
            .sources
            .iter()
            .position(|s| key(Path::new(&s.path)) == key(&path))?;
        let (symbol, span) = index.at(source, at)?;
        let named = Named {
            symbol,
            range: range(&text, span),
            text: span.of(&text).to_string(),
            prefix,
        };
        Some((named, index))
    }

    /// The addresses as the editor writes them.
    fn addresses(&self) -> HashMap<String, String> {
        let all = self.documents.iter();
        all.map(|(k, d)| (k.clone(), d.uri.clone())).collect()
    }

    fn references(&mut self, p: &Value) -> Option<Value> {
        let known = self.addresses();
        let all = p["context"]["includeDeclaration"] != false;
        let (n, index) = self.name(p)?;
        let wanted = |x: &Place| (all || !x.definition) && !x.partial();
        let list = names::locations(index, &n.symbol, &wanted, &|s| address(&known, s));
        Some(json!(list))
    }

    fn prepare(&mut self, p: &Value) -> Option<Value> {
        let (n, _) = self.name(p)?;
        Some(json!({ "range": n.range, "placeholder": n.text }))
    }

    fn rename(&mut self, p: &Value) -> Result<Value, String> {
        let known = self.addresses();
        let annotates = self.annotates;
        let new = p["newName"].as_str().unwrap_or("");
        let Some((n, index)) = self.name(p) else {
            return Err("there is no class, ID, custom property or animation here".into());
        };
        let to = |m: String| m.replace(&n.prefix, "");
        let r = index.rename(&n.symbol, new).map_err(to)?;
        let address = |s: &Source| address(&known, s);
        let (edit, said) = names::edit(index, &n.symbol, r, annotates, &n.prefix, &address);
        if let Some(m) = said {
            notify("window/showMessage", json!({ "type": 2, "message": to(m) }));
        }
        Ok(edit)
    }

    fn hover(&mut self, p: &Value) -> Option<Value> {
        if let Some(known) = self.about_recipes(p) {
            return Some(known);
        }
        let (n, index) = self.name(p)?;
        let text = names::hover(index, &n.symbol, &n.prefix)?;
        Some(json!({
            "contents": { "kind": "markdown", "value": text },
            "range": n.range,
        }))
    }

    fn about_recipes(&self, p: &Value) -> Option<Value> {
        let (d, v, at) = self.cursor(p)?;
        let (text, span) = features::hover(&v, &d.text, at, d.markup())?;
        Some(json!({
            "contents": { "kind": "markdown", "value": text },
            "range": range(&d.text, span),
        }))
    }

    fn definition(&mut self, p: &Value) -> Option<Value> {
        let recipes = self.of_recipes(p);
        if recipes.as_ref().is_some_and(|l| !l.is_empty()) {
            return recipes.map(|l| json!(l));
        }
        let known = self.addresses();
        let (n, index) = self.name(p)?;
        let wanted = |x: &Place| x.definition;
        let list = names::locations(index, &n.symbol, &wanted, &|s| address(&known, s));
        Some(json!(list))
    }

    fn of_recipes(&self, p: &Value) -> Option<Vec<Value>> {
        let (d, v, at) = self.cursor(p)?;
        let dir = d.path.parent().unwrap_or(Path::new(""));
        let targets = features::definition(&v, &d.text, at, d.markup(), dir);
        let list: Vec<Value> = targets
            .into_iter()
            .filter_map(|t| match t {
                Target::At(at) => {
                    let s = &v.sources[at.source];
                    let to = Path::new(&s.path);
                    Some(json!({ "uri": uri(to), "range": range(&s.text, at.span) }))
                }
                Target::File(to) => {
                    let to = ubis_compiler::clean(&to);
                    let start = json!({ "line": 0, "character": 0 });
                    to.is_file().then(
                        || json!({ "uri": uri(&to), "range": { "start": start, "end": start } }),
                    )
                }
            })
            .collect();
        Some(list)
    }

    fn symbols(&self, p: &Value) -> Option<Value> {
        fn show(list: &[Symbol], text: &str) -> Vec<Value> {
            list.iter()
                .map(|s| {
                    json!({
                        "name": s.name,
                        "detail": s.detail,
                        "kind": match s.kind {
                            Kind::Recipe => 5,
                            Kind::Slot => 8,
                            Kind::Axis => 10,
                            Kind::Value => 22,
                            Kind::Token | Kind::Color => 14,
                            Kind::Keyword => 3,
                        },
                        "range": range(text, s.span),
                        "selectionRange": range(text, s.span),
                        "children": show(&s.children, text),
                    })
                })
                .collect()
        }
        let d = self.document(p).filter(|d| !d.markup())?;
        Some(json!(show(&features::symbols(&d.text), &d.text)))
    }

    /// Correct a misspelled name, which the finding carries, or ignore a finding
    /// with a comment. In markup it depends on the language where one can be.
    fn actions(&self, p: &Value) -> Value {
        let address = &p["textDocument"]["uri"];
        let (mut out, mut ignore) = (Vec::new(), Vec::new());
        let document = self.document(p).filter(|d| d.css());
        for d in p["context"]["diagnostics"].as_array().into_iter().flatten() {
            if let (Some(x), Some(code), Some(address)) =
                (document, d["code"].as_str(), address.as_str())
                && d["severity"] != 1
                && !matches!(code, "UB0009" | "UB0010")
            {
                let line = d["range"]["start"]["line"].as_u64().unwrap_or(0) as usize;
                let text = x.text.lines().nth(line).unwrap_or("");
                let indent = &text[..text.len() - text.trim_start().len()];
                let at = json!({ "line": line, "character": 0 });
                let comment = format!("{indent}/* ubis-ignore {code}: reason */\n");
                let mut edit = json!({ "changes": {} });
                edit["changes"][address] =
                    json!([{ "range": { "start": at, "end": at }, "newText": comment }]);
                ignore.push(json!({
                    "title": format!("Ignore {code} here"),
                    "kind": "quickfix",
                    "diagnostics": [d],
                    "edit": edit,
                }));
            }
            let fix = &d["data"];
            let (Some(text), true) = (fix["text"].as_str(), fix["range"].is_object()) else {
                continue;
            };
            // The finding may be from before the last change.
            let now = self.document(p).and_then(|x| {
                let at = |p: &Value| {
                    let (line, character) = (p["line"].as_u64()?, p["character"].as_u64()?);
                    Some(offset(&x.text, line as usize, character as usize))
                };
                x.text
                    .get(at(&fix["range"]["start"])?..at(&fix["range"]["end"])?)
            });
            if now != fix["old"].as_str() {
                continue;
            }
            let mut edit = json!({ "changes": {} });
            if let Some(address) = address.as_str() {
                edit["changes"][address] = json!([{ "range": fix["range"], "newText": text }]);
            }
            out.push(json!({
                "title": if text.is_empty() {
                    "Remove it".to_string()
                } else {
                    format!("Change to `{text}`")
                },
                "kind": "quickfix",
                "diagnostics": [d],
                "isPreferred": true,
                "edit": edit,
            }));
        }
        out.extend(ignore);
        json!(out)
    }
}

impl Project {
    fn new(dir: PathBuf, configured: bool) -> Project {
        Project {
            dir,
            configured,
            dirty: true,
            settings: None,
            compiled: None,
            problem: None,
        }
    }

    fn read(&mut self, open: &HashMap<String, String>) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        let config = if self.configured {
            Config::load(&self.dir.join(CONFIG)).map(|c| c.below(&self.dir))
        } else {
            Ok(Config {
                input: stylesheets(&self.dir),
                ..Config::default()
            })
        };
        let settings = config.and_then(|mut c| {
            c.prune = false; // reads every file, and changes no finding
            Settings::resolve(c, &self.dir, &|p| open.get(&key(p)).cloned())
        });
        match settings {
            Ok(s) => {
                self.problem = None;
                if self.settings.as_ref() != Some(&s) {
                    self.settings = Some(s);
                    self.compiled = None;
                }
            }
            Err(e) => self.problem = Some(e),
        }
    }

    fn compile(&mut self) {
        if let (Some(s), None) = (&self.settings, &self.compiled) {
            let c = catch_unwind(AssertUnwindSafe(|| compile(&s.sources, &s.options)));
            match c {
                Ok(c) => self.compiled = Some(c),
                Err(_) => self.problem = Some("the compiler failed; this is a bug in ubis".into()),
            }
        }
    }

    fn has(&self, k: &str) -> bool {
        let sources = self.settings.iter().flat_map(|s| &s.sources);
        sources.into_iter().any(|s| key(Path::new(&s.path)) == k)
    }

    /// Is this file among the markup that the configuration lists?
    fn checks(&self, file: &Path) -> bool {
        let listed = self.settings.iter().flat_map(|s| &s.markup);
        listed.into_iter().any(|m| within(file, m))
            && MARKUP.iter().any(|e| file.to_string_lossy().ends_with(e))
    }
}

/// Only the directory itself: it can be anything, such as all downloads.
fn stylesheets(dir: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut list: Vec<PathBuf> = entries
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".ubis.css") && p.is_file())
        .collect();
    list.sort();
    list
}

fn within(file: &Path, dir: &Path) -> bool {
    let (file, dir) = (key(file), key(dir));
    file == dir
        || file
            .strip_prefix(&dir)
            .is_some_and(|r| r.starts_with('/') || dir.ends_with('/'))
}

/// The project a document belongs to: one that lists it, or for markup one
/// whose directory it is in. The closest directory wins.
fn owner(projects: &[Project], k: &str, d: &Document) -> Option<usize> {
    let mut best: Option<(bool, usize, usize)> = None;
    for (i, p) in projects.iter().enumerate() {
        let near = within(&d.path, &p.dir);
        let listed = if d.markup() {
            p.checks(&d.path)
        } else {
            p.has(k)
        };
        if !listed && !(d.markup() && near && p.configured) {
            continue;
        }
        let depth = if near { key(&p.dir).len() } else { 0 };
        let rank = (listed, depth, i);
        // The first of equals.
        if best.is_none_or(|b| (rank.0, rank.1) > (b.0, b.1)) {
            best = Some(rank);
        }
    }
    best.map(|b| b.2)
}

fn diagnostic(
    d: &Diagnostic,
    sources: &[Source],
    address: &mut dyn FnMut(&Source) -> String,
) -> Value {
    let (first, others) = d.labels.split_first().expect("a finding has a place");
    let source = &sources[first.source];
    let mut message = d.message.clone();
    for n in d.said() {
        message += &format!("\n{n}");
    }
    if let Some(h) = &d.help {
        message += &format!("\nHelp: {h}");
    }
    let related: Vec<Value> = others
        .iter()
        .map(|l| {
            let s = &sources[l.source];
            let text = if l.text.is_empty() { "see here" } else { &l.text };
            json!({ "location": { "uri": address(s), "range": range(&s.text, l.span) }, "message": text })
        })
        .collect();
    // Here only; the other places have the same.
    let fix = d.correction(sources).and_then(|f| {
        let here = |e: &Edit| {
            e.source == first.source
                && first.span.start <= e.span.start
                && e.span.end <= first.span.end
        };
        let e = f.edits.into_iter().find(here)?;
        let span = if e.text.is_empty() {
            removal(&source.text, e.span)
        } else {
            e.span
        };
        let old = span.of(&source.text);
        Some(json!({ "range": range(&source.text, span), "text": e.text, "old": old }))
    });
    json!({
        "range": range(&source.text, first.span),
        "severity": match d.severity {
            Severity::Error => 1,
            Severity::Warning => 2,
            Severity::Info => 3,
        },
        "code": d.code,
        "codeDescription": { "href": DOCS },
        "source": "ubis",
        "message": message,
        "relatedInformation": related,
        "data": fix,
    })
}
