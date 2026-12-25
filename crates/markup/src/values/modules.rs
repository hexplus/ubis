//! Names that scripts take from CSS Modules, as in `styles.title`.

use super::lexer::*;
use super::links::{Taken, statement};
use super::roles::*;
use super::{Name, Values};
use std::rc::Rc;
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

/// A place that may take any name, as in `styles[name]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub span: Span,
    pub module: String,
}

type Found = (Vec<Member>, Vec<Open>);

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
        self.members_and_open(file, ending).0
    }

    /// Also where the script does something else with the object.
    pub fn members_and_open(&self, file: usize, ending: &str) -> Found {
        let mut out = (Vec::new(), Vec::new());
        if !self.files[file].text.contains(ending) {
            return out;
        }
        let Some(code) = self.code(file) else {
            return out;
        };
        let t = self.tokens(file, &code);
        for (i, token) in t.all().iter().enumerate() {
            if token.kind != Kind::Text || token.end - token.start < 2 {
                continue;
            }
            let span = Span::new(token.start + 1, token.end - 1);
            let module = span.of(t.src);
            if !module.ends_with(ending) {
                continue;
            }
            let elsewhere = Open {
                span,
                module: module.into(),
            };
            let taken = match (t.before(i, 1), t.before(i, 2)) {
                ("from", _) => statement(&t, i - 1),
                ("(", "require" | "import") => vec![Taken::Unknown],
                _ => continue,
            };
            for taken in taken {
                let (names, space) = match taken {
                    Taken::Names(names) => (names, false),
                    Taken::Space(name) => (vec![("default".into(), name)], true),
                    // Where it goes from here is not followed.
                    _ => {
                        out.1.push(elsewhere.clone());
                        continue;
                    }
                };
                for (there, here) in names {
                    if there == "default" {
                        self.of_object(file, &t, &here, module, space, &mut out);
                    } else if let Some(span) = place(&t, i, &there) {
                        out.0.push(Member {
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

    /// `space` if it is `* as local`, which has the object as `default` too.
    fn of_object(
        &self,
        file: usize,
        t: &Tokens,
        local: &str,
        module: &str,
        space: bool,
        out: &mut Found,
    ) {
        let open = |span: Span| Open {
            span,
            module: module.into(),
        };
        let known = self.meaning(file, local);
        let imported = |n: &&Rc<Name>| matches!(n.meanings[..], [Meaning::Import { .. }]);
        let Some(known) = known.as_ref().filter(imported) else {
            let at = t.src.find(module).unwrap_or(0);
            out.1.push(open(Span::new(at, at + module.len())));
            return;
        };
        for &used in &known.used {
            let whole = space && t.text(used + 1) == "." && t.text(used + 2) == "default";
            let at = if whole { used + 2 } else { used };
            let own = t.all()[used];
            let own = open(Span::new(own.start, own.end));
            let dot = t.text(at + 1);
            let open = if dot == "?." { at + 2 } else { at + 1 };
            let (i, span) = if t.text(open) == "[" {
                match (t.all().get(open + 1), t.text(open + 2)) {
                    (Some(s), "]") if s.kind == Kind::Text => {
                        (open + 2, Span::new(s.start + 1, s.end - 1))
                    }
                    _ => {
                        out.1.push(own);
                        continue;
                    }
                }
            } else if matches!(dot, "." | "?.") && t.kind(at + 2) == Some(Kind::Word) {
                let s = t.all()[at + 2];
                (at + 2, Span::new(s.start, s.end))
            } else {
                out.1.push(own);
                continue;
            };
            let name = span.of(t.src);
            // Written, not read; or text with an escape.
            let odd = t.text(i + 1) == "=" || name.contains('\\');
            if odd || ALWAYS.contains(&name) {
                continue;
            }
            out.0.push(Member {
                name: name.into(),
                span,
                module: module.into(),
                shown: t.src[t.all()[used].start..t.all()[i].end].into(),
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
