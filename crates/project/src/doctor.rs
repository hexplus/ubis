//! What of a project can be seen, what cannot, and what would help.

use crate::Config;
use crate::discover::{discover, in_git};
use crate::files::{display, find, read};
use crate::origins::Origins;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use ubis_analysis::source_map::address;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Fine,
    /// Something is left out, or could be better.
    Note,
    Problem,
}

#[derive(Debug)]
pub struct Point {
    pub state: State,
    pub text: String,
    /// What to do.
    pub help: Option<String>,
}

/// Directories that are looked into for CSS that a build wrote.
const MAX_DIRECTORIES: usize = 20_000;
/// Of those with a dot, the ones that builds write to.
const OUTPUT: [&str; 5] = [".next", ".nuxt", ".output", ".svelte-kit", ".vercel"];

/// Packages whose styles are not in any file that is read.
const IN_SCRIPTS: [&str; 9] = [
    "@emotion/react",
    "@emotion/styled",
    "@linaria/core",
    "@pandacss/dev",
    "@stitches/react",
    "@vanilla-extract/css",
    "jss",
    "styled-components",
    "unocss",
];

/// Packages with a stylesheet that pages load.
const SHEETS: [(&str, &str); 8] = [
    ("bootstrap", "dist/css/bootstrap.css"),
    ("bulma", "css/bulma.css"),
    ("foundation-sites", "dist/css/foundation.css"),
    ("semantic-ui-css", "semantic.css"),
    ("fomantic-ui-css", "semantic.css"),
    ("materialize-css", "dist/css/materialize.css"),
    ("@picocss/pico", "css/pico.css"),
    ("purecss", "build/pure.css"),
];

/// Looks at the project in the current directory.
pub fn examine(settings: &Path) -> Result<Vec<Point>, String> {
    let mut out = Vec::new();
    let mut say = |state: State, text: String, help: Option<String>| {
        out.push(Point { state, text, help });
    };
    let name = display(settings);
    let config = match Config::load(settings) {
        Err(e) => {
            say(
                State::Problem,
                e,
                Some("see docs/language.md for its settings".into()),
            );
            Config::default()
        }
        Ok(c) => {
            if settings.is_file() {
                say(State::Fine, format!("{name} can be read"), None);
            } else {
                say(State::Fine, format!("no {name}; none is needed"), None);
            }
            c
        }
    };
    let named = [&config.input, &config.markup, &config.exclude]
        .into_iter()
        .chain(&config.external_css);
    for p in named.flatten().filter(|p| !p.exists()) {
        let help = format!("correct the path in {name}");
        say(
            State::Problem,
            format!("{}: there is no such file", display(p)),
            Some(help),
        );
    }
    let here = Path::new(".");
    if in_git(here) {
        say(
            State::Fine,
            "in a git repository; what it ignores is not read".into(),
            None,
        );
    } else {
        let help = "`--since` needs git, and `ubis fix` asks for `--allow-dirty` without it";
        say(
            State::Note,
            "not in a git repository".into(),
            Some(help.into()),
        );
    }

    let found = discover(&[here.to_path_buf()], &[])?;
    let modules = found
        .css
        .iter()
        .filter(|s| s.path.ends_with(".module.css"))
        .count();
    let (css, markup) = (found.css.len(), found.markup.len());
    let recipes = found.extended.len();
    if css + markup + recipes == 0 {
        let help = "run this in the directory of the project";
        say(
            State::Problem,
            "there is no CSS and no markup here".into(),
            Some(help.into()),
        );
    } else {
        let text = format!(
            "read: {css} CSS file(s), {modules} of them CSS Modules; {recipes} file(s) with \
             recipes; {markup} file(s) with markup or scripts"
        );
        say(State::Fine, text, None);
    }
    for (why, n) in &found.skipped {
        say(State::Note, format!("not read: {n} file(s): {why}"), None);
    }

    // What a build wrote, newest first.
    let known: HashSet<String> = found.css.iter().map(|s| s.path.clone()).collect();
    let changed = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
    let mut built: Vec<(Option<SystemTime>, PathBuf)> = written_css(here)
        .into_iter()
        .filter(|p| !known.contains(&display(p)))
        .map(|p| (changed(&p), p))
        .collect();
    built.sort_by(|a, b| b.cmp(a));
    let tools = packages();
    let generated = tools.contains("tailwindcss")
        || found.skipped.keys().any(|k| k.contains("compiles to"))
        || IN_SCRIPTS.iter().any(|t| tools.contains(*t));
    if let Some((time, first)) = built.first() {
        let text = format!("{} CSS file(s) in output that git ignores", built.len());
        let help = format!(
            "`ubis check . {}` checks what was built too",
            display(first)
        );
        say(State::Note, text, Some(help));
        let sources = found.css.iter().chain(&found.markup);
        let newest = sources
            .filter_map(|s| Some((changed(Path::new(&s.path))?, &s.path)))
            .max();
        if let (Some(time), Some((other, path))) = (time, newest)
            && other > *time
        {
            let text = format!("{} is older than {path}", display(first));
            say(
                State::Note,
                text,
                Some("build again before you check it".into()),
            );
        }
    }
    if tools.contains("tailwindcss") {
        let text = "Tailwind makes the CSS for its classes; without it they are not checked";
        let help = match built.is_empty() {
            true => "build the project, and name the CSS: `ubis check . dist/app.css`",
            false => "name the CSS that the build writes",
        };
        say(State::Note, text.into(), Some(help.into()));
    }
    for t in IN_SCRIPTS.iter().filter(|t| tools.contains(**t)) {
        let text = format!("{t}: styles in scripts are not read");
        let help = "name the CSS that the build writes, if there is one";
        say(State::Note, text, Some(help.into()));
    }
    for (name, file) in SHEETS {
        let path = format!("node_modules/{name}/{file}");
        if tools.contains(name) && Path::new(&path).is_file() {
            let help = format!("`ubis check . {path}` checks how your classes work with it");
            say(
                State::Note,
                format!("{name}: its stylesheet is not read"),
                Some(help),
            );
        }
    }

    // Can findings be traced to what somebody wrote?
    let mut origins = Origins::new(&found.css);
    let (mut maps, mut lost) = (0, Vec::new());
    for (i, s) in found.css.iter().enumerate() {
        if address(&s.text).is_some() {
            match origins.readable(i) {
                true => maps += 1,
                false => lost.push(s.path.as_str()),
            }
        }
    }
    if maps > 0 {
        say(
            State::Fine,
            format!("{maps} source map(s) can be read"),
            None,
        );
    }
    if let Some(first) = lost.first() {
        let text = format!(
            "{} CSS file(s) name a source map that cannot be read, such as {first}",
            lost.len()
        );
        let help = "keep the `.map` file next to the CSS, so that findings can name the source";
        say(State::Note, text, Some(help.into()));
    }
    if maps == 0 && lost.is_empty() && generated && !built.is_empty() {
        let help = "turn on source maps in the build, and findings name the file that you wrote";
        say(
            State::Note,
            "no source maps were found in what is read".into(),
            Some(help.into()),
        );
    }
    Ok(out)
}

/// Names of the packages that the project depends on.
fn packages() -> HashSet<String> {
    let mut out = HashSet::new();
    for file in find(Path::new("."), "package.json") {
        let text = read(&file).unwrap_or_default();
        let v: Value = serde_json::from_str(&text).unwrap_or_default();
        for key in ["dependencies", "devDependencies", "peerDependencies"] {
            let list = v[key].as_object();
            out.extend(list.into_iter().flat_map(|l| l.keys().cloned()));
        }
    }
    out
}

fn written_css(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut open = vec![dir.to_path_buf()];
    let mut left = MAX_DIRECTORIES;
    while let Some(dir) = open.pop() {
        if left == 0 {
            break;
        }
        left -= 1;
        if dir.join("CACHEDIR.TAG").exists() {
            continue;
        }
        for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(kind) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            let hidden = name.starts_with('.') && !OUTPUT.contains(&name.as_str());
            if kind.is_dir() && name != "node_modules" && !hidden {
                open.push(e.path());
            } else if kind.is_file() && name.ends_with(".css") && !name.contains(".min.") {
                out.push(ubis_compiler::clean(&e.path()));
            }
        }
    }
    out
}
