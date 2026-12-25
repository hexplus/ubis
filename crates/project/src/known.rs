//! Findings that were there before: from a file, or from another commit.

use crate::Config;
use crate::discover::{Found, past};
use crate::site::check_with;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use ubis_analysis::{Diagnostic, Label, Source};

/// Enough of a line to tell it from others.
const MAX_LINE: usize = 160;

/// Code, file and message.
type Kind = (String, String, String);

/// Findings without their positions, which change with every line above them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    /// How often each is on which line.
    places: BTreeMap<Kind, BTreeMap<String, usize>>,
}

/// The kind of a finding, for each of its places.
fn kind<'a>(d: &Diagnostic, sources: &'a [Source]) -> impl Fn(&Label) -> Kind + use<'a> {
    // A message can quote more than one line, however those end.
    let words: Vec<_> = d.message.split_whitespace().collect();
    let (code, message) = (d.code.to_string(), words.join(" "));
    move |at| {
        (
            code.clone(),
            sources[at.source].path.clone(),
            message.clone(),
        )
    }
}

/// The text of the line, with single spaces.
fn line(at: &Label, sources: &[Source]) -> String {
    let text = &sources[at.source].text;
    let start = text[..at.span.start].rfind('\n').map_or(0, |p| p + 1);
    // No more than what is needed, as a line can be a whole file.
    let near = text[..at.span.start]
        .char_indices()
        .rev()
        .take(MAX_LINE)
        .last();
    let start = start.max(near.map_or(at.span.start, |c| c.0));
    let line = text[start..].lines().next().unwrap_or("");
    let short: String = line.chars().take(2 * MAX_LINE).collect();
    let words: Vec<_> = short.split_whitespace().collect();
    words.join(" ").chars().take(MAX_LINE).collect()
}

impl Known {
    pub fn new(found: &[Diagnostic], sources: &[Source]) -> Known {
        let mut out = Known::default();
        for d in found {
            let kind = kind(d, sources);
            for at in d.places() {
                let lines = out.places.entry(kind(at)).or_default();
                *lines.entry(line(at, sources)).or_default() += 1;
            }
        }
        out
    }

    /// The findings of the last commit that `reference` and the present one
    /// have in common.
    pub fn since(
        reference: &str,
        paths: &[PathBuf],
        skip: &[PathBuf],
        config: &Config,
    ) -> Result<Known, String> {
        let old = past(paths, skip, reference)?;
        let found = Found {
            // Not compared.
            skipped: BTreeMap::new(),
            ..old.found.clone()
        };
        let site = check_with(found, config, &|p| old.text(p))?;
        Ok(Known::new(&site.diagnostics, &site.sources))
    }

    pub fn len(&self) -> usize {
        self.places.values().flat_map(|l| l.values()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    /// Leaves only what is new. Returns in how many places the others are.
    pub fn leave_out(&self, found: &mut Vec<Diagnostic>, sources: &[Source]) -> usize {
        let mut left = self.places.clone();
        let all = |d: &Diagnostic| d.places().count();
        let before: usize = found.iter().map(all).sum();
        // First those on a line with the same text. Then as many as there
        // were, wherever they are now.
        found.retain_mut(|d| {
            let kind = kind(d, sources);
            d.keep(&mut |at| {
                let n = left
                    .get_mut(&kind(at))
                    .and_then(|l| l.get_mut(&line(at, sources)));
                !n.is_some_and(take)
            })
        });
        let mut rest: BTreeMap<Kind, usize> = left
            .into_iter()
            .map(|(k, l)| (k, l.into_values().sum()))
            .collect();
        found.retain_mut(|d| {
            let kind = kind(d, sources);
            d.keep(&mut |at| !rest.get_mut(&kind(at)).is_some_and(take))
        });
        before - found.iter().map(all).sum::<usize>()
    }

    pub fn to_json(&self) -> Value {
        let each = self.places.iter().flat_map(|((code, file, message), lines)| {
            lines.iter().map(move |(line, count)| {
                json!({ "code": code, "file": file, "message": message, "line": line, "count": count })
            })
        });
        json!({ "version": 1, "findings": each.collect::<Vec<_>>() })
    }

    pub fn from_json(text: &str) -> Result<Known, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if v["version"] != 1 {
            return Err("this is not a file that `--update-baseline` wrote".into());
        }
        let mut out = Known::default();
        for f in v["findings"].as_array().into_iter().flatten() {
            let get = |key: &str| f[key].as_str().map(str::to_string);
            let read = || {
                let kind = (get("code")?, get("file")?, get("message")?);
                let count = usize::try_from(f["count"].as_u64()?).ok()?;
                Some((kind, get("line")?, count))
            };
            let (kind, line, count) = read().ok_or_else(|| format!("cannot read this: {f}"))?;
            let n = out.places.entry(kind).or_default().entry(line).or_default();
            *n = n.saturating_add(count);
        }
        Ok(out)
    }
}

fn take(n: &mut usize) -> bool {
    let some = *n > 0;
    *n = n.saturating_sub(1);
    some
}

#[cfg(test)]
mod tests {
    use super::*;
    use ubis_analysis::check::analyze;

    fn new(before: &str, after: &str) -> Vec<String> {
        let source = |text: &str| Source {
            path: "a.css".into(),
            text: text.into(),
        };
        let (a, b) = (analyze(&[source(before)]), analyze(&[source(after)]));
        let known = Known::new(&a.diagnostics, &[source(before)]);
        let again = Known::from_json(&known.to_json().to_string()).unwrap();
        assert_eq!(again, known);
        let mut found = b.diagnostics;
        let all: usize = found.iter().map(|d| d.places().count()).sum();
        let n = known.leave_out(&mut found, &[source(after)]);
        let left: Vec<String> = found
            .iter()
            .flat_map(|d| {
                d.places()
                    .map(|l| format!("{}@{}", d.code, after[..l.span.start].matches('\n').count()))
            })
            .collect();
        assert_eq!(left.len() + n, all);
        left
    }

    #[test]
    fn only_what_is_new_is_left() {
        let old = ".a { colr: red }\n.b { colr: tan }";
        assert_eq!(new(old, old), [""; 0]);
        assert_eq!(new("", old), ["UB0004@0", "UB0004@1"]);
        // Lines move, and what is next to it changes.
        assert_eq!(new(old, &format!("\n\n.c {{ top: 0 }}\n{old}")), [""; 0]);
        assert_eq!(
            new(old, ".a, .x { colr: red }\r\n.b { colr: tan }"),
            [""; 0]
        );
        // Which one is new, although the message is the same.
        assert_eq!(
            new(old, &format!(".n {{ colr: tan }}\n{old}")),
            ["UB0004@0"]
        );
        assert_eq!(
            new(old, &format!("{old}\n.n {{ colr: tan }}")),
            ["UB0004@2"]
        );
        // Fewer than before.
        assert_eq!(new(old, ".b { colr: tan }"), [""; 0]);
        assert_eq!(new(old, ".b { widht: 1px }"), ["UB0004@0"]);
        let long = format!("{}.a{{colr:red}}é", "é ".repeat(900));
        assert_eq!(new(&long, &format!("x{{}}{long}")), [""; 0]);
    }

    #[test]
    fn other_files_are_refused() {
        for bad in [
            "",
            "[]",
            "{}",
            "{\"version\":2}",
            "{\"version\":1,\"findings\":[{}]}",
        ] {
            assert!(Known::from_json(bad).is_err(), "{bad}");
        }
    }
}
