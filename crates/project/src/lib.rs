//! What the command line and the language server share: the configuration,
//! reading files, and what follows from both.

mod config;
pub mod discover;
pub mod files;
pub mod fix;
pub mod page;
pub mod site;

pub use config::Config;

use std::path::{Path, PathBuf};
use ubis_analysis::imports::link;
use ubis_analysis::suppress::apply;
use ubis_analysis::{Diagnostic, Source};
use ubis_compiler::{
    Compilation, Options, Prune, Stylesheets, check_markup, check_split, load_imports,
};

/// A configuration with everything it refers to. All paths are relative to
/// the working directory, or absolute.
#[derive(PartialEq)]
pub struct Settings {
    pub sources: Vec<Source>,
    pub options: Options,
    pub out_dir: PathBuf,
    pub markup: Vec<PathBuf>,
    pub external_css: Option<Vec<PathBuf>>,
    pub strict: bool,
}

impl Settings {
    /// `root` is the directory of the configuration, whose paths have been
    /// made relative to the working directory. `unsaved` gives the text of a
    /// file that is open in an editor.
    pub fn resolve(
        c: Config,
        root: &Path,
        unsaved: &dyn Fn(&Path) -> Option<String>,
    ) -> Result<Settings, String> {
        if c.input.is_empty() {
            return Err("no input; pass --input or run `ubis init`".into());
        }
        let out_dir = c.out_dir.unwrap_or_else(|| "generated".into());
        let name = |s: &str| {
            s.starts_with(|c: char| c.is_ascii_lowercase())
                && s.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        };
        if c.namespace.as_ref().is_some_and(|n| !name(n))
            || c.layer.as_ref().is_some_and(|l| !l.split('.').all(name))
        {
            return Err("namespace and layer must be lower-case kebab-case".into());
        }
        // Imports may not wander off, unless the configuration leads there.
        let full = |p: &Path| p.canonicalize().ok();
        let allowed: Vec<PathBuf> = c
            .input
            .iter()
            .map(PathBuf::as_path)
            .chain([root])
            .filter_map(full)
            .collect();
        let mut sources = files::read_all(&c.input, &[".ubis.css"])?;
        for s in &mut sources {
            if let Some(text) = unsaved(Path::new(&s.path)) {
                s.text = text;
            }
        }
        let sources = load_imports(sources, &|path| {
            let at = full(path)?;
            allowed.iter().any(|a| at.starts_with(a)).then_some(())?;
            Some(Source {
                path: files::display(path),
                text: unsaved(path).or_else(|| files::read(path).ok())?,
            })
        });
        if sources.is_empty() {
            return Err("no .ubis.css files found in the input".into());
        }
        if c.split && c.layer.is_none() {
            return Err(
                "`split` needs `layer`: without one, the files' order against \
                 other CSS would depend on which loads first"
                    .into(),
            );
        }
        let prune = if !c.prune {
            None
        } else if c.markup.is_empty() {
            return Err("`prune` needs `markup` in ubis.config.json: every file or \
                        directory that class names come from"
                .into());
        } else {
            Some(Prune {
                files: files::read_text(&c.markup, &out_dir)?,
                keep: c.keep,
            })
        };
        Ok(Settings {
            sources,
            options: Options {
                namespace: c.namespace,
                legacy: c.legacy_attributes,
                layer: c.layer,
                out_dir: Some(out_dir.clone()),
                flat_slots: false,
                prune,
                split: c.split,
                severity: c.severity,
            },
            out_dir,
            markup: c.markup,
            external_css: c.external_css,
            strict: c.strict,
        })
    }

    /// Findings about the class strings in `files`, whose positions count on
    /// from the sources, and how many of them comments leave out.
    pub fn check_markup(
        &self,
        c: &Compilation,
        files: &[Source],
    ) -> Result<(Vec<Diagnostic>, usize), String> {
        let first = self.sources.len();
        let mut out = self.judge_markup(c, files, first)?;
        let ignored = apply(&mut out, files, first, &self.options.severity, false, true);
        Ok((out, ignored))
    }

    /// All findings about markup, the positions of which count from `first`.
    fn judge_markup(
        &self,
        c: &Compilation,
        files: &[Source],
        first: usize,
    ) -> Result<Vec<Diagnostic>, String> {
        let external = match &self.external_css {
            Some(paths) => link(files::read_all(paths, &[".css"])?, &files::imported).sources,
            None => Vec::new(),
        };
        let mut css = vec![c.css.as_str()];
        css.extend(external.iter().map(|s| s.text.as_str()));
        let sheets = Stylesheets {
            css,
            complete: self.external_css.is_some(),
        };
        let mut out = check_markup(&c.model, &c.names, &sheets, files, first);
        out.extend(check_split(c, files, first));
        Ok(out)
    }
}
