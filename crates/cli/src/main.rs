//! `ubis`: analyze, compile and optimize CSS from the command line.
//!
//! Exit codes: 0 success, 1 findings that fail the command, 2 usage or I/O.

use clap::{Args, Parser, Subcommand, ValueEnum};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use ubis_analysis::explain::{
    Answer, Applies, Element, Explanation, explain, explain_in, is_state, queried_styles,
};
use ubis_analysis::imports::link;
use ubis_analysis::ir::{Ir, NOT_LOADED, build_for, build_linked};
use ubis_analysis::page::Page;
use ubis_analysis::{Diagnostic, Severity, Source, check};
use ubis_cascade::Tri;
use ubis_cascade::selector::{AttrOp, Simple};
use ubis_compiler::{Artifacts, Compilation, MARKUP, Pruned, compile, relative};
use ubis_optimizer::optimize;
use ubis_project::{Config, Settings, files};
use ubis_syntax::{Environment, LineIndex, Span, parse, selector::parse_list};

type Result<T> = std::result::Result<T, String>;

#[derive(Parser)]
#[command(name = "ubis", version, about = "Analyze, compile and optimize CSS")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create ubis.config.json and a sample recipe
    Init,
    /// Validate .ubis.css files, and markup that uses them, writing nothing
    Check(CheckArgs),
    /// Compile .ubis.css files to CSS, a manifest and typed helpers
    Compile(CompileArgs),
    /// Compile, then again whenever an input changes
    Watch(CompileArgs),
    /// Report on ordinary CSS files; never modifies them
    Analyze {
        /// CSS files or directories, in cascade order
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        #[arg(long, value_enum, default_value_t = Format::Human)]
        format: Format,
        /// Exit with 1 when there are warnings
        #[arg(long)]
        strict: bool,
    },
    /// Apply verified rewrites to one CSS file
    Optimize {
        #[arg(long)]
        input: PathBuf,
        /// Required unless --dry-run; may not be the input file
        #[arg(long)]
        out: Option<PathBuf>,
        /// Report without writing
        #[arg(long)]
        dry_run: bool,
        #[arg(long, value_enum, default_value_t = Format::Human)]
        format: Format,
    },
    /// Show which declaration wins for a property, and why
    Explain(Box<ExplainArgs>),
    /// Language server for editors, on standard input and output
    Lsp,
}

#[derive(Args, Clone)]
struct CompileArgs {
    /// File or directory; defaults to "input" in ubis.config.json
    #[arg(long)]
    input: Vec<PathBuf>,
    #[arg(long)]
    out_dir: Option<PathBuf>,
    /// Prepended to recipe classes: `acme` gives `acme-button`
    #[arg(long)]
    namespace: Option<String>,
    /// Also accept `ubis-*` classes with `data-ubis-*` attributes
    #[arg(long)]
    legacy_attributes: bool,
    /// Emit recipes inside this cascade layer
    #[arg(long)]
    layer: Option<String>,
    /// Leave out recipes and variants that the files under "markup" in
    /// ubis.config.json cannot use
    #[arg(long)]
    prune: bool,
    /// Write recipes to separate files; needs a layer
    #[arg(long)]
    split: bool,
    /// Exit with 1 when there are warnings
    #[arg(long)]
    strict: bool,
    #[arg(long, value_enum, default_value_t = Format::Human)]
    format: Format,
}

#[derive(Args)]
struct CheckArgs {
    #[command(flatten)]
    compile: CompileArgs,
    /// Files or directories whose class strings to check (HTML, JSX, TSX,
    /// JS, TS, Vue, Svelte, Astro)
    #[arg(long, num_args = 1..)]
    markup: Vec<PathBuf>,
    /// All other stylesheets the markup uses. Classes in them are accepted,
    /// and likely misspellings become warnings
    #[arg(long, num_args = 1..)]
    external_css: Vec<PathBuf>,
}

#[derive(Args)]
struct ExplainArgs {
    #[command(flatten)]
    compile: CompileArgs,
    /// Explain a compiled recipe
    #[arg(long, conflicts_with = "css")]
    recipe: Option<String>,
    /// A chosen variant, as axis=value
    #[arg(long, requires = "recipe")]
    variant: Vec<String>,
    /// Explain this slot of the recipe instead of its root
    #[arg(long, requires = "recipe")]
    slot: Option<String>,
    /// Explain an element styled by these CSS files instead
    #[arg(long)]
    css: Vec<PathBuf>,
    #[arg(long, requires = "css")]
    tag: Option<String>,
    #[arg(long, requires = "css")]
    class: Vec<String>,
    /// As name=value
    #[arg(long, requires = "css")]
    attr: Vec<String>,
    /// The element has no other classes and attributes than these
    #[arg(long, requires = "css")]
    exact: bool,
    /// An element around it, as in `div.card[data-state=open]:hover`; the nearest
    /// first. End with `html` if nothing is left out
    #[arg(long, requires = "css")]
    parent: Vec<String>,
    /// Take the element from this HTML file, with everything around and inside
    /// it: a page, or a part with one element around it. All end tags have to
    /// be written
    #[arg(long, requires_all = ["css", "select"], conflicts_with_all = ["tag", "class", "attr", "exact", "parent"])]
    html: Option<PathBuf>,
    /// Which element of the HTML file, as a selector
    #[arg(long, requires = "html")]
    select: Option<String>,
    /// The language that the server or a `<meta>` gives, which counts where no
    /// `lang` is written; empty for none
    #[arg(long, requires = "css")]
    lang: Option<String>,
    /// A state it is in, such as `hover`, or not in, such as `not-checked`.
    /// It is then not hovered, active or focused, unless you say so; `none`
    /// says only that. With --html also for others, as in `#menu:checked`
    #[arg(long)]
    state: Vec<String>,
    /// The window, as in "width: 800px", "prefers-color-scheme: dark" or
    /// "print"
    #[arg(long)]
    media: Vec<String>,
    /// The container that `@container` finds, as in "width: 400px", or with its
    /// name, as in "card width: 400px"; `none` if there is no container. Or a
    /// custom property there, as in "style(--tone: loud)" or
    /// "not style(--tone)"
    #[arg(long)]
    container: Vec<String>,
    /// What the browser supports, as in "display: grid" or "not display: grid";
    /// also which selectors it knows, as in "selector(:open)"; `all` for
    /// whatever is not mentioned
    #[arg(long)]
    supports: Vec<String>,
    #[arg(long)]
    property: String,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    Human,
    Json,
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(2)
        }
    }
}

/// `Ok(false)` means the command ran but its findings fail it.
fn run(command: Command) -> Result<bool> {
    match command {
        Command::Init => init(),
        Command::Check(a) => check_command(&a),
        Command::Compile(a) => compile_once(&a),
        Command::Watch(a) => watch(&a),
        Command::Analyze {
            paths,
            format,
            strict,
        } => analyze(&paths, format, strict),
        Command::Optimize {
            input,
            out,
            dry_run,
            format,
        } => optimize_file(&input, out.as_deref(), dry_run, format),
        Command::Explain(a) => explain_command(&a),
        Command::Lsp => ubis_lsp::run().map(|()| true),
    }
}

fn settings(a: &CompileArgs) -> Result<Settings> {
    let mut c = Config::load(Path::new("ubis.config.json"))?;
    // Options win over the file.
    if !a.input.is_empty() {
        c.input.clone_from(&a.input);
    }
    c.out_dir = a.out_dir.clone().or(c.out_dir);
    c.namespace = a.namespace.clone().or(c.namespace);
    c.layer = a.layer.clone().or(c.layer);
    c.legacy_attributes |= a.legacy_attributes;
    c.split |= a.split;
    c.prune |= a.prune;
    c.strict |= a.strict;
    Settings::resolve(c, Path::new("."), &|_| None)
}

fn check_command(a: &CheckArgs) -> Result<bool> {
    let mut s = settings(&a.compile)?;
    if !a.markup.is_empty() {
        s.markup.clone_from(&a.markup);
    }
    if !a.external_css.is_empty() {
        s.external_css = Some(a.external_css.clone());
    }
    let c = compile(&s.sources, &s.options);
    let mut diagnostics = c.diagnostics.clone();
    let mut sources = s.sources.clone();
    if c.artifacts.is_some() && !s.markup.is_empty() {
        let files = files::read_all(&s.markup, &MARKUP)?;
        diagnostics.extend(s.check_markup(&c, &files)?);
        sources.extend(files);
    }
    report(&diagnostics, &sources, a.compile.format, json!({}));
    Ok(passes(&diagnostics, s.strict))
}

fn passes(d: &[Diagnostic], strict: bool) -> bool {
    let limit = if strict {
        Severity::Warning
    } else {
        Severity::Error
    };
    d.iter().all(|d| d.severity < limit)
}

fn report(d: &[Diagnostic], sources: &[Source], format: Format, extra: Value) {
    match format {
        Format::Human => {
            d.iter().for_each(|d| println!("{}", d.render(sources)));
            let count = |s| d.iter().filter(|d| d.severity == s).count();
            println!(
                "{} file(s): {} error(s), {} warning(s), {} note(s)",
                sources.len(),
                count(Severity::Error),
                count(Severity::Warning),
                count(Severity::Info)
            );
        }
        Format::Json => {
            let mut v = json!({
                "version": 1,
                "diagnostics": d.iter().map(|d| d.to_json(sources)).collect::<Vec<_>>(),
            });
            if let (Value::Object(v), Value::Object(extra)) = (&mut v, extra) {
                v.extend(extra);
            }
            println!("{v:#}");
        }
    }
}

const MANIFEST: &str = "ubis.manifest.json";

fn compile_once(a: &CompileArgs) -> Result<bool> {
    build_output(&settings(a)?, a.format)
}

fn build_output(s: &Settings, format: Format) -> Result<bool> {
    let c = compile(&s.sources, &s.options);
    if let Some(p) = c.pruned.as_ref().filter(|p| !p.unknown.is_empty()) {
        let list = p.unknown.join(", ");
        return Err(format!("`keep` names what does not exist: {list}"));
    }
    let files = c.artifacts.as_ref().map(|out| outputs(s, out));
    // All of them before writing any, so a refusal leaves nothing behind.
    let inputs: HashMap<_, _> = s
        .sources
        .iter()
        .filter_map(|x| Some((files::identity(Path::new(&x.path))?, &x.path)))
        .collect();
    for (name, _) in files.iter().flatten() {
        let out = s.out_dir.join(name);
        if let Some(input) = files::identity(&out).and_then(|i| inputs.get(&i)) {
            return Err(format!(
                "the output {} would overwrite the input {input}; choose another --out-dir",
                files::display(&out),
            ));
        }
    }
    let mut extra = json!({
        "inputs": s.sources.iter().map(|x| &x.path).collect::<Vec<_>>(),
    });
    if let Some(p) = &c.pruned {
        extra["pruned"] = pruned_json(&c, p);
    }
    report(&c.diagnostics, &s.sources, format, extra);
    let Some(files) = files else {
        return Ok(false);
    };
    if !passes(&c.diagnostics, s.strict) {
        return Ok(false); // a failing build leaves the last good output
    }
    let old = files::read(&s.out_dir.join(MANIFEST)).unwrap_or_default();
    for (name, text) in &files {
        files::write(&s.out_dir.join(name), text)?;
    }
    let new: HashSet<&str> = files.iter().map(|f| f.0.as_str()).collect();
    for name in recipe_files(&old) {
        if !new.contains(name.as_str()) {
            // Written by an earlier build; it may be gone already.
            let _ = std::fs::remove_file(s.out_dir.join(name));
        }
    }
    if format == Format::Human {
        if let Some(p) = &c.pruned {
            print_pruned(&c, p);
        }
        println!("wrote {}", files::display(&s.out_dir.join("ubis.css")));
        let split = files.iter().filter(|f| f.0.starts_with("recipes/"));
        match split.filter(|f| f.0.ends_with(".css")).count() {
            0 => {}
            n => println!(
                "wrote {n} file(s) in {}",
                files::display(&s.out_dir.join("recipes"))
            ),
        }
    }
    Ok(true)
}

/// Everything to write, as path in the output directory and contents.
fn outputs(s: &Settings, out: &Artifacts) -> Vec<(String, String)> {
    let mut files = Vec::new();
    for sheet in &out.sheets {
        let path = Path::new(&sheet.path);
        let dir = s.out_dir.join(path.parent().unwrap_or(Path::new("")));
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let used = sheet.sources.iter().map(|i| &s.sources[*i]);
        let map = json!({
            "version": 3,
            "file": name,
            "sources": used.clone()
                .map(|x| relative(Path::new(&x.path), &dir)).collect::<Vec<_>>(),
            "sourcesContent": used.map(|x| &x.text).collect::<Vec<_>>(),
            "names": [],
            "mappings": sheet.mappings,
        });
        files.push((format!("{}.map", sheet.path), map.to_string()));
        let css = format!("{}/*# sourceMappingURL={name}.map */\n", sheet.css);
        files.push((sheet.path.clone(), css));
    }
    files.extend(out.modules.iter().cloned());
    files.push(("recipes.js".into(), out.helper_js.clone()));
    files.push(("recipes.d.ts".into(), out.helper_dts.clone()));
    let mut manifest = out.manifest.clone();
    let names = files.iter().map(|f| &f.0);
    let split: Vec<_> = names.filter(|n| n.starts_with("recipes/")).collect();
    if !split.is_empty() {
        manifest["files"] = json!(split);
    }
    files.push((MANIFEST.into(), format!("{manifest:#}\n")));
    files
}

/// The files in `recipes/` that a manifest says were written along with it.
fn recipe_files(manifest: &str) -> Vec<String> {
    let v: Value = serde_json::from_str(manifest).unwrap_or_default();
    let ours = |f: &&str| {
        let name = f.strip_prefix("recipes/").unwrap_or("/");
        let stem = [".css.map", ".css", ".js"]
            .iter()
            .find_map(|e| name.strip_suffix(e));
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        stem.is_some_and(|s| !s.is_empty() && s.chars().all(plain))
    };
    let list = v["files"].as_array().into_iter().flatten();
    list.filter_map(Value::as_str)
        .filter(ours)
        .map(str::to_string)
        .collect()
}

fn pruned_json(c: &Compilation, p: &Pruned) -> Value {
    let name = |r: usize| &c.model.recipes[r].name;
    json!({
        "recipes": p.recipes.iter().map(|r| name(*r)).collect::<Vec<_>>(),
        "variants": p.values.iter()
            .map(|(r, axis, value)| json!({ "recipe": name(*r), "axis": axis, "value": value }))
            .collect::<Vec<_>>(),
        "kept": p.kept.iter().map(|k| json!({
            "recipe": k.recipe.map(name), "axis": k.axis,
            "file": k.path, "line": k.line, "reason": k.why,
        })).collect::<Vec<_>>(),
    })
}

fn print_pruned(c: &Compilation, p: &Pruned) {
    let name = |r: usize| &c.model.recipes[r].name;
    println!(
        "left out {} unused recipe(s) and {} unused variant(s)",
        p.recipes.len(),
        p.values.len()
    );
    for r in &p.recipes {
        println!("  {}", name(*r));
    }
    for (r, axis, value) in &p.values {
        println!("  {} {axis}:{value}", name(*r));
    }
    for k in &p.kept {
        let what = match (k.recipe, &k.axis) {
            (Some(r), Some(a)) => format!("the values of `{a}` in `{}`", name(r)),
            (Some(r), None) => format!("all variants of `{}`", name(r)),
            _ => "everything".into(),
        };
        println!("kept {what}: {}:{} {}", k.path, k.line, k.why);
    }
}

fn watch(a: &CompileArgs) -> Result<bool> {
    let mut last: Option<Settings> = None;
    // The current error, and how often in a row it was seen.
    let mut problem = (String::new(), 0u32);
    loop {
        let start = std::time::Instant::now();
        // Everything the output depends on. Contents rather than timestamps:
        // correct on every file system, and stylesheets are small.
        match settings(a) {
            Ok(now) => {
                problem.1 = 0;
                if last.as_ref() != Some(&now) {
                    if let Err(e) = build_output(&now, a.format) {
                        eprintln!("error: {e}");
                    }
                    last = Some(now);
                }
            }
            Err(e) if last.is_none() => return Err(e),
            Err(e) => {
                // Once may be a file being replaced; say it at the second.
                if problem.0 != e {
                    problem = (e, 0);
                }
                problem.1 = problem.1.saturating_add(1);
                if problem.1 == 2 {
                    eprintln!("error: {}", problem.0);
                }
            }
        }
        // In a large project reading it all takes a while; leave time for others.
        let pause = std::time::Duration::from_millis(150);
        std::thread::sleep(pause.max(start.elapsed() * 5));
    }
}

fn analyze(paths: &[PathBuf], format: Format, strict: bool) -> Result<bool> {
    let sources = files::read_all(paths, &[".css"])?;
    if sources.is_empty() {
        return Err("no .css files found".into());
    }
    let r = check::analyze(&sources);
    let place = |source: usize, span: Span| {
        let s = &sources[source];
        let (line, column) = LineIndex::new(&s.text).locate(&s.text, span.start);
        (s.path.clone(), line, column)
    };
    let extra = json!({
        "files": sources.iter().map(|s| &s.path).collect::<Vec<_>>(),
        "rules": r.ir.rules.len(),
        "declarations": r.ir.decls.len(),
        "orderDependentRulePairs": {
            "proven": r.order.proven,
            "possible": r.order.possible,
            "truncated": r.order.truncated,
        },
        "notModeled": r.ir.unmodeled.iter().map(|u| {
            let (file, line, column) = place(u.source, u.span);
            json!({ "file": file, "line": line, "column": column, "reason": u.reason })
        }).collect::<Vec<_>>(),
    });
    report(&r.diagnostics, &sources, format, extra);
    if format == Format::Human {
        println!(
            "{} rules, {} declarations",
            r.ir.rules.len(),
            r.ir.decls.len()
        );
        println!(
            "{}{} rule pairs could swap winners if reordered ({} more possible)",
            if r.order.truncated { "at least " } else { "" },
            r.order.proven,
            r.order.possible
        );
        if !r.ir.unmodeled.is_empty() {
            println!(
                "{} construct(s) outside the model; see --format json",
                r.ir.unmodeled.len()
            );
        }
    }
    Ok(passes(&r.diagnostics, strict))
}

fn optimize_file(input: &Path, out: Option<&Path>, dry_run: bool, format: Format) -> Result<bool> {
    let src = files::read(input)?;
    let o = optimize(&src);
    let lines = LineIndex::new(&src);
    let line = |s: Span| lines.locate(&src, s.start).0;
    if format == Format::Json {
        let v = json!({
            "version": 1,
            "mode": "safe",
            "input": files::display(input),
            "bytesBefore": src.len(),
            "bytesAfter": o.css.len(),
            "verified": o.rejected.is_none(),
            "rewrites": o.records.iter().map(|r| json!({
                "rule": r.rule.id(),
                "justification": r.rule.justification(),
                "line": line(r.span),
                "start": r.span.start,
                "end": r.span.end,
                "text": r.span.of(&src),
                "becauseOfLine": r.because_of.map(line),
            })).collect::<Vec<_>>(),
            "skipped": o.skipped.iter().map(|s| json!({
                "line": line(s.span), "reason": s.reason, "wholeFile": s.whole_file,
            })).collect::<Vec<_>>(),
        });
        println!("{v:#}");
    } else {
        for r in &o.records {
            println!(
                "{} {}:{}{}\n  {}",
                r.rule.id(),
                files::display(input),
                line(r.span),
                r.because_of
                    .map(|b| format!(" (see line {})", line(b)))
                    .unwrap_or_default(),
                r.rule.justification()
            );
        }
        for s in o.skipped.iter().filter(|s| s.whole_file) {
            println!("{}:{}: {}", files::display(input), line(s.span), s.reason);
        }
        println!(
            "{} rewrite(s), {} rule(s) kept as written, {} -> {} bytes",
            o.records.len(),
            o.skipped.iter().filter(|s| !s.whole_file).count(),
            src.len(),
            o.css.len()
        );
    }
    if let Some(r) = o.rejected {
        return Err(format!(
            "the verifier rejected the result ({r}); this is a bug in ubis"
        ));
    }
    if dry_run {
        return Ok(true);
    }
    let out = out.ok_or("pass --out FILE, or --dry-run to only report")?;
    if files::same(input, out) {
        return Err("--out is the input file; write to another file".into());
    }
    files::write(out, &o.css)?;
    Ok(true)
}

fn explain_command(a: &ExplainArgs) -> Result<bool> {
    let property = if a.property.starts_with("--") {
        a.property.clone()
    } else {
        a.property.to_ascii_lowercase()
    };
    let pair = |s: &String| {
        s.split_once('=')
            .map(|(n, v)| (n.to_string(), v.to_string()))
            .ok_or(format!("expected name=value, got `{s}`"))
    };

    let mut window = Environment::default();
    for m in &a.media {
        window.add(m)?;
    }
    for c in &a.container {
        window.add_container(c)?;
    }
    for s in &a.supports {
        window.add_supports(s)?;
    }
    let quiet = !a.state.is_empty();
    // `#menu:checked` is about another element, `:checked` about this one.
    let (others, own): (Vec<&String>, Vec<&String>) = a.state.iter().partition(|s| {
        a.html.is_some() && s.trim_start_matches(':').contains([':', '.', '#', '['])
    });
    let states = own
        .iter()
        .filter(|s| **s != "none")
        .map(|s| {
            let s = s.trim_start_matches(':').to_ascii_lowercase();
            let (name, on) = s
                .strip_prefix("not-")
                .map_or((&s[..], true), |n| (n, false));
            is_state(name)
                .then(|| (name.to_string(), on))
                .ok_or(format!("`{name}` is not a state that can be given"))
        })
        .collect::<Result<Vec<_>>>()?;

    if let Some(name) = &a.recipe {
        let s = settings(&a.compile)?;
        let c = compile(&s.sources, &s.options);
        if c.artifacts.is_none() {
            report(&c.diagnostics, &s.sources, a.compile.format, json!({}));
            return Ok(false);
        }
        let index = c
            .model
            .recipe(name)
            .ok_or(format!("there is no recipe named `{name}`"))?;
        let mut members = c.model.closure(index);
        let mut element = Element {
            states,
            quiet,
            ..Element::default()
        };
        // The recipe that owns the slot; only its modifiers affect the slot.
        let owner = match &a.slot {
            Some(slot) => {
                let has = |m: &usize| c.model.recipes[*m].slots.iter().any(|s| s.name == *slot);
                let owner = members.iter().copied().rfind(has);
                Some(owner.ok_or(format!("`{name}` has no slot `{slot}`"))?)
            }
            None => None,
        };
        for (i, r) in c.model.recipes.iter().enumerate() {
            // A slot and its root are always different elements.
            for slot in &r.slots {
                if owner == Some(i) && a.slot.as_ref() == Some(&slot.name) {
                    element.classes.push(c.names.slot_class(r, slot));
                } else {
                    element.absent_classes.extend(c.names.slot_classes(r, slot));
                }
            }
            if owner.is_none() && members.contains(&i) {
                element.classes.push(c.names.class(r));
            } else {
                element.absent_classes.extend(c.names.classes(r));
            }
        }
        let chosen = a.variant.iter().map(pair).collect::<Result<Vec<_>>>()?;
        let axes = c.model.all_axes(index);
        for (axis, value) in &chosen {
            let known = axes.iter().find(|x| x.name == *axis);
            if !known.is_some_and(|x| x.values.contains(value)) {
                return Err(format!("`{name}` has no variant {axis}={value}"));
            }
            let modifier = c
                .names
                .modifier(&c.model, owner.unwrap_or(index), axis, value);
            element.classes.push(modifier);
        }
        if let Some(owner) = owner {
            members = vec![owner];
        }
        for &m in &members {
            for axis in &c.model.recipes[m].axes {
                element.absent.extend(c.names.attribute(&axis.name));
                for v in &axis.values {
                    let others = c.names.modifiers(m, &axis.name, v);
                    let is_chosen = |o: &String| element.classes.contains(o);
                    if !others.iter().any(is_chosen) {
                        element.unselected.extend(others);
                    }
                }
            }
        }
        let css = if owner.is_some() {
            // Same declarations in the same order, with conditions that this
            // one element can meet.
            let mut flat = s.options.clone();
            flat.flat_slots = true;
            compile(&s.sources, &flat).css
        } else {
            c.css.clone()
        };
        let ir = build_for(&[(&css, &parse(&css))], &window);
        let e = explain(&ir, &element, &property);
        print_explanation(&e, &c.ir, &property, a.compile.format, false, |d| {
            origin(&c, &s.sources, &c.css, d)
        });
        return Ok(true);
    }

    if a.css.is_empty() {
        return Err("pass --recipe NAME, or --css FILE with --tag, --class or --attr".into());
    }
    let mut linked = link(files::read_all(&a.css, &[".css"])?, &files::imported);
    let named: Vec<String> = a.css.iter().map(|p| files::display(p)).collect();
    linked.only_imported(&|path| !named.iter().any(|n| n == path));
    let mut ir = build_linked(&linked, &window);
    let mut page = if let (Some(path), Some(selector)) = (&a.html, &a.select) {
        let html = files::read(path)?;
        let mut page = Page::read(&html).map_err(|e| format!("{}: {e}", path.display()))?;
        page.select(selector)?;
        for o in others {
            page.state(o)?;
        }
        let element = page.subject();
        element.states.extend(states);
        element.quiet = quiet;
        page
    } else {
        Page::from(&described_element(a, states, quiet, &pair)?)
    };
    if let Some(lang) = &a.lang {
        page.speak(lang);
    }
    let styles = queried_styles(&ir, &page);
    if !styles.is_empty() {
        for (name, value, on) in &styles {
            window.add_style(name, value.as_deref(), *on);
        }
        ir = build_linked(&linked, &window);
    }
    let e = explain_in(&ir, page, &property);
    let lines: Vec<_> = linked
        .sources
        .iter()
        .map(|s| LineIndex::new(&s.text))
        .collect();
    print_explanation(&e, &ir, &property, a.compile.format, true, |d| {
        let d = &ir.decls[d];
        let source = ir.rule_of(d).source;
        let s = &linked.sources[source];
        let line = lines[source].locate(&s.text, d.span.start).0;
        format!("{}:{line}", s.path)
    });
    Ok(true)
}

/// The element that the options describe without a page.
fn described_element(
    a: &ExplainArgs,
    states: Vec<(String, bool)>,
    quiet: bool,
    pair: &dyn Fn(&String) -> Result<(String, String)>,
) -> Result<Element> {
    Ok(Element {
        tag: a.tag.clone(),
        classes: a.class.clone(),
        attrs: a.attr.iter().map(pair).collect::<Result<_>>()?,
        closed: true,
        exact: a.exact,
        parents: a
            .parent
            .iter()
            .map(|p| described(p, a.exact))
            .collect::<Result<_>>()?,
        states,
        quiet,
        ..Element::default()
    })
}

/// `div.card#main[data-state=open]` as an element.
fn described(text: &str, exact: bool) -> Result<Element> {
    let err = || format!("expected an element such as `div.card[data-state=open]`, got `{text}`");
    let list = parse_list(text, None).map_err(|_| err())?;
    let [one] = &list[..] else {
        return Err(err());
    };
    if !one.rest.is_empty() || one.pseudo_element.is_some() {
        return Err(err());
    }
    let mut e = Element {
        exact,
        ..Element::default()
    };
    for s in &one.first {
        match s {
            Simple::Type(t) => e.tag = Some(t.clone()),
            Simple::Class(c) => e.classes.push(c.clone()),
            Simple::Id(i) => e.attrs.push(("id".into(), i.clone())),
            Simple::Attr {
                name,
                op: AttrOp::Equals | AttrOp::Exists,
                value,
                ..
            } => e.attrs.push((name.clone(), value.clone())),
            Simple::PseudoClass(p) if is_state(p) => e.states.push((p.clone(), true)),
            _ => return Err(err()),
        }
    }
    Ok(e)
}

/// Source position of a declaration in compiled output.
fn origin(c: &Compilation, sources: &[Source], css: &str, decl: usize) -> String {
    let span = c.ir.decls[decl].span;
    match c.origins.get(&span.start) {
        Some(o) => {
            let s = &sources[o.source];
            format!(
                "{}:{}",
                s.path,
                LineIndex::new(&s.text).locate(&s.text, o.span.start).0
            )
        }
        None => format!("ubis.css:{}", LineIndex::new(css).locate(css, span.start).0),
    }
}

fn print_explanation(
    e: &Explanation,
    ir: &Ir,
    property: &str,
    format: Format,
    whole: bool,
    place: impl Fn(usize) -> String,
) {
    let mut rows = Vec::new();
    for (i, c) in e.candidates.iter().enumerate() {
        let d = &ir.decls[c.decl];
        let r = ir.rule_of(d);
        let role = match c.applies {
            Applies::Never => "cannot apply",
            _ if c.undecided => "undecided",
            _ if Some(i) == e.default_winner => "wins",
            _ if e.default_winner.is_none_or(|w| i < w) => "wins when it applies",
            _ => "overridden",
        };
        let because = match (c.applies, c.loses_by) {
            (Applies::Never, _) => c.never.to_string(),
            _ if c.undecided => {
                "it depends on layer order, on which `@scope` is nearer, or on a selector that is not modeled"
                    .to_string()
            }
            (Applies::Sometimes, _) if c.doubt.is_some() => format!(
                "browsers that do not know `{0}` drop the rule; if yours does, add --supports \"selector({0})\"",
                c.doubt.as_deref().unwrap_or("")
            ),
            (_, Some(by)) => format!("ranks below the one above by {}", by.as_str()),
            _ => String::new(),
        };
        rows.push(json!({
            "role": role,
            "property": d.name,
            "value": d.value,
            "important": d.important,
            "selector": r.text,
            "specificity": c.precedence.specificity.map(|s| s.to_string()),
            "conditions": r.conditions.iter().map(|c| &c.text).collect::<Vec<_>>(),
            "source": place(c.decl),
            "because": because,
            "certainWrite": c.writes == Tri::Yes,
        }));
    }
    let imports = ir
        .unmodeled
        .iter()
        .filter(|u| u.reason == NOT_LOADED)
        .count();
    let unread = |d: usize| format!("{}: {}", place(d), ir.rule_of(&ir.decls[d]).text);
    if format == Format::Json {
        let v = json!({
            "version": 1, "property": property, "answer": e.answer().as_str(), "candidates": rows,
            "incomplete": e.incomplete, "importsNotLoaded": imports, "notRead": e.unread.iter().map(|d| unread(*d)).collect::<Vec<_>>(),
            "rulesForOtherClasses": e.left_out,
        });
        println!("{v:#}");
        return;
    }
    let text = |v: &Value| v.as_str().unwrap_or("?").to_string();
    for r in &rows {
        println!(
            "{:<21} {}: {}{}",
            text(&r["role"]),
            text(&r["property"]),
            text(&r["value"]),
            if r["important"] == true {
                " !important"
            } else {
                ""
            }
        );
        println!("    {}  {}", text(&r["selector"]), text(&r["specificity"]));
        for c in r["conditions"].as_array().into_iter().flatten() {
            println!("    under {}", text(c));
        }
        println!("    {}", text(&r["source"]));
        if !text(&r["because"]).is_empty() {
            println!("    {}", text(&r["because"]));
        }
        if r["certainWrite"] == false {
            println!("    may not touch `{property}`, depending on writing mode and direction");
        }
    }
    for d in &e.unread {
        println!("selector not understood, may matter: {}", unread(*d));
    }
    let otherwise = "it is inherited, or the browser's default";
    match e.answer() {
        Answer::Unset => {
            println!("nothing in the analyzed CSS sets `{property}` here: {otherwise}")
        }
        Answer::Depends if e.default_winner.is_none() => {
            println!("if none of these applies, nothing sets `{property}`: {otherwise}");
        }
        Answer::Undecided => {
            println!("part of this is outside the model, so another one may win");
        }
        _ => {}
    }
    if e.left_out > 0 {
        println!(
            "not shown: {} rule(s) that need a class or ID you did not give; add it to see them",
            e.left_out
        );
    }
    if imports > 0 {
        println!(
            "{imports} @import(s) not loaded: a web address, or no such file. Pass a copy with --css, before this one"
        );
    }
    if matches!(e.answer(), Answer::Depends | Answer::Undecided) {
        let more = if whole {
            "--html (or --exact and --parent), --state, --media"
        } else {
            "--state, --media"
        };
        println!("{more}, --container and --supports say more and can rule out more");
    }
    println!("inline styles, scripts and other stylesheets are not considered");
}

fn init() -> Result<bool> {
    let files = [
        (
            "ubis.config.json",
            "{\n  \"input\": [\"styles\"],\n  \"outDir\": \"generated\"\n}\n",
        ),
        ("styles/button.ubis.css", include_str!("sample.ubis.css")),
    ];
    if let Some((f, _)) = files.iter().find(|(f, _)| Path::new(f).exists()) {
        return Err(format!("{f} already exists; nothing was written"));
    }
    for (path, text) in files {
        files::write(Path::new(path), text)?;
        println!("wrote {path}");
    }
    println!("next: ubis compile");
    Ok(true)
}
