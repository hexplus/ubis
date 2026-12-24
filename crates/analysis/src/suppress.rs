//! Findings that people do not want: by a comment next to one, or for a whole
//! project by its code. Neither can hide what stops the compiler.

use crate::codes;
use crate::diagnostic::{Diagnostic, Edit, Label, Severity, Source, distance};
use std::collections::{BTreeMap, HashMap, HashSet};
use ubis_syntax::{Kind, Span, Token, lex};

/// By code; `None` turns it off.
pub type Severities = BTreeMap<String, Option<Severity>>;

const WORD: &str = "ubis-ignore";

/// Read the `severity` of a configuration.
pub fn severity(code: &str, level: &str) -> Result<Option<Severity>, String> {
    let known = codes::find(code).ok_or(format!("there is no finding `{code}`"))?;
    let level = match level {
        "off" => None,
        "info" => Some(Severity::Info),
        "warning" => Some(Severity::Warning),
        "error" => Some(Severity::Error),
        _ => {
            return Err(format!(
                "`{level}` is not one of off, info, warning and error"
            ));
        }
    };
    let stops = known.severity == Severity::Error && code.starts_with("UB1");
    if stops && level != Some(Severity::Error) {
        return Err(format!("{code} stops the compiler, so it stays an error"));
    }
    Ok(level)
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Unused,
    Used,
    /// It speaks of an error that has to stay.
    Refused,
}

/// A comment that asks to ignore something.
struct Ignore {
    /// The comment.
    span: Span,
    codes: Vec<(String, Mark)>,
    reason: bool,
    /// Where findings have to start.
    on: Span,
}

/// Those of one file.
struct Comments {
    /// In the order of the file, and so of the starts of what they are about.
    list: Vec<Ignore>,
    /// The furthest end up to each of them, to find the first that matters.
    reach: Vec<usize>,
    /// `ubis-ignore-file`, by code: which comment, and which of its codes.
    whole: HashMap<String, Vec<(usize, usize)>>,
    /// Those of `whole` that are marked already.
    done: HashSet<String>,
}

impl Comments {
    fn mark(&mut self, code: &str, at: usize, mark: Mark) -> bool {
        let mut hit = false;
        if let Some(places) = self.whole.get(code) {
            hit = true;
            if self.done.insert(code.into()) {
                for (i, k) in places {
                    self.list[*i].codes[*k].1 = mark;
                }
            }
        }
        let start = self.reach.partition_point(|end| *end < at);
        for c in &mut self.list[start..] {
            if c.on.start > at {
                break;
            }
            if c.on.end < at {
                continue;
            }
            for (_, m) in c.codes.iter_mut().filter(|(k, _)| k == code) {
                *m = mark;
                hit = true;
            }
        }
        hit
    }
}

/// Leave out what comments and `levels` say. `sources` are those that the
/// findings are about, the first of which is number `first`. Returns how many
/// findings were left out.
///
/// In what the compiler reports (`compiler`), errors stay. `complete` says that
/// all checks ran, so a comment that did nothing is not needed.
pub fn apply(
    found: &mut Vec<Diagnostic>,
    sources: &[Source],
    first: usize,
    levels: &Severities,
    compiler: bool,
    complete: bool,
) -> usize {
    let mut comments: Vec<Comments> = sources.iter().map(Comments::new).collect();
    let mut left_out = 0;
    // Marks the comments it finds; more than one can speak of a place.
    let mut ignored = |code: &str, l: &Label, mark: Mark| {
        let list = l
            .source
            .checked_sub(first)
            .and_then(|i| comments.get_mut(i));
        list.is_some_and(|c| c.mark(code, l.span.start, mark))
    };
    found.retain_mut(|d| {
        if compiler && d.severity == Severity::Error {
            ignored(d.code, &d.labels[0], Mark::Refused);
            return true;
        }
        if let Some(level) = levels.get(d.code) {
            match level {
                Some(s) => d.severity = *s,
                None => return false,
            }
        }
        if !d.grouped {
            let hit = ignored(d.code, &d.labels[0], Mark::Used);
            left_out += usize::from(hit);
            return !hit;
        }
        // The same mistake elsewhere is not ignored along with this one.
        let text = d.labels[1].text.clone();
        let all = std::mem::take(&mut d.labels).into_iter();
        let mut rest: Vec<Label> = all.chain(std::mem::take(&mut d.more)).collect();
        let before = rest.len();
        rest.retain(|l| !ignored(d.code, l, Mark::Used));
        left_out += before - rest.len();
        let mut rest = rest.into_iter();
        let Some(mut head) = rest.next() else {
            return false;
        };
        head.text.clear();
        d.labels.push(head);
        d.grouped = false;
        rest.for_each(|l| d.also(l.source, l.span, &text));
        true
    });
    let level = |code: &str, usual: Option<Severity>| levels.get(code).copied().unwrap_or(usual);
    for (i, list) in comments.iter().enumerate() {
        for c in &list.list {
            let source = first + i;
            let css = sources[i].path.ends_with(".css");
            let mut say = |code, severity: Option<Severity>, m: String, help: &str| {
                let Some(s) = severity else { return };
                let d = Diagnostic::new(code, s, m, source, c.span).help(help);
                // Without it nothing is different.
                let alone = help.starts_with("remove") && c.codes.len() == 1;
                let edit = Edit {
                    source,
                    span: c.span,
                    text: String::new(),
                };
                found.push(if alone { d.fix(css, vec![edit]) } else { d });
            };
            let nine = level("UB0009", Some(Severity::Warning));
            if c.codes.is_empty() {
                let m = "this ignores nothing, because it names no finding".to_string();
                say(
                    "UB0009",
                    nine,
                    m,
                    "write the code and why: `ubis-ignore UB0004: reason`",
                );
                continue;
            }
            if !c.reason {
                let m = "this gives no reason".to_string();
                say(
                    "UB0010",
                    level("UB0010", None),
                    m,
                    "add it after a colon: `ubis-ignore UB0004: reason`",
                );
            }
            for (code, mark) in &c.codes {
                if codes::find(code).is_none() {
                    let near = codes::CODES.iter().map(|k| (distance(code, k.id), k.id));
                    let help = match near.min() {
                        Some((1, k)) => format!("did you mean `{k}`?"),
                        _ => "docs/diagnostics.md lists all of them".into(),
                    };
                    let m = format!("there is no finding `{code}`");
                    say("UB0009", nine, m, &help);
                } else if *mark == Mark::Refused {
                    let m = format!("{code} is an error here, which cannot be ignored");
                    say(
                        "UB0009",
                        nine,
                        m,
                        "correct it: without that there is no output",
                    );
                } else if *mark == Mark::Unused
                    && complete
                    && !matches!(levels.get(code), Some(None))
                {
                    let m = format!("{code} is not found here, so this ignores nothing");
                    let help = "remove the comment. It counts for its own line if something is \
                                before it, and otherwise for what follows";
                    say("UB0009", nine, m, help);
                }
            }
        }
    }
    left_out
}

impl Comments {
    /// Reads those of a stylesheet, or of anything else.
    fn new(s: &Source) -> Comments {
        let mut out = Comments {
            list: Vec::new(),
            reach: Vec::new(),
            whole: HashMap::new(),
            done: HashSet::new(),
        };
        if s.text.contains(WORD) {
            read(s, &mut out);
        }
        out
    }
}

fn read(s: &Source, out: &mut Comments) {
    let text = s.text.as_str();
    let css = s.path.ends_with(".css");
    let mut comments: Vec<(Span, &str)> = Vec::new();
    let tokens = if css { lex(text).tokens } else { Vec::new() };
    if css {
        for t in tokens.iter().filter(|t| t.kind == Kind::Comment) {
            let body = t.span.of(text).trim_start_matches("/*");
            comments.push((t.span, body.strip_suffix("*/").unwrap_or(body)));
        }
    } else {
        // Languages differ in where comments can be. What looks like one of
        // these in a string does no harm.
        let mut ends: HashMap<&str, usize> = HashMap::new();
        for (at, _) in text.match_indices(WORD) {
            let head = text[..at].trim_end_matches([' ', '\t']);
            let end = [("/*", "*/"), ("<!--", "-->"), ("//", "\n")]
                .iter()
                .find_map(|(open, close)| Some((head.strip_suffix(open)?.len(), *close)));
            let Some((start, close)) = end else { continue };
            // Not searched again if the last one found is still ahead.
            let stop = match ends.get(close) {
                Some(n) if *n >= at => *n,
                _ => text[at..].find(close).map_or(text.len(), |n| at + n),
            };
            ends.insert(close, stop);
            let end = if close == "\n" {
                stop
            } else {
                (stop + close.len()).min(text.len())
            };
            comments.push((Span::new(start, end), &text[at..stop]));
        }
    }
    let asks = |body: &str| body.trim_start().starts_with(WORD);
    comments.retain(|(_, body)| asks(body));
    let lines: Vec<usize> = text.match_indices('\n').map(|(i, _)| i).collect();
    // Consecutive comments are about the same, so this goes backwards.
    let mut next: Option<(Span, Span)> = None;
    let mut list = Vec::new();
    for (span, body) in comments.into_iter().rev() {
        let body = &body.trim()[WORD.len()..];
        let (whole, body) = match body.strip_prefix("-file") {
            Some(b) => (true, b),
            None => (false, body),
        };
        let (names, reason) = body.split_once(':').unwrap_or((body, ""));
        let names = names.split([' ', ',', '\t', '\r', '\n']);
        let on = target(text, &lines, span, next, css.then_some(&tokens));
        next = Some((span, on));
        list.push((
            whole,
            Ignore {
                span,
                codes: names
                    .filter(|w| !w.is_empty())
                    .map(|w| (w.to_string(), Mark::Unused))
                    .collect(),
                reason: !reason.trim().is_empty(),
                on,
            },
        ));
    }
    for (whole, mut i) in list.into_iter().rev() {
        if whole {
            for (k, (code, _)) in i.codes.iter().enumerate() {
                let at = (out.list.len(), k);
                out.whole.entry(code.clone()).or_default().push(at);
            }
            // Nothing starts between the end and the start of the same place.
            i.on = Span::new(i.on.start + 1, i.on.start);
        }
        let reach = out.reach.last().copied().unwrap_or(0).max(i.on.end);
        out.reach.push(reach);
        out.list.push(i);
    }
}

/// What a comment is about: its own line if there is something before it, and
/// otherwise what follows, which is at least a line, and in markup a whole tag.
/// `next` is the comment after this one, with what that is about. Stylesheets
/// come with their `tokens`; `lines` are the ends of all lines.
fn target(
    text: &str,
    lines: &[usize],
    comment: Span,
    next: Option<(Span, Span)>,
    tokens: Option<&Vec<Token>>,
) -> Span {
    let space = [' ', '\t', '\r', '\n'];
    let line = |at: usize| {
        let i = lines.partition_point(|n| *n < at);
        i.checked_sub(1).map_or(0, |i| lines[i] + 1)
    };
    let stop = |at: usize| {
        let i = lines.partition_point(|n| *n < at);
        lines.get(i).copied().unwrap_or(text.len())
    };
    // JSX writes a comment as `{/* ... */}`.
    let mut ends = space.to_vec();
    if tokens.is_none() {
        ends.extend(['{', '}']);
    }
    let before = text[..comment.start].trim_end_matches(|c| c != '\n' && ends.contains(&c));
    // Another one may be there; then both are about what follows.
    let alone = before.is_empty() || before.ends_with('\n') || {
        let line = line(before.len());
        ["/*", "<!--"].iter().any(|o| {
            let first = before[line..].trim_start_matches(&ends[..]);
            first
                .strip_prefix(o)
                .is_some_and(|c| c.trim_start().starts_with(WORD))
        })
    };
    if !alone {
        return Span::new(line(before.len()), stop(comment.end));
    }
    let rest = text[comment.end..].trim_start_matches(&ends[..]);
    let at = text.len() - rest.len();
    if let Some((c, on)) = next
        && c.start == at
    {
        return on;
    }
    let end = match tokens {
        Some(t) => {
            let i = t.partition_point(|t| t.span.start < at);
            let end = t[i..]
                .iter()
                .find(|t| matches!(t.kind, Kind::Semicolon | Kind::Open('{') | Kind::Bad));
            end.map_or(text.len(), |t| t.span.start)
        }
        None => tag(text, at),
    };
    Span::new(at, end.max(stop(at)))
}

/// Longer tags count only up to here.
const MAX_TAG: usize = 20_000;

/// The end of a start tag. Strings and braces in it can contain a `>`.
fn tag(text: &str, at: usize) -> usize {
    if !text[at..].starts_with('<') {
        return at;
    }
    let (mut quote, mut depth) = (None, 0usize);
    for (i, c) in text[at..].char_indices() {
        match (quote, c) {
            (Some(q), _) if q == c => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'' | '`') => quote = Some(c),
            (None, '{') => depth += 1,
            (None, '}') => depth = depth.saturating_sub(1),
            (None, '>') if depth == 0 => return at + i,
            _ if i > MAX_TAG => return at + i,
            _ => {}
        }
    }
    at // broken: only the line
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is left of findings with code UB0004 at every `X`.
    fn left(path: &str, text: &str) -> Vec<String> {
        let source = Source {
            path: path.into(),
            text: text.into(),
        };
        let mut found: Vec<_> = text
            .match_indices('X')
            .map(|(i, _)| Diagnostic::new("UB0004", Severity::Warning, "x", 0, Span::new(i, i + 1)))
            .collect();
        apply(&mut found, &[source], 0, &Severities::new(), true, true);
        let line = |d: &Diagnostic| ubis_syntax::locate(text, d.labels[0].span.start).0;
        found
            .iter()
            .map(|d| format!("{}@{}", d.code, line(d)))
            .collect()
    }

    #[test]
    fn where_a_comment_counts() {
        for (path, text, expected) in [
            (
                "a.css",
                "X;\n/* ubis-ignore UB0004: old */\nX;\nX;",
                "UB0004@1 UB0004@4",
            ),
            ("a.css", "X; /* ubis-ignore UB0004: old */\nX;", "UB0004@2"),
            (
                "a.css",
                "/* ubis-ignore UB0004 */\n\na:\n X;\nX",
                "UB0004@5",
            ),
            // Several in a row.
            (
                "a.css",
                "/* ubis-ignore UB0004 */\n/* ubis-ignore UB0005 */\nX",
                "UB0009@2",
            ),
            (
                "a.css",
                "/* ubis-ignore-file UB0004: vendor */\nX\nX\nX",
                "",
            ),
            ("a.css", "a: '/* ubis-ignore UB0004 */' X", "UB0004@1"),
            // The same name in the next rule is another finding.
            (
                "a.css",
                "/* ubis-ignore UB0004 */\n.a {\n X }",
                "UB0004@3 UB0009@1",
            ),
            (
                "a.html",
                "<!-- ubis-ignore UB0004: x -->\n<b\n a='>'\n X>\n<b X>",
                "UB0004@5",
            ),
            (
                "a.tsx",
                "{/* ubis-ignore UB0004: x */}\n<b\n a={() => 1}\n X>\nX",
                "UB0004@5",
            ),
            // Trailing ones inside of what an earlier one is about.
            (
                "a.css",
                "/* ubis-ignore UB0005 */\na /* ubis-ignore UB0004 */\n X X\n;",
                "UB0004@3 UB0004@3 UB0009@1 UB0009@2",
            ),
            ("a.ts", "// ubis-ignore UB0004: x\nX\nX", "UB0004@3"),
            ("a.ts", "X // ubis-ignore UB0004: x\nX", "UB0004@2"),
            ("a.ts", "ubis-ignore UB0004\nX", "UB0004@2"),
            // Nothing to ignore, no code, no such code.
            ("a.css", "/* ubis-ignore UB0004: x */\na", "UB0009@1"),
            ("a.css", "/* ubis-ignore */\nX", "UB0004@2 UB0009@1"),
            ("a.css", "/* ubis-ignore UB004 */\nX", "UB0004@2 UB0009@1"),
        ] {
            assert_eq!(left(path, text).join(" "), expected, "{text}");
        }
    }

    #[test]
    fn one_place_of_several() {
        let text = "X /* ubis-ignore UB0004: a */\nX\nX\nX\nX";
        let source = Source {
            path: "a.css".into(),
            text: text.into(),
        };
        let mut d = Diagnostic::new("UB0004", Severity::Warning, "x", 0, Span::new(0, 1));
        for (i, _) in text.match_indices("\nX") {
            d.also(0, Span::new(i + 1, i + 2), "here too");
        }
        assert_eq!(d.said(), ["and in 2 more places"]);
        let mut found = vec![d];
        let none = Severities::new();
        assert_eq!(apply(&mut found, &[source], 0, &none, false, true), 1);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].labels.len(), 3);
        assert_eq!(found[0].said(), ["and in 1 more place"]);
        assert!(found[0].labels[0].text.is_empty());
    }

    #[test]
    fn what_stops_the_compiler_stays() {
        let source = Source {
            path: "a.ubis.css".into(),
            text: "/* ubis-ignore UB1201: no */\nX".into(),
        };
        let error = Diagnostic::new("UB1201", Severity::Error, "x", 0, Span::new(29, 30));
        let mut found = vec![error.clone()];
        let mut levels = Severities::new();
        levels.insert("UB1201".into(), None);
        let all = [source];
        assert_eq!(apply(&mut found, &all, 0, &levels, true, false), 0);
        assert_eq!(found[0].severity, Severity::Error);
        assert_eq!(found[1].code, "UB0009");
        // Elsewhere an error is a finding like others.
        found = vec![error];
        assert_eq!(
            apply(&mut found, &all, 0, &Severities::new(), false, true),
            1
        );

        assert!(severity("UB1101", "off").is_err());
        assert!(severity("UB9999", "off").is_err());
        assert!(severity("UB4001", "loud").is_err());
        assert_eq!(severity("UB4001", "warning"), Ok(Some(Severity::Warning)));
    }

    #[test]
    fn reasons_can_be_required() {
        let source = Source {
            path: "a.css".into(),
            text: "/* ubis-ignore UB0004 */\nX".into(),
        };
        let mut levels = Severities::new();
        levels.insert("UB0010".into(), Some(Severity::Error));
        let d = Diagnostic::new("UB0004", Severity::Warning, "x", 0, Span::new(25, 26));
        let mut found = vec![d];
        apply(&mut found, &[source], 0, &levels, false, true);
        assert_eq!((found.len(), found[0].code), (1, "UB0010"));
    }
}
