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
    /// The same mistake in more places than are shown. Then every label is
    /// such a place too; see [`Diagnostic::also`].
    pub more: Vec<Label>,
    pub grouped: bool,
    pub notes: Vec<String>,
    pub help: Option<String>,
    /// A name at the first label, and what was probably meant.
    pub typo: Option<(String, String)>,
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
            }],
            more: Vec::new(),
            grouped: false,
            notes: Vec::new(),
            help: None,
            typo: None,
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
        });
        self
    }

    /// Another place of the same mistake. Three are shown, and the rest counted.
    pub fn also(&mut self, source: usize, span: Span, text: &str) {
        self.grouped = true;
        let list = if self.labels.len() < 3 {
            &mut self.labels
        } else {
            &mut self.more
        };
        list.push(Label {
            source,
            span,
            text: text.into(),
        });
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
            let start = s.text[..at].rfind('\n').map_or(0, |p| p + 1);
            let text = s.text[start..].lines().next().unwrap_or("").trim();
            let short: String = text.chars().take(90).collect();
            out += &format!("  --> {}:{line}:{col}  {short}", s.path);
            if !l.text.is_empty() {
                out += &format!("  ({})", l.text);
            }
            out.push('\n');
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
            "locations": self.labels.iter().map(|l| {
                let s = &sources[l.source];
                let (line, column) = locate(&s.text, l.span.start);
                json!({
                    "file": s.path, "line": line, "column": column,
                    "start": l.span.start, "end": l.span.end, "label": l.text,
                })
            }).collect::<Vec<_>>(),
            "notes": self.said(),
            "help": self.help,
        })
    }
}

/// Add "did you mean" when something close exists.
pub fn suggest<'a>(d: Diagnostic, name: &str, known: impl Iterator<Item = &'a str>) -> Diagnostic {
    // Of two that are as close, people get the first letter right more often.
    let start = name.chars().next();
    let best = known.map(|k| (distance(name, k), k.chars().next() != start, k));
    match best.min() {
        Some((n, _, k)) if n <= 2.max(name.len() / 4) => {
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
