//! Names that scripts take from CSS Modules, as in `styles.title`.

use super::Values;
use super::lexer::*;
use super::links::{Taken, statement};
use super::roles::*;
use ubis_syntax::Span;

/// One use of a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub name: String,
    /// Without quotes.
    pub span: Span,
    /// As it is written after `from`.
    pub module: String,
    /// How the script calls it: `styles.title`
    pub shown: String,
}

/// What every object has, and what `import * as` adds.
const ALWAYS: [&str; 8] = [
    "default",
    "constructor",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
];

impl Values<'_> {
    /// The names that a file takes from stylesheets whose path ends like this.
    /// Only where the variable certainly is the import, and not another one of
    /// the same name.
    pub fn members(&self, file: usize, ending: &str) -> Vec<Member> {
        let mut out = Vec::new();
        if !self.files[file].text.contains(ending) {
            return out;
        }
        let Some(code) = self.code(file) else {
            return out;
        };
        let t = self.tokens(file, &code);
        for (i, token) in t.all().iter().enumerate() {
            if token.kind != Kind::Text || t.before(i, 1) != "from" {
                continue;
            }
            let module = &t.src[token.start + 1..token.end - 1];
            if !module.ends_with(ending) {
                continue;
            }
            for taken in statement(&t, i - 1) {
                let names = match taken {
                    Taken::Names(names) => names,
                    Taken::Space(name) => vec![("default".into(), name)],
                    _ => continue,
                };
                for (there, here) in names {
                    if there == "default" {
                        self.of_object(file, &t, &here, module, &mut out);
                    } else if let Some(span) = place(&t, i, &there) {
                        out.push(Member {
                            shown: there.clone(),
                            name: there,
                            span,
                            module: module.into(),
                        });
                    }
                }
            }
        }
        out
    }

    fn of_object(&self, file: usize, t: &Tokens, local: &str, module: &str, out: &mut Vec<Member>) {
        let Some(known) = self.meaning(file, local) else {
            return;
        };
        if !matches!(known.meanings[..], [Meaning::Import { .. }]) {
            return;
        }
        for &at in &known.used {
            let dot = t.text(at + 1);
            let open = if dot == "?." { at + 2 } else { at + 1 };
            let (i, span) = if t.text(open) == "[" {
                match (t.all().get(open + 1), t.text(open + 2)) {
                    (Some(s), "]") if s.kind == Kind::Text => {
                        (open + 2, Span::new(s.start + 1, s.end - 1))
                    }
                    _ => continue,
                }
            } else if matches!(dot, "." | "?.") && t.kind(at + 2) == Some(Kind::Word) {
                let s = t.all()[at + 2];
                (at + 2, Span::new(s.start, s.end))
            } else {
                continue;
            };
            let name = span.of(t.src);
            // Written, not read; or text with an escape.
            let odd = t.text(i + 1) == "=" || name.contains('\\');
            if odd || ALWAYS.contains(&name) {
                continue;
            }
            out.push(Member {
                name: name.into(),
                span,
                module: module.into(),
                shown: t.src[t.all()[at].start..t.all()[i].end].into(),
            });
        }
    }
}

/// Where the import whose address is at `from` names this.
fn place(t: &Tokens, from: usize, name: &str) -> Option<Span> {
    let close = from.checked_sub(2)?;
    let open = t.open_of(close)?;
    let found = (open + 1..close).find(|i| t.text(*i) == name)?;
    let s = t.all()[found];
    Some(Span::new(s.start, s.end))
}
