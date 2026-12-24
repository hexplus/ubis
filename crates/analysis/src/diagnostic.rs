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
        let level = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
        };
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
        for n in &self.notes {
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
            "severity": match self.severity {
                Severity::Error => "error",
                Severity::Warning => "warning",
                Severity::Info => "info",
            },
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
            "notes": self.notes,
            "help": self.help,
        })
    }
}
