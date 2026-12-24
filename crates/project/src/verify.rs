//! Whether styles still mean the same after a change, whoever made it.

use crate::discover::{Found, past};
use crate::files;
use crate::site::only;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use ubis_analysis::Source;
use ubis_analysis::imports::{Linked, link};
use ubis_analysis::same::{Difference, differences};
use ubis_markup::{embedded, script};
use ubis_syntax::Span;

pub enum Answer {
    /// Proven for every element, in every browser window.
    Same,
    Differences(Vec<Difference>),
    /// Why that cannot be decided.
    Unclear(String),
}

/// The styles of one file, before and after.
pub struct Compared {
    pub path: String,
    pub answer: Answer,
    /// What the places in the differences are about.
    pub old: Vec<Source>,
    pub new: Vec<Source>,
}

pub struct Verified {
    pub files: Vec<Compared>,
    /// Files that changed and are not compared.
    pub others: Vec<String>,
}

impl Verified {
    pub fn same(&self) -> bool {
        self.files.iter().all(|f| matches!(f.answer, Answer::Same))
    }
}

/// Two stylesheets, with what they import.
pub fn pair(old: &Path, new: &Path) -> Result<Verified, String> {
    let read = |p: &Path| -> Result<Linked, String> {
        let path = files::display(p);
        if !path.ends_with(".css") || path.ends_with(".ubis.css") {
            return Err(format!("{path}: only `.css` files can be compared"));
        }
        let text = files::read(p)?;
        Ok(link(vec![Source { path, text }], &files::imported))
    };
    let (a, b) = (read(old)?, read(new)?);
    Ok(Verified {
        files: vec![compare(files::display(new), a, b)],
        others: Vec::new(),
    })
}

/// Everything that is not as it was where the present commit and `reference`
/// part.
pub fn since(
    paths: &[PathBuf],
    skip: &[PathBuf],
    reference: &str,
    now: Found,
) -> Result<Verified, String> {
    let then = past(paths, skip, reference)?;
    let by_path = |f: Found| -> BTreeMap<String, String> {
        let all = f.css.into_iter().chain(f.markup);
        let mut all: BTreeMap<String, String> = all.map(|s| (s.path, s.text)).collect();
        for p in f.extended {
            let path = files::display(&p);
            all.insert(path, String::new());
        }
        all
    };
    let mut out = Verified {
        files: Vec::new(),
        others: Vec::new(),
    };
    let recipes = |p: &str| p.ends_with(".ubis.css");
    let mut old = by_path(then.found.clone());
    let mut new = by_path(now);
    for (texts, past) in [(&mut old, true), (&mut new, false)] {
        for (path, text) in texts.iter_mut().filter(|(p, _)| recipes(p)) {
            let known = if past {
                then.text(path).flatten()
            } else {
                None
            };
            *text = known
                .or_else(|| files::read(Path::new(path)).ok())
                .unwrap_or_default();
        }
    }
    let mut paths: Vec<&String> = old.keys().chain(new.keys()).collect();
    paths.sort();
    paths.dedup();
    let empty = String::new();
    for path in paths {
        let (a, b) = (old.get(path), new.get(path));
        let (x, y) = (plain(a.unwrap_or(&empty)), plain(b.unwrap_or(&empty)));
        if x == y && a.is_some() == b.is_some() {
            continue;
        }
        let why = match (a, b) {
            _ if recipes(path) => {
                "recipes are not compared; compare the CSS that is built from them"
            }
            (None, _) => "the file is new",
            (_, None) => "the file is gone",
            _ => "",
        };
        // One that says nothing changes nothing.
        let (blank, css) = (
            x.trim().is_empty() && y.trim().is_empty(),
            path.ends_with(".css"),
        );
        if css && !why.is_empty() {
            let path = path.clone();
            let answer = if blank {
                Answer::Same
            } else {
                Answer::Unclear(why.into())
            };
            let one = |text: Option<&String>| {
                let text = text.cloned();
                let path = path.clone();
                text.map(|text| Source { path, text }).into_iter().collect()
            };
            let (old, new) = (one(a), one(b));
            out.files.push(Compared {
                path,
                answer,
                old,
                new,
            });
            continue;
        }
        let source = |text: String| Source {
            path: path.clone(),
            text,
        };
        if path.ends_with(".css") {
            // Files that it imports are compared by themselves.
            let alone = |text| link(vec![source(text)], &|_, _| None);
            out.files.push(compare(path.clone(), alone(x), alone(y)));
            continue;
        }
        let sheets = |s: &Source| match script(s) {
            true => Vec::new(),
            false => embedded(&s.text).sheets,
        };
        let (x, y) = (source(x), source(y));
        let (p, q) = (sheets(&x), sheets(&y));
        if outside(&x.text, &p) != outside(&y.text, &q) {
            out.others.push(path.clone());
        }
        let styles = |s: &Source, sheets: &[Span]| {
            let one = |span: &Span| source(only(&s.text, &[*span], ""));
            // One after the other, as a page has them.
            link(sheets.iter().map(one).collect(), &|_, _| None)
        };
        let texts = |s: &Source, l: &[Span]| -> Vec<String> {
            l.iter().map(|p| p.of(&s.text).to_string()).collect()
        };
        if texts(&x, &p) != texts(&y, &q) {
            out.files
                .push(compare(path.clone(), styles(&x, &p), styles(&y, &q)));
        }
    }
    Ok(out)
}

/// Git may have changed the ends of lines.
fn plain(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn outside(text: &str, sheets: &[Span]) -> String {
    let mut out = String::new();
    let mut at = 0;
    for s in sheets {
        out += &text[at..s.start];
        at = s.end;
    }
    out + &text[at..]
}

fn compare(path: String, old: Linked, new: Linked) -> Compared {
    let answer = match differences(&old, &new) {
        Ok(l) if l.is_empty() => Answer::Same,
        Ok(l) => Answer::Differences(l),
        Err(e) => Answer::Unclear(e),
    };
    Compared {
        path,
        answer,
        old: old.sources,
        new: new.sources,
    }
}
