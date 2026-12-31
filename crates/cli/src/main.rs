//! `ubis`: analyze, compile and optimize CSS from the command line.
//!
//! Exit codes: 0 success, 1 findings that fail the command, 2 usage or I/O.

/// `println!`, unless nobody reads it any more, as after `ubis check | head`.
macro_rules! say {
    () => { $crate::write_out(format_args!("\n")) };
    ($($t:tt)*) => { $crate::write_out(format_args!("{}\n", format_args!($($t)*))) };
}
macro_rules! write_out {
    ($($t:tt)*) => { $crate::write_out(format_args!($($t)*)) };
}

mod doctor;
mod fix;
mod impact;
mod mcp;
mod rename;
mod report;
mod verify;

use clap::{Args, Parser, Subcommand, ValueEnum};
use report::{Format, report};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use ubis_analysis::explain::{
    Answer, Element, Explanation, explain, explain_in, is_state, queried_styles,
};
use ubis_analysis::imports::{Linked, link};
use ubis_analysis::ir::{Ir, build_for, build_linked};
use ubis_analysis::page::Page;
use ubis_analysis::value::trace;
use ubis_analysis::{Browsers, Diagnostic, Severity, Source, check};
use ubis_cascade::selector::{AttrOp, Simple};
use ubis_compiler::{Artifacts, Compilation, MARKUP, Pruned, compile, relative};
use ubis_optimizer::optimize;
use ubis_project::known::Known;
use ubis_project::origins::Origins;
use ubis_project::{Config, Settings, discover, files, modules, page, site};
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
    /// Check a project, writing nothing: its CSS, styles in components, and the
    /// classes in markup
    Check(CheckArgs),
    /// Correct what `check` finds, where that is proven to change nothing, and
    /// list what else could be corrected
    Fix(fix::FixArgs),
    /// Give a class, an ID, a custom property or an animation another name, in
    /// styles, markup and scripts
    Rename(rename::RenameArgs),
    /// Show what a class, a custom property, a file or a change reaches
    Impact(impact::ImpactArgs),
    /// Prove that a changed stylesheet gives every element the same styles, or
    /// say what may be different
    Verify(verify::VerifyArgs),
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
        #[arg(long, value_enum, default_value_t = Output::Human)]
        format: Output,
    },
    /// Show which declaration wins for a property, and why
    Explain(Box<ExplainArgs>),
    /// Say what of this project can be read, what cannot, and what would help
    Doctor(doctor::DoctorArgs),
    /// Tools for AI agents, by the Model Context Protocol on standard input and
    /// output. They write nothing
    Mcp,
    /// Language server for editors, on standard input and output
    Lsp,
}

#[derive(Args, Clone)]
struct CompileArgs {
    #[command(flatten)]
    build: BuildArgs,
    #[arg(long, value_enum, default_value_t = Format::Human)]
    format: Format,
}

#[derive(Args, Clone)]
struct BuildArgs {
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
}

#[derive(Args)]
struct CheckArgs {
    /// Files or directories. Without any: the "input" of ubis.config.json, or
    /// everything here if there is none
    #[arg(conflicts_with_all = ["input", "markup", "external_css"])]
    paths: Vec<PathBuf>,
    /// Print notes too, and not only how many there are
    #[arg(long)]
    notes: bool,
    /// Only findings that are not in this file
    #[arg(long, value_name = "FILE")]
    baseline: Option<PathBuf>,
    /// Write all present findings to the file of --baseline
    #[arg(long, requires = "baseline")]
    update_baseline: bool,
    /// Only findings that were not there where this branch, tag or commit and
    /// the present one part
    #[arg(long, value_name = "COMMIT", conflicts_with_all = ["baseline", "input", "markup", "external_css"])]
    since: Option<String>,
    /// Report also what one of these does not have: chromium, firefox, webkit
    #[arg(long, value_name = "NAMES", value_delimiter = ',', conflicts_with_all = ["input", "markup", "external_css"])]
    browsers: Vec<String>,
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
    build: BuildArgs,
    #[arg(long, value_enum, default_value_t = Style::Human)]
    format: Style,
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
    /// be written. Without --css, its own stylesheets count
    #[arg(long, requires = "select", conflicts_with_all = ["recipe", "tag", "class", "attr", "exact", "parent"])]
    html: Option<PathBuf>,
    /// Which element of the HTML file, as a selector
    #[arg(long, requires = "html")]
    select: Option<String>,
    /// The language that the server or a `<meta>` gives, which counts where no
    /// `lang` is written; empty for none
    #[arg(long, conflicts_with = "recipe")]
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
    /// Also a custom one, as in `--property --tone`
    #[arg(long, allow_hyphen_values = true)]
    property: String,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Style {
    #[value(alias = "text")]
    Human,
    Json,
    Markdown,
}

/// Of answers that are not a list of findings.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Output {
    #[value(alias = "text")]
    Human,
    Json,
}

fn write_out(text: std::fmt::Arguments) {
    use std::io::Write;
    if let Err(e) = std::io::stdout().write_fmt(text) {
        if e.kind() != std::io::ErrorKind::BrokenPipe {
            eprintln!("error: standard output: {e}");
        }
        // Not success, as nobody has seen all of it.
        std::process::exit(2);
    }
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
        Command::Fix(a) => fix::run(&a),
        Command::Rename(a) => rename::run(&a),
        Command::Doctor(a) => doctor::run(&a),
        Command::Mcp => mcp::run(),
        Command::Impact(a) => impact::run(&a),
        Command::Verify(a) => verify::run(&a),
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

/// What is at these paths or, without any, here.
fn everything(paths: &[PathBuf], config: &Config) -> Result<discover::Found> {
    let here = [PathBuf::from(".")];
    let paths = if paths.is_empty() { &here[..] } else { paths };
    discover::discover(paths, written(config).as_slice())
}

/// What an earlier build wrote says nothing new.
fn written(config: &Config) -> Option<PathBuf> {
    let out = config.out_dir.clone().unwrap_or_else(|| "generated".into());
    out.join(MANIFEST).exists().then_some(out)
}

/// Any project, with or without recipes.
fn check_site(a: &CheckArgs, config: Config) -> Result<bool> {
    let found = everything(&a.paths, &config)?;
    let config = config.naming(&a.paths);
    let mut site = site::check(found, &config)?;
    if site.stylesheets + site.markup == 0 {
        return Err("found no CSS and no markup to check".into());
    }
    let Some(known) = compared(a, &config, &mut site.diagnostics, &site.sources)? else {
        return Ok(true);
    };
    Origins::new(&site.sources).add(&mut site.diagnostics);
    let format = a.compile.format;
    if format == Format::Human {
        report::site(&site, a.notes);
        print_known(known);
    } else {
        let extra = json!({
            "known": known,
            "stylesheets": site.stylesheets,
            "markup": site.markup,
            "skipped": site.skipped,
        });
        report(
            &site.diagnostics,
            site.ignored,
            &site.sources,
            format,
            extra,
        );
    }
    Ok(passes(&site.diagnostics, config.strict))
}

/// Leaves out what `--baseline` or `--since` know, and says in how many places
/// that is. `None` if the present ones were written to the file instead.
fn compared(
    a: &CheckArgs,
    config: &Config,
    found: &mut Vec<Diagnostic>,
    sources: &[Source],
) -> Result<Option<usize>> {
    let known = if let Some(path) = &a.baseline {
        if a.update_baseline {
            let known = Known::new(found, sources);
            files::write(path, &format!("{:#}\n", known.to_json()))?;
            let name = files::display(path);
            eprintln!("wrote {} finding(s) to {name}", known.len());
            return Ok(None);
        }
        let name = files::display(path);
        let text = files::read(path)
            .map_err(|e| format!("{e}\nwrite it first, with --update-baseline"))?;
        Known::from_json(&text).map_err(|e| format!("{name}: {e}"))?
    } else if let Some(commit) = &a.since {
        let here = [PathBuf::from(".")];
        let paths = if a.paths.is_empty() {
            &here[..]
        } else {
            &a.paths
        };
        Known::since(commit, paths, written(config).as_slice(), config)?
    } else {
        return Ok(Some(0));
    };
    Ok(Some(known.leave_out(found, sources)))
}

fn print_known(n: usize) {
    if n > 0 {
        say!("not shown: {n} known finding(s)");
    }
}

fn settings(a: &BuildArgs) -> Result<Settings> {
    Settings::resolve(configured(a)?, Path::new("."), &|_| None)
}

/// The configuration, with what the options say.
fn configured(a: &BuildArgs) -> Result<Config> {
    let mut c = Config::load(Path::new(CONFIG))?;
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
    Ok(c)
}

fn check_command(a: &CheckArgs) -> Result<bool> {
    let mut config = configured(&a.compile.build)?;
    let recipes = !config.input.is_empty() || !a.markup.is_empty() || !a.external_css.is_empty();
    if !a.browsers.is_empty() {
        config.browsers = Browsers::default();
        for name in &a.browsers {
            config.browsers.add(name)?;
        }
    }
    if !a.paths.is_empty() || !recipes || a.since.is_some() || !a.browsers.is_empty() {
        return check_site(a, config);
    }
    let mut s = Settings::resolve(config, Path::new("."), &|_| None)?;
    if !a.markup.is_empty() {
        s.markup.clone_from(&a.markup);
    }
    if !a.external_css.is_empty() {
        s.external_css = Some(a.external_css.clone());
    }
    let c = compile(&s.sources, &s.options);
    let mut diagnostics = c.diagnostics.clone();
    let mut sources = s.sources.clone();
    let mut ignored = c.ignored;
    if c.artifacts.is_some() && !s.markup.is_empty() {
        let files = files::read_all(&s.markup, &MARKUP)?;
        let (more, n) = s.check_markup(&c, &files)?;
        diagnostics.extend(more);
        ignored += n;
        sources.extend(files);
    }
    let config = Config::default();
    let Some(known) = compared(a, &config, &mut diagnostics, &sources)? else {
        return Ok(true);
    };
    Origins::new(&sources).add(&mut diagnostics);
    let format = a.compile.format;
    let extra = json!({ "known": known });
    report(&diagnostics, ignored, &sources, format, extra);
    if format == Format::Human {
        print_known(known);
    }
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

const CONFIG: &str = "ubis.config.json";
const MANIFEST: &str = "ubis.manifest.json";

fn compile_once(a: &CompileArgs) -> Result<bool> {
    build_output(&settings(&a.build)?, a.format)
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
    report(&c.diagnostics, c.ignored, &s.sources, format, extra);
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
        say!("wrote {}", files::display(&s.out_dir.join("ubis.css")));
        let split = files.iter().filter(|f| f.0.starts_with("recipes/"));
        match split.filter(|f| f.0.ends_with(".css")).count() {
            0 => {}
            n => say!(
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
    say!(
        "left out {} unused recipe(s) and {} unused variant(s)",
        p.recipes.len(),
        p.values.len()
    );
    for r in &p.recipes {
        say!("  {}", name(*r));
    }
    for (r, axis, value) in &p.values {
        say!("  {} {axis}:{value}", name(*r));
    }
    for k in &p.kept {
        let what = match (k.recipe, &k.axis) {
            (Some(r), Some(a)) => format!("the values of `{a}` in `{}`", name(r)),
            (Some(r), None) => format!("all variants of `{}`", name(r)),
            _ => "everything".into(),
        };
        say!("kept {what}: {}:{} {}", k.path, k.line, k.why);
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
        match settings(&a.build) {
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

/// Stylesheets, and what they import from local files.
fn with_imports(paths: &[PathBuf]) -> Result<Linked> {
    let mut linked = link(files::read_all(paths, &[".css"])?, &files::imported);
    let named: Vec<String> = paths.iter().map(|p| files::display(p)).collect();
    linked.only_imported(&|path| !named.iter().any(|n| n == path));
    Ok(linked)
}

fn analyze(paths: &[PathBuf], format: Format, strict: bool) -> Result<bool> {
    let linked = with_imports(paths)?;
    let sources = &linked.sources;
    if sources.is_empty() {
        return Err("no .css files found".into());
    }
    let levels = Config::load(Path::new(CONFIG))?.severity;
    let mut r = check::analyze_linked(&linked, &levels, modules::composed(&linked));
    Origins::new(sources).add(&mut r.diagnostics);
    let order = check::order_dependence(&r.ir);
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
            "proven": order.proven,
            "possible": order.possible,
            "truncated": order.truncated,
        },
        "notModeled": r.ir.unmodeled.iter().map(|u| {
            let (file, line, column) = place(u.source, u.span);
            json!({ "file": file, "line": line, "column": column, "reason": u.reason })
        }).collect::<Vec<_>>(),
    });
    report(&r.diagnostics, r.ignored, sources, format, extra);
    if format == Format::Human {
        say!(
            "{} rules, {} declarations",
            r.ir.rules.len(),
            r.ir.decls.len()
        );
        say!(
            "{}{} rule pairs could swap winners if reordered ({} more possible)",
            if order.truncated { "at least " } else { "" },
            order.proven,
            order.possible
        );
        if !r.ir.unmodeled.is_empty() {
            say!(
                "{} construct(s) outside the model; see --format json",
                r.ir.unmodeled.len()
            );
        }
    }
    Ok(passes(&r.diagnostics, strict))
}

fn optimize_file(input: &Path, out: Option<&Path>, dry_run: bool, format: Output) -> Result<bool> {
    let src = files::read(input)?;
    let o = optimize(&src);
    let lines = LineIndex::new(&src);
    let line = |s: Span| lines.locate(&src, s.start).0;
    if format == Output::Json {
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
        say!("{v:#}");
    } else {
        for r in &o.records {
            say!(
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
            say!("{}:{}: {}", files::display(input), line(s.span), s.reason);
        }
        say!(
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
        let s = settings(&a.build)?;
        let c = compile(&s.sources, &s.options);
        if c.artifacts.is_none() {
            let format = match a.format {
                Style::Json => Format::Json,
                _ => Format::Human,
            };
            report(&c.diagnostics, c.ignored, &s.sources, format, json!({}));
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
            // Conditions that this one element can meet.
            let mut flat = s.options.clone();
            flat.flat_slots = true;
            compile(&s.sources, &flat).css
        } else {
            c.css.clone()
        };
        let ir = build_for(&[(&css, &parse(&css))], &window);
        let mut e = explain(&ir, &element, &property);
        if owner.is_some() {
            // What is shown is the rule in the output.
            let decls = c.ir.decls.iter().enumerate();
            let same: Vec<usize> = decls
                .filter(|(_, d)| !c.extra.contains(&d.span.start))
                .map(|(i, _)| i)
                .collect();
            e.candidates.iter_mut().for_each(|x| x.decl = same[x.decl]);
            e.unread.iter_mut().for_each(|d| *d = same[*d]);
        }
        print_explanation(&e, &c.ir, &property, a.format, None, |d| {
            origin(&c, &s.sources, &c.css, d)
        });
        return Ok(true);
    }

    if a.css.is_empty() && a.html.is_none() {
        return Err(
            "pass --html FILE and --select, or --css FILE with --tag, --class or --attr, \
             or --recipe NAME"
                .into(),
        );
    }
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
    let html = a.html.as_deref().map(files::display).unwrap_or_default();
    let linked = if a.css.is_empty() {
        let roots = a.html.as_deref().map(page::roots).unwrap_or_default();
        page::styles(&page, &html, &roots)
    } else {
        with_imports(&a.css)?
    };
    let mut ir = build_linked(&linked, &window);
    let styles = queried_styles(&ir, &page);
    if !styles.is_empty() {
        for (name, value, on) in &styles {
            window.add_style(name, value.as_deref(), *on);
        }
        ir = build_linked(&linked, &window);
    }
    ir.attach(&page);
    let e = explain_in(&ir, page.clone(), &property);
    let traced = trace(&ir, &page, &property);
    let lines: Vec<_> = linked
        .sources
        .iter()
        .map(|s| LineIndex::new(&s.text))
        .collect();
    let origins = RefCell::new(Origins::new(&linked.sources));
    let place = |d: usize| {
        let d = &ir.decls[d];
        let rule = ir.rule_of(d);
        if let Some(e) = rule.element {
            return match page.line(e) {
                0 => "--attr".to_string(),
                n => format!("{html}:{n}"),
            };
        }
        let s = &linked.sources[rule.source];
        let line = lines[rule.source].locate(&s.text, d.span.start).0;
        let place = format!("{}:{line}", page::file(&s.path));
        match origins.borrow_mut().of(rule.source, d.span.start) {
            Some(o) => format!("{place}, from {o}"),
            None => place,
        }
    };
    let value = traced.to_json(&ir, &page, &place);
    print_explanation(&e, &ir, &property, a.format, Some(value), place);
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
    format: Style,
    value: Option<Value>,
    place: impl Fn(usize) -> String,
) {
    let mut v = e.to_json(ir, property, &place);
    let whole = value.is_some();
    v["value"] = value.unwrap_or_default();
    let remarks = remarks(e, &v, property, whole);
    match format {
        Style::Json => say!("{v:#}"),
        Style::Human => {
            print_candidates(&v, property);
            traced(&v["value"], property, &|s| format!("`{s}`"))
                .iter()
                .for_each(|l| say!("{l}"));
            remarks.iter().for_each(|r| say!("{r}"));
        }
        Style::Markdown => write_out!("{}", markdown(&v, property, &remarks)),
    }
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("?")
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

fn print_candidates(v: &Value, property: &str) {
    for r in list(&v["candidates"]) {
        say!(
            "{:<21} {}: {}{}",
            text(&r["role"]),
            text(&r["property"]),
            text(&r["value"]),
            important(r)
        );
        if r["selector"] == ATTRIBUTE {
            say!("    {ATTRIBUTE}");
        } else {
            say!("    {}  {}", text(&r["selector"]), text(&r["specificity"]));
        }
        for c in list(&r["conditions"]) {
            say!("    under {}", text(c));
        }
        say!("    {}", text(&r["source"]));
        if !text(&r["because"]).is_empty() {
            say!("    {}", text(&r["because"]));
        }
        if r["certainWrite"] == false {
            say!("    {}", uncertain_write(property));
        }
    }
}

fn important(r: &Value) -> &'static str {
    if r["important"] == true {
        " !important"
    } else {
        ""
    }
}

fn uncertain_write(property: &str) -> String {
    format!("may not touch `{property}`, depending on writing mode and direction")
}

const ATTRIBUTE: &str = "style attribute";

/// Where the value comes from in the end, if there is more to it than the
/// winner. What is inside another is indented.
fn traced(v: &Value, property: &str, code: &dyn Fn(&str) -> String) -> Vec<String> {
    let from = |v: &Value| {
        let f = &v["from"];
        let element = code(text(&f["element"]));
        match (text(&v["kind"]), f["property"].as_str()) {
            ("inherited", _) => format!("inherited from {element}, {}", text(&f["source"])),
            _ => format!("set on {element}, {}", text(&f["source"])),
        }
    };
    let list: Vec<&Value> = list(&v["variables"]).collect();
    let mut out = Vec::new();
    let doubt = if v["checked"] == false {
        ", if browsers take it: that was not checked"
    } else {
        ""
    };
    match text(&v["kind"]) {
        "default" => out.push(format!(
            "value: nothing sets {} here or where it could be inherited from; the browser's \
             default for {} counts",
            code(property),
            code(text(&v["default"]))
        )),
        "initial" => out.push(format!("value: the initial value of {}", code(property))),
        "open" => out.push(format!("value: open, because {}", text(&v["open"]))),
        "inherited" => out.push(format!(
            "value: {}{doubt}, {}",
            code(text(&v["text"])),
            from(v)
        )),
        "set" if !list.is_empty() => out.push(format!("value: {}{doubt}", code(text(&v["text"])))),
        _ => {}
    }
    for x in list {
        let name = code(text(&x["name"]));
        out.push(match text(&x["kind"]) {
            "default" | "initial" => format!("  {name} is not defined there"),
            "open" => format!("  {name} is open: {}", text(&x["open"])),
            _ => format!("  {name} is {}, {}", code(text(&x["text"])), from(x)),
        });
    }
    out
}

/// For an issue or a review: a list with the code in it.
fn markdown(v: &Value, property: &str, remarks: &[String]) -> String {
    // Code with a backtick in it needs more of them around it.
    let code = |s: &str| {
        let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
        let most = s.split(|c| c != '`').map(str::len).max().unwrap_or(0);
        let fence = "`".repeat(most + 1);
        let pad = if most > 0 { " " } else { "" };
        format!("{fence}{pad}{s}{pad}{fence}")
    };
    let mut out = format!("## Why {} has its value\n\n", code(property));
    for (i, r) in list(&v["candidates"]).enumerate() {
        let declaration = format!(
            "{}: {}{}",
            text(&r["property"]),
            text(&r["value"]),
            important(r)
        );
        out += &format!(
            "{}. **{}**: {}, from {} {} in {}\n",
            i + 1,
            text(&r["role"]),
            code(&declaration),
            code(text(&r["selector"])),
            text(&r["specificity"]),
            code(text(&r["source"])),
        );
        let conditions = list(&r["conditions"]).map(|c| format!("under {}", code(text(c))));
        let because = Some(text(&r["because"]).to_string()).filter(|b| !b.is_empty());
        let write = (r["certainWrite"] == false).then(|| uncertain_write(property));
        for line in conditions.chain(because).chain(write) {
            out += &format!("   - {line}\n");
        }
    }
    if v["candidates"] != json!([]) {
        out.push('\n');
    }
    for l in traced(&v["value"], property, &code) {
        let (indent, text) = l.split_at(l.len() - l.trim_start().len());
        out += &format!("{indent}- {text}\n");
    }
    for r in remarks {
        out += &format!("- {r}\n");
    }
    out
}

/// What is not known, and how to find out.
fn remarks(e: &Explanation, v: &Value, property: &str, whole: bool) -> Vec<String> {
    let mut out: Vec<String> = list(&v["notRead"])
        .map(|r| format!("selector not understood, may matter: {}", text(r)))
        .collect();
    let otherwise = "it is inherited, or the browser's default";
    let known = matches!(
        v["value"]["kind"].as_str(),
        Some("inherited" | "initial" | "default")
    );
    match e.answer() {
        Answer::Unset if known => {}
        Answer::Unset => out.push(format!(
            "nothing in the analyzed CSS sets `{property}` here: {otherwise}"
        )),
        Answer::Depends if e.default_winner.is_none() => out.push(format!(
            "if none of these applies, nothing sets `{property}`: {otherwise}"
        )),
        Answer::Undecided => {
            out.push("part of this is outside the model, so another one may win".into());
        }
        _ => {}
    }
    if e.left_out > 0 {
        out.push(format!(
            "not shown: {} rule(s) that need a class or ID you did not give; add it to see them",
            e.left_out
        ));
    }
    if v["importsNotLoaded"] != 0 {
        out.push(format!(
            "{} stylesheet(s) not loaded: a web address, or no such file. Pass a copy with --css, before the others",
            v["importsNotLoaded"]
        ));
    }
    if matches!(e.answer(), Answer::Depends | Answer::Undecided) {
        let more = if whole {
            "--html (or --exact and --parent), --state, --media"
        } else {
            "--state, --media"
        };
        out.push(format!(
            "{more}, --container and --supports say more and can rule out more"
        ));
    }
    out.push("scripts, animations and other stylesheets are not considered".into());
    out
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
        say!("wrote {path}");
    }
    say!("next: ubis compile");
    Ok(true)
}
