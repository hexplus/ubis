use crate::source_map::Origin;
use serde_json::{Value, json};
use ubis_syntax::{Span, locate};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub path: String,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

impl Severity {
    pub fn name(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
        }
    }
}

/// How much the finding rests on: see `docs/cascade-model.md`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confidence {
    /// Follows from the modeled semantics.
    Proven,
    /// Depends on DOM shape, state, or CSS outside the model.
    Possible,
}

#[derive(Clone, Debug)]
pub struct Label {
    /// Index into the source list.
    pub source: usize,
    pub span: Span,
    pub text: String,
    /// Another place of the same mistake; see [`Diagnostic::also`].
    pub again: bool,
    /// Where a compiler took it from, if a source map says so.
    pub origin: Option<Origin>,
}

/// Text to put in the place of other text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    /// Index into the source list.
    pub source: usize,
    pub span: Span,
    pub text: String,
}

/// Edits that belong together. See `docs/corrections.md`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fix {
    /// Browsers show the same as before. Otherwise it brings back what was
    /// probably meant, and pages change.
    pub safe: bool,
    pub edits: Vec<Edit>,
}

#[derive(Clone, Debug)]
pub struct Diagnostic {
    /// Stable identifier, listed in `docs/diagnostics.md`.
    pub code: &'static str,
    pub severity: Severity,
    pub confidence: Confidence,
    pub message: String,
    /// The first label is the primary location.
    pub labels: Vec<Label>,
    /// The same mistake in more places than are shown.
    pub more: Vec<Label>,
    pub notes: Vec<String>,
    pub help: Option<String>,
    /// A name at the first label, and what was probably meant.
    pub typo: Option<(String, String)>,
    /// What else would correct it; ask [`Diagnostic::correction`].
    pub fix: Option<Fix>,
}

impl Diagnostic {
    pub fn new(
        code: &'static str,
        severity: Severity,
        message: impl Into<String>,
        source: usize,
        span: Span,
    ) -> Self {
        Diagnostic {
            code,
            severity,
            confidence: Confidence::Proven,
            message: message.into(),
            labels: vec![Label {
                source,
                span,
                text: String::new(),
                again: false,
                origin: None,
            }],
            more: Vec::new(),
            notes: Vec::new(),
            help: None,
            typo: None,
            fix: None,
        }
    }

    pub fn possible(mut self) -> Self {
        self.confidence = Confidence::Possible;
        self
    }

    pub fn label(mut self, source: usize, span: Span, text: impl Into<String>) -> Self {
        self.labels.push(Label {
            source,
            span,
            text: text.into(),
            again: false,
            origin: None,
        });
        self
    }

    /// Another place of the same mistake. Three are shown, and the rest counted.
    pub fn also(&mut self, source: usize, span: Span, text: &str) {
        let list = if self.places().count() < 3 {
            &mut self.labels
        } else {
            &mut self.more
        };
        list.push(Label {
            source,
            span,
            text: text.into(),
            again: true,
            origin: None,
        });
    }

    /// Where the mistake is: one place, or all of them.
    pub fn places(&self) -> impl Iterator<Item = &Label> {
        let rest = self.labels[1..].iter().chain(&self.more);
        self.labels[..1].iter().chain(rest.filter(|l| l.again))
    }

    /// The finding as if one place were the only one, for each that is wanted.
    pub fn each(&self, wanted: &mut dyn FnMut(&Label) -> bool, then: &mut dyn FnMut(&Diagnostic)) {
        let mut one = self.clone();
        one.more.clear();
        let mut first = true;
        one.labels
            .retain(|l| std::mem::take(&mut first) || !l.again);
        for at in self.places().filter(|l| wanted(l)) {
            one.labels[0] = Label {
                text: String::new(),
                again: false,
                ..at.clone()
            };
            then(&one);
        }
    }

    /// Leaves out places. `false` if none is left.
    pub fn keep(&mut self, wanted: &mut dyn FnMut(&Label) -> bool) -> bool {
        let list = std::mem::take(&mut self.labels).into_iter();
        let list = list.chain(std::mem::take(&mut self.more)).enumerate();
        // What explains it, such as the declaration that wins, holds for all.
        let (places, about): (Vec<_>, Vec<_>) = list.partition(|(i, l)| *i == 0 || l.again);
        let mut places = places.into_iter().map(|p| p.1).filter(|l| wanted(l));
        let Some(mut head) = places.next() else {
            return false;
        };
        let rest: Vec<Label> = places.collect();
        head.text.clear();
        head.again = false;
        self.labels.push(head);
        self.labels.extend(about.into_iter().map(|a| a.1));
        rest.iter()
            .for_each(|l| self.also(l.source, l.span, &l.text));
        true
    }

    /// The notes, and how many places are not shown.
    pub fn said(&self) -> Vec<String> {
        let mut out = self.notes.clone();
        match self.more.len() {
            0 => {}
            1 => out.push("and in 1 more place".into()),
            n => out.push(format!("and in {n} more places")),
        }
        out
    }

    pub fn note(mut self, text: impl Into<String>) -> Self {
        self.notes.push(text.into());
        self
    }

    pub fn help(mut self, text: impl Into<String>) -> Self {
        self.help = Some(text.into());
        self
    }

    pub fn typo(mut self, wrong: &str, right: &str) -> Self {
        self.typo = Some((wrong.into(), right.into()));
        self
    }

    pub fn fix(mut self, safe: bool, edits: Vec<Edit>) -> Self {
        self.fix = Some(Fix { safe, edits });
        self
    }

    /// The edits that correct it in all its places, if one can be named.
    pub fn correction(&self, sources: &[Source]) -> Option<Fix> {
        let mut fix = match (&self.fix, &self.typo) {
            (Some(f), _) => f.clone(),
            (None, Some((wrong, right))) => {
                let edit = |l: &Label| {
                    let at = find_name(l.span.of(&sources[l.source].text), wrong)?;
                    let start = l.span.start + at;
                    Some(Edit {
                        source: l.source,
                        span: Span::new(start, start + wrong.len()),
                        text: right.clone(),
                    })
                };
                Fix {
                    safe: false,
                    edits: self.places().filter_map(edit).collect(),
                }
            }
            _ => return None,
        };
        if self.fix.is_some() {
            // Some places may have been ignored since.
            let mut kept: Vec<_> = self
                .places()
                .map(|l| (l.source, l.span.start, l.span.end))
                .collect();
            kept.sort_unstable();
            fix.edits.retain(|e| {
                let after = kept.partition_point(|k| (k.0, k.1) <= (e.source, e.span.start));
                let place = after.checked_sub(1).map(|i| kept[i]);
                place.is_some_and(|(source, _, end)| source == e.source && e.span.start < end)
            });
        }
        (!fix.edits.is_empty()).then_some(fix)
    }

    pub fn render(&self, sources: &[Source]) -> String {
        let level = self.severity.name();
        let sure = match self.confidence {
            Confidence::Proven => "",
            Confidence::Possible => " (possible)",
        };
        let mut out = format!("{level}[{}]{sure}: {}\n", self.code, self.message);
        for l in &self.labels {
            let s = &sources[l.source];
            let at = l.span.start;
            let (line, col) = locate(&s.text, at);
            // In a long line, such as a minified file, from the place itself.
            let start = match s.text[..at].rfind('\n').map_or(0, |p| p + 1) {
                line if at - line > 200 => at,
                line => line,
            };
            let text = s.text[start..].lines().next().unwrap_or("").trim();
            let short: String = text.chars().take(90).collect();
            out += &format!("  --> {}:{line}:{col}  {short}", s.path);
            if !l.text.is_empty() {
                out += &format!("  ({})", l.text);
            }
            out.push('\n');
            if let Some(o) = &l.origin {
                let text = o.text.as_deref().unwrap_or("");
                out += format!("      from {o}  {text}").trim_end();
                out.push('\n');
            }
        }
        for n in self.said() {
            out += &format!("  note: {n}\n");
        }
        if let Some(h) = &self.help {
            out += &format!("  help: {h}\n");
        }
        out
    }

    pub fn to_json(&self, sources: &[Source]) -> Value {
        json!({
            "code": self.code,
            "severity": self.severity.name(),
            "confidence": match self.confidence {
                Confidence::Proven => "proven",
                Confidence::Possible => "possible",
            },
            "message": self.message,
            "locations": self.labels.iter().chain(&self.more).map(|l| {
                let s = &sources[l.source];
                let (line, column) = locate(&s.text, l.span.start);
                json!({
                    "file": s.path, "line": line, "column": column,
                    "start": l.span.start, "end": l.span.end, "label": l.text,
                    "origin": l.origin.as_ref().map(Origin::to_json),
                })
            }).collect::<Vec<_>>(),
            "notes": self.notes,
            "help": self.help,
            "fix": self.correction(sources).map(|f| json!({
                "kind": if f.safe { "safe" } else { "suggested" },
                "edits": f.edits.iter().map(|e| json!({
                    "file": sources[e.source].path,
                    "start": e.span.start, "end": e.span.end, "text": e.text,
                })).collect::<Vec<_>>(),
            })),
        })
    }
}

/// Position of a name, not as part of a longer one.
fn find_name(text: &str, name: &str) -> Option<usize> {
    let part = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    let alone =
        |i: &usize| !text[..*i].ends_with(part) && !text[i + name.len()..].starts_with(part);
    let first = text.match_indices(name).map(|(i, _)| i).find(alone);
    // As it was written, where the finding says it in small letters.
    first.or_else(|| {
        let lower = text.to_ascii_lowercase();
        lower.match_indices(name).map(|(i, _)| i).find(alone)
    })
}

/// Add "did you mean" when something close exists.
pub fn suggest<'a>(d: Diagnostic, name: &str, known: impl Iterator<Item = &'a str>) -> Diagnostic {
    // Of two that are as close, people get the first letter right more often.
    let start = name.chars().next();
    let best = known.map(|k| (distance(name, k), k.chars().next() != start, k));
    match best.min() {
        // Something has to be the same.
        Some((n, _, k)) if n <= 2.max(name.len() / 4) && n < name.chars().count() => {
            d.typo(name, k).help(format!("did you mean `{k}`?"))
        }
        _ => d,
    }
}

/// Edits between two names, counting swapped neighbours as one.
pub fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut rows = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            rows[i][j] = if i == 0 || j == 0 {
                i + j
            } else {
                let swap = i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1];
                let change = rows[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]);
                let best = change.min(rows[i - 1][j] + 1).min(rows[i][j - 1] + 1);
                if swap {
                    best.min(rows[i - 2][j - 2] + 1)
                } else {
                    best
                }
            };
        }
    }
    rows[a.len()][b.len()]
}
