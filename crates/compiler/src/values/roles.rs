//! What a name is where it stands.

use super::code::*;
use super::lexer::*;

/// What a name stands for.
#[derive(Clone, Debug)]
pub(super) enum Meaning {
    /// Declared or assigned with what follows this place.
    Value(usize),
    /// Declared without a value.
    Nothing,
    /// The parenthesis of a function's parameters.
    Function(usize),
    /// A parameter of the function whose parameters start here, and which.
    Parameter(usize, usize),
    /// Every value in the list or table that follows this place.
    Each(usize),
    /// The places or names of those values.
    Index(usize),
    /// Part of another value, as in `const { a: { b = 1 } } = c`.
    Part {
        whole: Box<Meaning>,
        steps: Vec<Step>,
        /// The other name in `const [value, set] = …`.
        second: Second,
    },
    /// A property of the component that the file is, by this name.
    Property(String),
    /// The names and values of an `enum`, from its brace.
    Enum(usize),
    /// `name` is `default` for the default export, and `*` for all of them.
    Import {
        name: String,
        from: String,
    },
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Second {
    None,
    Name(String),
    Unknown,
}

/// One level of a pattern.
#[derive(Clone, Debug)]
pub(super) enum Step {
    /// The property, and the value to use when there is none.
    Key(Key, Option<usize>),
    /// All properties but these.
    Rest(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Key {
    Name(String),
    Any,
}

pub(super) enum Role {
    /// Not the variable: a property, or a name in an object.
    Other,
    Used,
    /// `export { name as … }`: the name that others see.
    Exported(String),
    Declared {
        meaning: Meaning,
        constant: bool,
        /// The name that others see.
        exported: Option<String>,
    },
    /// The value starts here.
    Assigned(usize),
    /// In a way that is not followed.
    Changed,
    /// Perhaps another variable of the same name.
    Unclear,
}

#[derive(Clone, Copy)]
pub(super) struct Tokens<'a> {
    pub src: &'a str,
    pub file: &'a File,
}

/// These come before parentheses that are no parameters.
const CONTROL: [&str; 14] = [
    "if", "while", "switch", "for", "with", "return", "typeof", "await", "in", "of", "case", "new",
    "delete", "void",
];

pub(super) fn compares(op: &str) -> bool {
    matches!(op, "==" | "===" | "!=" | "!==" | "<=" | ">=" | "<" | ">")
}

impl<'a> Tokens<'a> {
    pub fn all(&self) -> &'a [Token] {
        &self.file.tokens
    }

    /// The text of a token, but nothing for strings.
    pub fn text(&self, i: usize) -> &'a str {
        match self.all().get(i) {
            Some(t) if t.kind != Kind::Text && t.kind != Kind::Chunk => &self.src[t.start..t.end],
            _ => "",
        }
    }

    pub fn before(&self, i: usize, n: usize) -> &'a str {
        i.checked_sub(n).map_or("", |i| self.text(i))
    }

    pub fn kind(&self, i: usize) -> Option<Kind> {
        self.all().get(i).map(|t| t.kind)
    }

    fn start(&self, i: usize) -> Option<usize> {
        self.all().get(i).map(|t| t.start)
    }

    pub fn role(&self, i: usize) -> Role {
        let (before, after) = (self.before(i, 1), self.text(i + 1));
        if matches!(before, "." | "?.") {
            return Role::Other;
        }
        let region = self.start(i).and_then(|at| self.file.region(at));
        match region.map(|r| r.head) {
            Some(Head::Unknown) => return Role::Unclear,
            Some(Head::Writes) => return Role::Changed,
            _ => {}
        }
        if let Some(root) = self.file.roots.get(&i) {
            return Role::Declared {
                meaning: root_meaning(*root),
                constant: true,
                exported: None,
            };
        }
        let exported = |n: usize| {
            let default = self.before(i, n) == "default" && self.before(i, n + 1) == "export";
            if default {
                Some("default".to_string())
            } else {
                (self.before(i, n) == "export").then(|| self.text(i).to_string())
            }
        };
        match before {
            "const" | "let" | "var" => {
                let meaning = match after {
                    "=" => self.start(i + 2).map(Meaning::Value),
                    ":" => Some(match self.after_type(i + 2) {
                        Some(at) => Meaning::Value(at),
                        None => Meaning::Nothing,
                    }),
                    "of" => self.start(i + 2).map(Meaning::Each),
                    "in" => self.start(i + 2).map(Meaning::Index),
                    _ => Some(Meaning::Nothing),
                };
                return match meaning {
                    // `const enum A {}`
                    _ if self.text(i) == "enum" => Role::Other,
                    Some(meaning) => Role::Declared {
                        meaning,
                        constant: before == "const",
                        exported: exported(2),
                    },
                    None => Role::Unclear,
                };
            }
            "function" => {
                let is_async = self.before(i, 2) == "async";
                let exported = exported(if is_async { 3 } else { 2 });
                let open = match after {
                    "<" => self.after_generics(i + 1),
                    _ => Some(i + 1),
                };
                let open = open.filter(|o| self.text(*o) == "(");
                return match open.and_then(|o| self.start(o)) {
                    Some(open) => Role::Declared {
                        meaning: Meaning::Function(open),
                        constant: false,
                        exported,
                    },
                    None => Role::Unclear,
                };
            }
            "import" if after == "from" => return self.import(i + 2, "default"),
            "import" if after == "," => {
                // `import a, { b } from "c"`
                let close = match self.text(i + 2) {
                    "{" => self.file.close(i + 2),
                    "*" => Some(i + 4),
                    _ => None,
                };
                return match close.filter(|c| self.text(c + 1) == "from") {
                    Some(c) => self.import(c + 2, "default"),
                    None => Role::Unclear,
                };
            }
            "as" if self.before(i, 2) == "*" && after == "from" => {
                return self.import(i + 2, "*");
            }
            "enum" if after == "{" => {
                return match self.start(i + 1) {
                    Some(open) => Role::Declared {
                        meaning: Meaning::Enum(open),
                        constant: true,
                        exported: exported(if self.before(i, 2) == "const" { 3 } else { 2 }),
                    },
                    None => Role::Unclear,
                };
            }
            "type" if self.before(i, 2) == "import" && after == "from" => return Role::Other,
            // Names of types are not variables.
            "type" | "interface" if matches!(after, "=" | "{" | "extends" | "<") => {
                return Role::Other;
            }
            "import" | "class" | "type" | "interface" | "enum" | "namespace" | "infer" => {
                return Role::Unclear;
            }
            "default" if self.before(i, 2) == "export" => {
                let whole =
                    matches!(after, ";" | "") || self.all().get(i + 1).is_some_and(|t| t.line);
                if whole {
                    return Role::Exported("default".into());
                }
            }
            "++" | "--" => return Role::Changed,
            "*" if self.before(i, 2) == "function" => return Role::Unclear,
            _ => {}
        }
        if matches!(after, "++" | "--") {
            return Role::Changed;
        }
        if after == "=>" {
            return Role::Declared {
                meaning: match self.start(i) {
                    Some(at) => Meaning::Parameter(at, 0),
                    None => Meaning::Unknown,
                },
                constant: false,
                exported: None,
            };
        }
        if after == "=" && self.in_tag(i) {
            return Role::Other;
        }
        // `$: tone = …` in Svelte.
        if self.file.language == Language::Svelte
            && (before, self.before(i, 2), after) == (":", "$", "=")
        {
            return Role::Declared {
                meaning: self.start(i + 2).map_or(Meaning::Unknown, Meaning::Value),
                constant: false,
                exported: None,
            };
        }
        if matches!(before, "(" | "," | "{" | "[" | ":" | "..." | "as") {
            match self.listed(i, before, after) {
                Role::Used => {}
                role => return role,
            }
            if before == "("
                && matches!(after, "of" | "in")
                && matches!(self.before(i, 2), "for" | "await")
            {
                return Role::Unclear;
            }
        }
        match after {
            "=" | "&&=" | "||=" | "??=" => self.start(i + 2).map_or(Role::Unclear, Role::Assigned),
            a if a.ends_with('=') && !compares(a) => Role::Changed,
            _ => Role::Used,
        }
    }

    /// Is this word one of a text between tags? No code has two names in a row.
    pub fn is_prose(&self, i: usize) -> bool {
        let keyword = |w: &str| {
            CONTROL.contains(&w)
                || [
                    "of",
                    "in",
                    "as",
                    "is",
                    "do",
                    "else",
                    "let",
                    "var",
                    "const",
                    "yield",
                    "throw",
                    "export",
                    "default",
                    "extends",
                    "function",
                    "class",
                    "async",
                    "static",
                    "instanceof",
                    "satisfies",
                    "from",
                    "import",
                ]
                .contains(&w)
        };
        let name = |k: usize| self.kind(k) == Some(Kind::Word) && !keyword(self.text(k));
        let line = |k: usize| self.all().get(k).is_some_and(|t| t.line);
        let before = i > 0 && name(i - 1) && !line(i);
        let after = name(i + 1) && !line(i + 1);
        let end = self.text(i + 1) == "<" && self.text(i + 2) == "/";
        before || after || end
    }

    /// Is this the name of an attribute, as in `<Button tone={tone}>`?
    pub fn in_tag(&self, i: usize) -> bool {
        self.tag_of(i).is_some()
    }

    /// The name of the tag in whose attributes a token stands.
    pub fn tag_of(&self, i: usize) -> Option<usize> {
        let mut k = i;
        while let Some(p) = k.checked_sub(1).filter(|p| i - p < 500) {
            let t = &self.all()[p];
            k = match t.kind {
                Kind::Close => self.open_of(p)?,
                Kind::Word | Kind::Text => p,
                Kind::Op if matches!(self.text(p), "=" | "-" | "." | ":") => p,
                Kind::Op => {
                    let tag = self.text(p) == "<" && self.kind(p + 1) == Some(Kind::Word);
                    return (tag && p + 1 < i).then_some(p + 1);
                }
                _ => return None,
            };
        }
        None
    }

    /// The bracket that this one closes.
    pub fn open_of(&self, close: usize) -> Option<usize> {
        self.file.open(close)
    }

    /// After a `:` in a declaration: the place after the `=`.
    fn after_type(&self, from: usize) -> Option<usize> {
        let mut depth = 0;
        for i in from..(from + 200).min(self.all().len()) {
            match self.kind(i) {
                Some(Kind::Open) => depth += 1,
                Some(Kind::Close) => depth -= 1,
                _ => {}
            }
            match self.text(i) {
                "=" if depth == 0 => return self.start(i + 1),
                ";" if depth == 0 => return None,
                "const" | "let" | "var" | "function" if depth == 0 => return None,
                _ if depth < 0 => return None,
                _ => {}
            }
        }
        None
    }

    /// The token after `<A, B<C>>`, if it is no more than names and strings.
    pub fn after_generics(&self, open: usize) -> Option<usize> {
        let mut depth = 0;
        let mut i = open;
        while i < open + 120 {
            match self.text(i) {
                "<" => depth += 1,
                ">" => depth -= 1,
                ">>" => depth -= 2,
                "," | "." | "|" | "&" | "[" | "]" | "{" | "}" | ":" | ";" | "?" | "=" => {}
                _ if matches!(self.kind(i)?, Kind::Word | Kind::Text | Kind::Number) => {}
                _ => return None,
            }
            i += 1;
            if depth == 0 {
                return Some(i);
            }
        }
        None
    }

    /// The token before `<A, B>` when this one closes it.
    fn before_generics(&self, close: usize) -> Option<usize> {
        (close.saturating_sub(120)..close)
            .rev()
            .filter(|i| self.text(*i) == "<")
            .find(|i| self.after_generics(*i) == Some(close + 1))
            .and_then(|i| i.checked_sub(1))
    }

    /// What is called with the parenthesis at `open`.
    pub fn callee(&self, open: usize) -> Option<usize> {
        let mut k = open.checked_sub(1)?;
        if matches!(self.text(k), ">" | ">>") {
            k = self.before_generics(k)?;
        }
        (self.kind(k)? == Kind::Word && !CONTROL.contains(&self.text(k))).then_some(k)
    }

    fn import(&self, from: usize, name: &str) -> Role {
        match self.all().get(from) {
            Some(t) if t.kind == Kind::Text => Role::Declared {
                meaning: Meaning::Import {
                    name: name.to_string(),
                    from: self.src[t.start + 1..t.end - 1].to_string(),
                },
                constant: true,
                exported: None,
            },
            _ => Role::Unclear,
        }
    }

    /// Inside brackets: a parameter, part of a pattern, or just used?
    fn listed(&self, i: usize, before: &str, after: &str) -> Role {
        let around = self.file.around(i);
        // `const a = 1, b = 2`
        if before == "," {
            let from = around.map_or(0, |o| o + 1);
            let mut start = None;
            let mut exported = false;
            for k in (from..i).rev().take(MAX_LENGTH) {
                if self.file.around(k) == around
                    && matches!(self.text(k), ";" | "const" | "let" | "var" | "import" | "")
                    && self.kind(k) != Some(Kind::Text)
                {
                    start = Some(self.text(k));
                    exported = self.before(k, 1) == "export";
                    break;
                }
            }
            if let Some(kind @ ("const" | "let" | "var")) = start {
                let meaning = match after {
                    "=" => self.start(i + 2).map(Meaning::Value),
                    ":" => Some(
                        self.after_type(i + 2)
                            .map_or(Meaning::Nothing, Meaning::Value),
                    ),
                    _ if kind != "const" => Some(Meaning::Nothing),
                    _ => None,
                };
                return match meaning {
                    Some(meaning) => Role::Declared {
                        meaning,
                        constant: false,
                        exported: exported.then(|| self.text(i).to_string()),
                    },
                    None => Role::Unclear,
                };
            }
        }
        let Some(open) = around else {
            return Role::Used;
        };
        match self.text(open) {
            "(" => {
                if self.before(open, 1) == "catch" {
                    return Role::Unclear;
                }
                if !self.parameters(open) || matches!(before, ":" | "as") {
                    return Role::Used;
                }
                if before == "..." {
                    return Role::Unclear;
                }
                self.declared(self.parameter(open, i))
            }
            "{" => {
                let import = self.before(open, 1) == "import"
                    || (self.before(open, 1) == "type" && self.before(open, 2) == "import")
                    || (self.before(open, 1) == "," && self.before(open, 3) == "import");
                if import {
                    let from = self.file.close(open).filter(|c| self.text(c + 1) == "from");
                    let Some(from) = from.map(|c| c + 2) else {
                        return Role::Unclear;
                    };
                    return match (before, after) {
                        (_, "as") => Role::Other,
                        ("as", _) => self.import(from, &self.exported_as(i - 2)),
                        _ if self.text(i) == "type" => Role::Other,
                        (_, "," | "}") => self.import(from, self.text(i)),
                        _ => Role::Unclear,
                    };
                }
                if self.before(open, 1) == "export" {
                    // From another file, or a name for others.
                    let other = self
                        .file
                        .close(open)
                        .is_none_or(|c| self.text(c + 1) == "from");
                    return match (before, after) {
                        _ if other => Role::Other,
                        ("as", _) => Role::Other,
                        (_, "as") => Role::Exported(self.exported_as(i + 2)),
                        _ => Role::Exported(self.text(i).to_string()),
                    };
                }
                if before == "as" {
                    return Role::Used;
                }
                if before != ":" && before != "..." && after == ":" {
                    return Role::Other;
                }
                if self.pattern(open) {
                    self.in_pattern(i)
                } else {
                    Role::Used
                }
            }
            "[" if before != "as" && self.pattern(open) => self.in_pattern(i),
            _ => Role::Used,
        }
    }

    /// A name in `import` or `export` braces, which may be a string.
    fn exported_as(&self, i: usize) -> String {
        self.all().get(i).map_or(String::new(), |t| {
            self.src[t.start..t.end]
                .trim_matches(['"', '\''])
                .to_string()
        })
    }

    fn declared(&self, meaning: Meaning) -> Role {
        Role::Declared {
            meaning,
            constant: false,
            exported: None,
        }
    }

    /// The parameter in which a token of the outermost level stands.
    fn parameter(&self, open: usize, i: usize) -> Meaning {
        let commas = (open + 1..i)
            .filter(|c| self.file.around(*c) == Some(open) && self.text(*c) == ",")
            .count();
        Meaning::Parameter(self.all()[open].start, commas)
    }

    /// A name in a pattern: from what, and which part of it.
    fn in_pattern(&self, i: usize) -> Role {
        let mut steps: Vec<Step> = Vec::new();
        let mut fine = true;
        // The name first, then the brackets around it.
        let mut part = i;
        loop {
            let Some(open) = self.file.around(part) else {
                return Role::Unclear;
            };
            let Some(close) = self.file.close(open) else {
                return Role::Unclear;
            };
            match self.step(open, part) {
                Some(step) => steps.push(step),
                None => fine = false,
            }
            let mut second = Second::None;
            if self.text(open) == "[" {
                let other: Vec<usize> = (open + 1..close)
                    .filter(|k| self.file.around(*k) == Some(open) && self.text(*k) != ",")
                    .collect();
                second = match other[..] {
                    [_] => Second::None,
                    [a, b] if part == a && self.kind(b) == Some(Kind::Word) => {
                        Second::Name(self.text(b).to_string())
                    }
                    [a, b] if part == b && self.kind(a) == Some(Kind::Word) => {
                        Second::Name(self.text(a).to_string())
                    }
                    _ => Second::Unknown,
                };
            }
            part = open;
            let whole = |at: Option<usize>, make: fn(usize) -> Meaning| at.map(make);
            let root = self.file.roots.get(&open).map(|r| root_meaning(*r));
            let before = self.before(open, 1);
            let base = match (root, before) {
                (Some(root), _) => Some(root),
                (None, "const" | "let" | "var") => match self.text(close + 1) {
                    "=" => whole(self.start(close + 2), Meaning::Value),
                    ":" => whole(self.after_type(close + 2), Meaning::Value),
                    "of" => whole(self.start(close + 2), Meaning::Each),
                    _ => None,
                },
                _ => {
                    let outer = self.file.around(open);
                    match outer.map(|o| (o, self.text(o))) {
                        Some((o, "(")) if self.parameters(o) && self.before(o, 1) != "catch" => {
                            // `(…: { tone: Tone })` is a type.
                            if before == ":" {
                                return Role::Other;
                            }
                            matches!(before, "(" | ",").then(|| self.parameter(o, open))
                        }
                        Some((_, "{" | "[")) => continue,
                        _ => None,
                    }
                }
            };
            let Some(base) = base.filter(|_| fine) else {
                return Role::Unclear;
            };
            steps.reverse();
            let exported = (!before.is_empty() && self.before(open, 2) == "export")
                .then(|| self.text(i).to_string());
            return Role::Declared {
                meaning: Meaning::Part {
                    whole: Box::new(base),
                    steps,
                    second,
                },
                constant: before == "const",
                exported,
            };
        }
    }

    /// What the part of a pattern at this token takes from the whole.
    fn step(&self, open: usize, part: usize) -> Option<Step> {
        let end = match self.kind(part)? {
            Kind::Open => self.file.close(part)? + 1,
            _ => part + 1,
        };
        let before = self.before(part, 1);
        let default = match self.text(end) {
            "," | "}" | "]" => None,
            "=" => Some(self.start(end + 1)?),
            _ => return None,
        };
        if self.text(open) == "[" {
            if !matches!(before, "[" | ",") {
                return None;
            }
            let commas = (open + 1..part)
                .filter(|c| self.file.around(*c) == Some(open) && self.text(*c) == ",");
            return Some(Step::Key(Key::Name(commas.count().to_string()), default));
        }
        let key = match before {
            "{" | "," if self.kind(part)? == Kind::Word => Key::Name(self.text(part).to_string()),
            "..." => {
                let siblings = (open + 1..part).filter(|k| {
                    self.file.around(*k) == Some(open) && matches!(self.before(*k, 1), "{" | ",")
                });
                let mut names = Vec::new();
                for k in siblings {
                    if self.kind(k)? == Kind::Word {
                        names.push(self.text(k).to_string());
                    }
                }
                return Some(Step::Rest(names));
            }
            ":" => {
                let key = part.checked_sub(2)?;
                if self.text(key) == "]" {
                    Key::Any
                } else if !matches!(self.before(key, 1), "{" | ",") {
                    return None;
                } else {
                    self.key(key)?
                }
            }
            _ => return None,
        };
        Some(Step::Key(key, default))
    }

    /// The name of a property as it is written.
    pub fn key(&self, i: usize) -> Option<Key> {
        let t = self.all().get(i)?;
        key(self.src, t)
    }

    /// Are these the parentheses of a function's parameters?
    pub fn parameters(&self, open: usize) -> bool {
        let Some(close) = self.file.close(open) else {
            return true;
        };
        if CONTROL.contains(&self.before(open, 1)) && self.before(open, 2) != "." {
            return self.text(close + 1) == "=>";
        }
        if self.before(open, 1) == "function" || self.before(open, 2) == "function" {
            return true;
        }
        match self.text(close + 1) {
            "=>" | "{" => true,
            // The type of the result, or the end of `a ? f(b) : c`.
            ":" => (close + 2..close + 60)
                .take_while(|i| !matches!(self.text(*i), ";" | "," | ")"))
                .any(|i| matches!(self.text(i), "=>" | "{")),
            _ => false,
        }
    }

    /// Do these brackets give names to parts of something?
    pub fn pattern(&self, open: usize) -> bool {
        if self.file.roots.contains_key(&open) {
            return true;
        }
        let Some(close) = self.file.close(open) else {
            return true;
        };
        let before = self.before(open, 1);
        if matches!(before, "const" | "let" | "var") {
            return true;
        }
        let index = self.text(open) == "["
            && open > 0
            && (self.kind(open - 1) == Some(Kind::Close)
                || (self.kind(open - 1) == Some(Kind::Word) && !CONTROL.contains(&before)));
        if index {
            return false;
        }
        if self.text(close + 1) == "=" {
            return true;
        }
        if !matches!(before, "(" | "," | "{" | "[" | ":" | "...") {
            return false;
        }
        match self.file.around(open) {
            // `{ [key]: value }`
            Some(outer)
                if self.text(open) == "["
                    && self.text(outer) == "{"
                    && matches!(before, "{" | ",") =>
            {
                false
            }
            Some(outer) => match self.text(outer) {
                "(" => {
                    self.parameters(outer)
                        || matches!(self.before(outer, 1), "for" | "await" | "catch")
                }
                _ => self.pattern(outer),
            },
            None => false,
        }
    }
}

pub(super) fn key(src: &str, t: &Token) -> Option<Key> {
    let text = &src[t.start..t.end];
    match t.kind {
        Kind::Word | Kind::Number => Some(Key::Name(text.to_string())),
        Kind::Text if !text.contains('\\') => Some(Key::Name(text[1..text.len() - 1].to_string())),
        _ => None,
    }
}

fn root_meaning(root: Root) -> Meaning {
    match root {
        Root::Value(at) => Meaning::Value(at),
        Root::Each(at) => Meaning::Each(at),
        Root::Index(at) => Meaning::Index(at),
        Root::Unknown => Meaning::Unknown,
    }
}
