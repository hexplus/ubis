//! Ordinary CSS and markup: what `ubis check .` finds in a whole folder, for
//! the files that are open.

use crate::CONFIG;
use crate::place::key;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use ubis_compiler::MARKUP;
use ubis_project::Config;
use ubis_project::discover::{Found, discover};
use ubis_project::files;
use ubis_project::index::Index;
use ubis_project::site::{Site, check};

/// Path and text of each open file, by key.
pub type Open = HashMap<String, (PathBuf, String)>;

fn recipes(p: &Path) -> bool {
    p.to_string_lossy().ends_with(".ubis.css")
}

/// A folder of the editor.
pub struct Folder {
    pub dir: PathBuf,
    /// Its files as they are on the disk.
    found: Option<Found>,
    /// The names in it, as the editor has the files.
    index: Option<Index>,
}

impl Folder {
    pub fn new(dir: PathBuf) -> Folder {
        Folder {
            dir,
            found: None,
            index: None,
        }
    }

    /// Read the files again before the next check.
    pub fn touch(&mut self) {
        self.found = None;
        self.index = None;
    }

    /// Something in the editor changed.
    pub fn changed(&mut self) {
        self.index = None;
    }

    /// All names in the folder. `all` are all texts that the editor has.
    pub fn index(&mut self, all: &Open) -> Option<&Index> {
        if self.index.is_none() {
            let plain = all.iter().filter(|(_, (p, _))| !recipes(p));
            let plain: Open = plain.map(|(k, v)| (k.clone(), v.clone())).collect();
            let text = |p: &Path| match all.get(&key(p)) {
                Some((_, text)) => Some(text.clone()),
                None => files::read(p).ok(),
            };
            self.index = Some(Index::new(self.found(&plain).ok()?, &text));
        }
        self.index.as_ref()
    }

    /// The folder with the texts that the editor has, by key.
    fn found(&mut self, open: &Open) -> Result<Found, String> {
        if self.found.is_none() {
            self.found = Some(self.read()?);
        }
        let mut out = self.found.clone().unwrap_or_default();
        let mut rest: HashMap<&String, &(PathBuf, String)> = open.iter().collect();
        for s in out.css.iter_mut().chain(&mut out.markup) {
            if let Some((_, text)) = rest.remove(&key(Path::new(&s.path))) {
                s.text.clone_from(text);
            }
        }
        if !self.project() {
            // Only what somebody looks at.
            for (path, text) in rest.into_values() {
                let source = ubis_analysis::Source {
                    path: files::display(path),
                    text: text.clone(),
                };
                if source.path.ends_with(".css") {
                    out.css.push(source);
                } else if MARKUP.iter().any(|e| source.path.ends_with(e)) {
                    out.markup.push(source);
                }
            }
        }
        Ok(out)
    }

    pub fn check(&mut self, open: &Open) -> Result<Site, String> {
        let found = self.found(open)?;
        let config = Config::load(&self.dir.join(CONFIG)).unwrap_or_default();
        let config = config.below(&self.dir);
        check(
            found,
            &Config {
                severity: config.severity,
                browsers: config.browsers,
                exclude: config.exclude,
                ..Config::default()
            },
        )
    }

    fn read(&self) -> Result<Found, String> {
        if !self.project() {
            return Ok(Found::default());
        }
        let config = Config::load(&self.dir.join(CONFIG)).unwrap_or_default();
        let out = config.below(&self.dir).out_dir;
        discover(std::slice::from_ref(&self.dir), out.as_slice())
    }

    /// Not a folder with anything in it, such as all of somebody's documents.
    fn project(&self) -> bool {
        let here = [CONFIG, "package.json", ".git"];
        here.iter().any(|f| self.dir.join(f).exists())
            || self.dir.ancestors().any(|d| d.join(".git").exists())
    }
}
