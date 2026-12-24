//! Corrections: which findings have one, whether it holds, and writing it.
//! `docs/corrections.md` says what is promised.

use crate::discover::Found;
use crate::origins::Origins;
use crate::site::{Site, check, check_with};
use crate::{Config, files};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use ubis_analysis::{Diagnostic, Fix, Severity};
use ubis_markup::embedded;
use ubis_syntax::{Kind, Span, lex, parse};

/// Projects are analyzed again for each attempt, so there is an end to it.
const ATTEMPTS: usize = 200;

/// What to do with a correction.
pub enum Choice {
    Take,
    /// Not now, for this reason.
    Leave(String),
    /// Nobody asked about this one.
    Omit,
}

/// A file with its corrections.
pub struct Change {
    pub path: String,
    pub old: String,
    pub new: String,
    /// Into `old`, in order, and none inside of another.
    pub edits: Vec<(Span, String)>,
}

pub struct Plan {
    pub before: Site,
    /// What is found once the corrections are made.
    pub after: Site,
    pub files: Vec<Change>,
    /// Which findings of `before` are corrected.
    pub applied: Vec<usize>,
    /// Which could be, and why they are not.
    pub left: Vec<(usize, String)>,
}

type Replaced = (Span, String);
type Edits = BTreeMap<String, Vec<Replaced>>;

struct Candidate {
    finding: usize,
    safe: bool,
    edits: Edits,
}

/// Decides on corrections. Nothing is written.
pub fn plan(
    found: &Found,
    config: &Config,
    named: &[PathBuf],
    choose: &mut dyn FnMut(&Diagnostic, &Fix, &Site) -> Choice,
) -> Result<Plan, String> {
    let before = check(found.clone(), config)?;
    let mut texts: HashMap<String, String> = HashMap::new();
    for s in found.css.iter().chain(&found.markup) {
        texts.insert(s.path.clone(), s.text.clone());
    }
    for p in &found.extended {
        texts.insert(files::display(p), files::read(p)?);
    }
    let named: HashSet<String> = named
        .iter()
        .filter(|p| p.is_file())
        .map(|p| files::display(&ubis_compiler::clean(p)))
        .collect();

    let mut origins = Origins::new(&before.sources);
    let mut left = Vec::new();
    let mut wanted: [Vec<Candidate>; 2] = [Vec::new(), Vec::new()];
    let mut taken: BTreeMap<(String, usize), (usize, String)> = BTreeMap::new();
    for (i, d) in before.diagnostics.iter().enumerate() {
        let Some(fix) = d.correction(&before.sources) else {
            continue;
        };
        let why = fix.edits.iter().find_map(|e| {
            let path = &before.sources[e.source].path;
            let Some(text) = texts.get(path) else {
                return Some(format!("{path} is not part of what is checked"));
            };
            if named.contains(path) || !generated(path, text) {
                return None;
            }
            let place = match origins.of(e.source, e.span.start) {
                Some(o) => format!("{o} instead"),
                None => "what it is made from".into(),
            };
            Some(format!("{path} was made by a tool: correct {place}"))
        });
        match choose(d, &fix, &before) {
            Choice::Omit => continue,
            Choice::Leave(why) => {
                left.push((i, why));
                continue;
            }
            Choice::Take => {}
        }
        if let Some(why) = why {
            left.push((i, why));
            continue;
        }
        let mut edits = Edits::new();
        for e in &fix.edits {
            let path = &before.sources[e.source].path;
            let list = edits.entry(path.clone()).or_default();
            let edit = if e.text.is_empty() {
                (removal(&texts[path], e.span), String::new())
            } else {
                (e.span, e.text.clone())
            };
            if !list.contains(&edit) {
                list.push(edit);
            }
        }
        if !claim(&mut taken, &edits) {
            left.push((i, "another correction changes the same text".into()));
            continue;
        }
        wanted[usize::from(!fix.safe)].push(Candidate {
            finding: i,
            safe: fix.safe,
            edits,
        });
    }

    let mut s = Settling {
        found,
        config,
        texts: &texts,
        before: &before,
        places: places(&before),
        accepted: Vec::new(),
        after: None,
        left,
        attempts: ATTEMPTS,
    };
    // First what has to hold more, so that the rest cannot hide a mistake.
    let mut files: BTreeMap<&String, Vec<&Candidate>> = BTreeMap::new();
    for c in &wanted[0] {
        if let Some(path) = c.edits.keys().next() {
            files.entry(path).or_default().push(c);
        }
    }
    let mut proven = Vec::new();
    for list in files.values() {
        s.prove(list, &mut ATTEMPTS.clone(), &mut proven);
    }
    s.add(&proven)?;
    s.add(&wanted[1].iter().collect::<Vec<_>>())?;
    let edits = merged(&s.accepted);
    let mut applied: Vec<usize> = s.accepted.iter().map(|c| c.finding).collect();
    let (after, mut left) = (s.after.take(), std::mem::take(&mut s.left));
    applied.sort_unstable();
    left.sort_unstable();
    let after = match after {
        Some(site) => site,
        None => check(found.clone(), config)?,
    };
    let files = edits
        .into_iter()
        .map(|(path, edits)| Change {
            new: apply(&texts[&path], &edits),
            old: texts[&path].clone(),
            path,
            edits,
        })
        .collect();
    Ok(Plan {
        before,
        after,
        files,
        applied,
        left,
    })
}

/// Reserves the text, unless something of it is taken already.
fn claim(taken: &mut BTreeMap<(String, usize), (usize, String)>, edits: &Edits) -> bool {
    let free = |path: &String, span: Span, text: &String| {
        let last = taken
            .range(..(path.clone(), span.end))
            .next_back()
            .filter(|((p, _), _)| p == path);
        // The same edit may be part of two corrections, and what is removed
        // twice is gone.
        last.is_none_or(|((_, start), (end, t))| {
            if text.is_empty() && t.is_empty() {
                return true;
            }
            *end <= span.start && *start < span.start
                || (*start, *end, t) == (span.start, span.end, text)
        })
    };
    let all = || {
        let each = |(p, l): (&'_ String, &'_ Vec<(Span, String)>)| (p.clone(), l.clone());
        edits.iter().map(each)
    };
    if !all().all(|(p, l)| l.iter().all(|(s, t)| free(&p, *s, t))) {
        return false;
    }
    for (p, l) in all() {
        for (s, t) in l {
            let end = taken.get(&(p.clone(), s.start)).map_or(0, |(end, _)| *end);
            taken.insert((p.clone(), s.start), (s.end.max(end), t));
        }
    }
    true
}

/// Was this CSS made from something else?
fn generated(path: &str, text: &str) -> bool {
    path.ends_with(".css")
        && !path.ends_with(".ubis.css")
        && (text.contains("sourceMappingURL=") || text.contains("@generated"))
}

/// What a removal takes along: the whole line if nothing else is on it, and
/// otherwise the space on one side.
pub fn removal(text: &str, span: Span) -> Span {
    let space = |c: char| c == ' ' || c == '\t';
    let head = text[..span.start].trim_end_matches(space);
    let tail = &text[span.end..];
    let rest = tail.trim_start_matches(space);
    let after = span.end + (tail.len() - rest.len());
    let line = rest
        .strip_prefix("\r\n")
        .or_else(|| rest.strip_prefix('\n'));
    let ends = line.is_some() || rest.is_empty();
    if ends && (head.is_empty() || head.ends_with('\n')) {
        return Span::new(head.len(), text.len() - line.map_or(0, str::len));
    }
    if head.len() < span.start && (ends || rest.len() < tail.len() || rest.starts_with('}')) {
        return Span::new(head.len(), span.end);
    }
    if head.ends_with(['{', ';']) {
        return Span::new(span.start, after);
    }
    span
}

fn apply(text: &str, edits: &[(Span, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (span, new) in edits {
        out.push_str(&text[at..span.start]);
        out.push_str(new);
        at = span.end;
    }
    out + &text[at..]
}

fn merged(list: &[&Candidate]) -> Edits {
    let mut out = Edits::new();
    for (path, edits) in list.iter().flat_map(|c| &c.edits) {
        let all = out.entry(path.clone()).or_default();
        all.extend(edits.iter().cloned());
    }
    for list in out.values_mut() {
        list.sort_by_key(|(s, _)| (s.start, s.end));
        list.dedup_by(|b, a| {
            // Only removals overlap otherwise.
            let join = a == b || b.0.start < a.0.end;
            if join {
                a.0.end = a.0.end.max(b.0.end);
            }
            join
        });
    }
    out
}

type Key = (&'static str, String, String);

fn key(d: &Diagnostic, site: &Site) -> Key {
    let path = site.sources[d.labels[0].source].path.clone();
    (d.code, path, d.message.clone())
}

/// In how many places something is found.
fn count(d: &Diagnostic) -> usize {
    if d.grouped {
        d.labels.len() + d.more.len()
    } else {
        1
    }
}

fn places(site: &Site) -> HashMap<Key, usize> {
    let mut out = HashMap::new();
    for d in &site.diagnostics {
        *out.entry(key(d, site)).or_default() += count(d);
    }
    out
}

struct Settling<'a> {
    found: &'a Found,
    config: &'a Config,
    texts: &'a HashMap<String, String>,
    before: &'a Site,
    places: HashMap<Key, usize>,
    accepted: Vec<&'a Candidate>,
    after: Option<Site>,
    left: Vec<(usize, String)>,
    attempts: usize,
}

const MANY: &str = "there are too many that do not hold: name fewer files or a --code";

impl<'a> Settling<'a> {
    /// Those of one file that are proven to change nothing. This is quick, as
    /// nothing else is read.
    fn prove(&mut self, list: &[&'a Candidate], tries: &mut usize, out: &mut Vec<&'a Candidate>) {
        let mut why = MANY.to_string();
        if *tries > 0 {
            *tries -= 1;
            let edits = merged(list);
            let one = |(p, e): (&String, &Vec<Replaced>)| {
                same(p, &self.texts[p], &apply(&self.texts[p], e))
            };
            match edits.iter().try_for_each(one) {
                Ok(()) => return out.extend(list),
                Err(e) => why = e,
            }
            if list.len() > 1 {
                let (a, b) = list.split_at(list.len() / 2);
                self.prove(a, tries, out);
                return self.prove(b, tries, out);
            }
        }
        let left = list.iter().map(|c| (c.finding, why.clone()));
        self.left.extend(left);
    }

    /// Accepts all of these that hold together with what is accepted already.
    fn add(&mut self, list: &[&'a Candidate]) -> Result<(), String> {
        if list.is_empty() {
            return Ok(());
        }
        if self.attempts == 0 {
            let rest = list.iter().map(|c| (c.finding, MANY.to_string()));
            self.left.extend(rest);
            return Ok(());
        }
        self.attempts -= 1;
        let mut all = self.accepted.clone();
        all.extend(list);
        match self.judge(&all)? {
            Ok(site) => {
                self.accepted = all;
                self.after = Some(site);
            }
            Err(why) if list.len() == 1 => self.left.push((list[0].finding, why)),
            Err(_) => {
                let (a, b) = list.split_at(list.len() / 2);
                self.add(a)?;
                self.add(b)?;
            }
        }
        Ok(())
    }

    /// The project with these corrections, or why they do not hold.
    fn judge(&self, list: &[&Candidate]) -> Result<Result<Site, String>, String> {
        let edits = merged(list);
        let new: HashMap<String, String> = edits
            .iter()
            .map(|(p, e)| (p.clone(), apply(&self.texts[p], e)))
            .collect();
        if list.iter().all(|c| c.safe) {
            for (path, text) in &new {
                if let Err(why) = same(path, &self.texts[path], text) {
                    return Ok(Err(why));
                }
            }
        }
        let site = check_with(self.found.clone(), self.config, &|p| {
            new.get(p).cloned().map(Some)
        })?;
        let after = places(&site);
        let mut gone: HashMap<Key, usize> = HashMap::new();
        for c in list {
            let d = &self.before.diagnostics[c.finding];
            *gone.entry(key(d, self.before)).or_default() += count(d);
        }
        let all = |k: &Key| self.places.get(k).copied().unwrap_or(0);
        for (k, n) in &gone {
            if after.get(k).copied().unwrap_or(0) + n > all(k) {
                return Ok(Err("it would still be found afterwards".into()));
            }
        }
        let worse = site.diagnostics.iter().find(|d| {
            let k = key(d, &site);
            d.severity > Severity::Info && after[&k] > all(&k)
        });
        Ok(match worse {
            Some(d) => Err(format!("it would lead to {}: {}", d.code, d.message)),
            None => Ok(site),
        })
    }
}

/// Is this proven to mean the same to browsers? Whatever made the change is
/// not asked.
fn same(path: &str, old: &str, new: &str) -> Result<(), String> {
    let fail = |_| "it is not proven that nothing changes".to_string();
    if !path.ends_with(".css") {
        return parts(old, new).map_err(fail);
    }
    if path.ends_with(".ubis.css") {
        let equal = meaning(old) == meaning(new);
        return equal.then_some(()).ok_or(()).map_err(fail);
    }
    sheet(old, new).map_err(fail)
}

fn sheet(old: &str, new: &str) -> Result<(), ()> {
    let tree = parse(old);
    // Unclear what belongs to what.
    if !tree.unclosed.is_empty() || !tree.too_deep.is_empty() {
        return Err(());
    }
    ubis_optimizer::validate(old, new).map_err(drop)
}

/// The same for the styles in a component, which has to stay as it is.
fn parts(old: &str, new: &str) -> Result<(), ()> {
    let (a, b) = (embedded(old).sheets, embedded(new).sheets);
    let (mut outside, mut at) = ([String::new(), String::new()], [0, 0]);
    for (a, b) in a.iter().zip(&b) {
        sheet(a.of(old), b.of(new))?;
        outside[0] += &old[at[0]..a.start];
        outside[1] += &new[at[1]..b.start];
        at = [a.end, b.end];
    }
    outside[0] += &old[at[0]..];
    outside[1] += &new[at[1]..];
    let equal = a.len() == b.len() && outside[0] == outside[1];
    equal.then_some(()).ok_or(())
}

/// The tokens without comments, and where there is space between them.
fn meaning(css: &str) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    for t in lex(css).tokens {
        match t.kind {
            Kind::Comment => {}
            Kind::Whitespace if out.last() == Some(&" ") => {}
            Kind::Whitespace => out.push(" "),
            _ => out.push(t.span.of(css)),
        }
    }
    out
}

impl Change {
    /// A unified diff, as `git apply` reads it.
    pub fn diff(&self) -> String {
        const AROUND: usize = 3;
        let old: Vec<&str> = self.old.split_inclusive('\n').collect();
        let mut starts = vec![0];
        for l in &old {
            starts.push(starts[starts.len() - 1] + l.len());
        }
        let line = |at: usize| starts.partition_point(|s| *s <= at) - 1;
        // Lines that change, with their new text.
        let mut parts: Vec<(usize, usize, Vec<Replaced>)> = Vec::new();
        for (span, text) in &self.edits {
            let from = line(span.start).min(old.len().saturating_sub(1));
            let to = line(span.end.max(span.start + 1) - 1).min(old.len().saturating_sub(1));
            // A line that loses its end is joined to the next.
            let whole = span.start == starts[from] || text.ends_with('\n');
            let cut = starts.binary_search(&span.end).is_ok() && span.end > span.start;
            let joins = cut && !whole && span.end < self.old.len();
            let to = to + usize::from(joins);
            match parts.last_mut() {
                Some(p) if p.1 + 1 >= from => {
                    p.1 = p.1.max(to);
                    p.2.push((*span, text.clone()));
                }
                _ => parts.push((from, to, vec![(*span, text.clone())])),
            }
        }
        let path = self.path.trim_start_matches("./");
        let mut out = format!("--- a/{path}\n+++ b/{path}\n");
        let push = |out: &mut String, sign: char, l: &str| {
            out.push(sign);
            out.push_str(l);
            if !l.ends_with('\n') {
                out.push_str("\n\\ No newline at end of file\n");
            }
        };
        let (mut i, mut shift) = (0, 0isize);
        while i < parts.len() {
            let mut last = i;
            while last + 1 < parts.len() && parts[last + 1].0 <= parts[last].1 + 2 * AROUND + 1 {
                last += 1;
            }
            let from = parts[i].0.saturating_sub(AROUND);
            let to = (parts[last].1 + AROUND + 1).min(old.len());
            let (mut body, mut added, mut at) = (String::new(), 0, from);
            for (a, b, edits) in &parts[i..=last] {
                old[at..*a].iter().for_each(|l| push(&mut body, ' ', l));
                old[*a..=*b].iter().for_each(|l| push(&mut body, '-', l));
                let base = starts[*a];
                let moved: Vec<_> = edits
                    .iter()
                    .map(|(s, t)| (Span::new(s.start - base, s.end - base), t.clone()))
                    .collect();
                let new = apply(&self.old[base..starts[b + 1]], &moved);
                for l in new.split_inclusive('\n') {
                    push(&mut body, '+', l);
                    added += 1;
                }
                added += a - at;
                at = b + 1;
            }
            old[at..to].iter().for_each(|l| push(&mut body, ' ', l));
            added += to - at;
            let removed = to - from;
            let first = from + usize::from(removed > 0);
            let start = from.saturating_add_signed(shift) + usize::from(added > 0);
            out += &format!("@@ -{first},{removed} +{start},{added} @@\n{body}");
            shift += added as isize - removed as isize;
            i = last + 1;
        }
        out
    }
}

/// Files whose present state git could not bring back, and why.
pub fn unsaved(list: &[Change]) -> Vec<(String, &'static str)> {
    let mut dirs: BTreeMap<PathBuf, Vec<&str>> = BTreeMap::new();
    for c in list {
        let dir = match Path::new(&c.path).parent() {
            Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
            _ => PathBuf::from("."),
        };
        dirs.entry(dir).or_default().push(&c.path);
    }
    let mut out = Vec::new();
    for (dir, paths) in dirs {
        for some in paths.chunks(100) {
            if status(&dir, some).is_some_and(|s| s.is_empty()) {
                continue;
            }
            for &p in some {
                match status(&dir, &[p]).as_deref() {
                    None => out.push((p.to_string(), "is not in a git repository")),
                    Some("") => {}
                    Some(s) if s.starts_with("??") || s.starts_with("!!") => {
                        out.push((p.to_string(), "is not known to git"));
                    }
                    Some(_) => out.push((p.to_string(), "has changes that are not committed")),
                }
            }
        }
    }
    out
}

fn status(dir: &Path, paths: &[&str]) -> Option<String> {
    let names = paths.iter().filter_map(|p| Path::new(p).file_name());
    let out = Command::new("git")
        // Nothing that the repository configures may run.
        .args(["--literal-pathspecs", "-c", "core.fsmonitor=false", "-C"])
        .arg(dir)
        .args(["status", "--porcelain", "-z", "--ignored", "--"])
        .args(names)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Writes all of them or, as far as the system allows, none.
pub fn write(list: &[Change]) -> Result<(), String> {
    const BOM: &[u8] = b"\xef\xbb\xbf";
    let mut ready: Vec<(PathBuf, PathBuf, Vec<u8>)> = Vec::new();
    let result = (|| {
        for c in list {
            let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", c.path);
            // Through a link, so that it stays one.
            let path = Path::new(&c.path).canonicalize().map_err(|e| fail(&e))?;
            let now = fs::read(&path).map_err(|e| fail(&e))?;
            let mark = if now.starts_with(BOM) { BOM } else { b"" };
            if &now[mark.len()..] != c.old.as_bytes() {
                return Err(fail(&"it has changed since it was read; run this again"));
            }
            let rights = fs::metadata(&path).map_err(|e| fail(&e))?.permissions();
            if rights.readonly() {
                return Err(fail(&"it is read-only"));
            }
            let mut name = path.file_name().unwrap_or_default().to_os_string();
            name.push(format!(".{}.tmp", std::process::id()));
            let temp = path.with_file_name(name);
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .map_err(|e| fail(&e))?;
            ready.push((temp.clone(), path, now.clone()));
            file.write_all(mark)
                .and_then(|()| file.write_all(c.new.as_bytes()))
                .and_then(|()| file.sync_all())
                .and_then(|()| fs::set_permissions(&temp, rights))
                .map_err(|e| fail(&e))?;
        }
        for (i, (temp, path, _)) in ready.iter().enumerate() {
            if let Err(e) = fs::rename(temp, path) {
                let mut m = format!("{}: {e}", list[i].path);
                for (_, path, old) in &ready[..i] {
                    if fs::write(path, old).is_err() {
                        m += &format!("; {} stays corrected", files::display(path));
                    }
                }
                return Err(m);
            }
        }
        Ok(())
    })();
    if result.is_err() {
        for (temp, ..) in &ready {
            let _ = fs::remove_file(temp);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn removed(text: &str, what: &str) -> String {
        let at = text.find(what).unwrap();
        let span = removal(text, Span::new(at, at + what.len()));
        apply(text, &[(span, String::new())])
    }

    #[test]
    fn a_removal_leaves_no_trace() {
        assert_eq!(
            removed("a {\n  b: c;\n  d: e;\n}", "b: c;"),
            "a {\n  d: e;\n}"
        );
        assert_eq!(removed("a {\r\n  b: c;\r\n}", "b: c;"), "a {\r\n}");
        assert_eq!(removed("a{b:c; d:e}", "b:c;"), "a{d:e}");
        assert_eq!(removed("a { b: c; d: e }", "b: c;"), "a { d: e }");
        assert_eq!(removed("a { d: e; b: c }", "b: c"), "a { d: e; }");
        assert_eq!(removed("a: b /* x */ c", "/* x */"), "a: b c");
        assert_eq!(removed("a{} /* x */\nb{}", "/* x */"), "a{}\nb{}");
        assert_eq!(removed("/* x */", "/* x */"), "");
        assert_eq!(removed("a/* x */b", "/* x */"), "ab");
    }

    #[test]
    fn what_has_to_stay_the_same_is_compared() {
        assert!(same("a.css", "a/* x */b{c:d}", "ab{c:d}").is_err());
        assert!(same("a.ubis.css", "a/* x */b{c:d}", "ab{c:d}").is_err());
        assert!(same("a.ubis.css", "a /* x */ b{c:d}", "a b{c:d}").is_ok());
        assert!(same("a.css", "a{b:c;b:c}", "a{b:c}").is_ok());
        assert!(same("a.css", "a{b:c;b:d}", "a{b:d}").is_err());
        let page = |css: &str, rest: &str| format!("<style>{css}</style>{rest}");
        let old = page("a{b:c;b:c}", "x");
        assert!(same("a.html", &old, &page("a{b:c}", "x")).is_ok());
        assert!(same("a.html", &old, &page("a{b:c}", "y")).is_err());
        assert!(same("a.html", &old, &page("a{b:d}", "x")).is_err());
    }

    #[test]
    fn overlapping_corrections_are_refused() {
        let mut taken = BTreeMap::new();
        let mut take = |s: usize, e: usize, t: &str| {
            let list = vec![(Span::new(s, e), t.to_string())];
            claim(&mut taken, &Edits::from([("a".to_string(), list)]))
        };
        assert!(take(5, 10, "x"));
        assert!(take(5, 10, "x"));
        for (s, e) in [(5, 10), (4, 6), (9, 12), (6, 7), (0, 20)] {
            assert!(!take(s, e, "y"), "{s} {e}");
        }
        assert!(take(0, 5, ""));
        assert!(take(10, 12, ""));
        assert!(take(11, 14, ""));
        assert!(!take(13, 15, "y"));
    }
}
