//! Whether the parts of a value go together, by the grammars of the
//! specifications. `tools/gen-grammar.mjs` leaves out those of properties for
//! which a browser takes something else.
//!
//! This only says no. Whatever is not clear counts as right.

use crate::grammar_data::{NODES, ROOTS, TYPES};
use crate::validity::{is_color, is_color_function};
use std::collections::HashMap;
use ubis_syntax::{Kind as Tok, Token};

/// A value is described by a tree of these. The numbers are places in `NODES`.
pub enum Node {
    Word(&'static str),
    Sign(char),
    /// Not written where one of its neighbors is left out.
    Comma,
    Basic(Kind, f64, f64),
    /// What is between the parentheses.
    Function(&'static str, u16),
    /// One after the other.
    Row(&'static [u16]),
    /// All of them, in any order.
    All(&'static [u16]),
    /// At least one of them, in any order.
    Some(&'static [u16]),
    One(&'static [u16]),
    /// How often: the most is 0 if there is no limit. With commas between?
    Times(u16, u32, u32, bool),
    /// A place in `TYPES`.
    Type(u16),
    Anything,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Number,
    Integer,
    Length,
    Percentage,
    Time,
    Angle,
    Flex,
    Resolution,
    Zero,
    Str,
    Ident,
    /// One that an author chose.
    Name,
    Dashed,
    Color,
    Url,
}

/// Longer values are not looked at. Places in one are the bits of a number.
const MAX_TOKENS: usize = 63;
/// More steps are not worth it. Usual values take less than a hundred.
const MAX_STEPS: usize = 20_000;

/// The first part that does not fit into the grammar of a property, as a place
/// in `tokens`; their number if something is missing at the end. `tokens` are
/// without white space.
pub fn misfit(property: &str, tokens: &[&Token], src: &str) -> Option<usize> {
    if tokens.len() > MAX_TOKENS {
        return None;
    }
    let root = ROOTS.binary_search_by_key(&property, |r| r.0).ok()?;
    // Browsers take some values that end with a sign.
    let sign = |t: &&&Token| matches!(t.kind, Tok::Comma | Tok::Delim('/'));
    if tokens.first().filter(sign).is_some() || tokens.last().filter(sign).is_some() {
        return None;
    }
    let mut m = Matcher {
        ends: closing(tokens)?,
        tokens,
        src,
        known: HashMap::new(),
        steps: 0,
        lost: false,
        furthest: 0,
    };
    let all = 1 << tokens.len();
    let ends = m.after(ROOTS[root].1, 0);
    if ends & all != 0 || m.lost {
        return None;
    }
    // Where the longest right value stops, everything after it is too much.
    let longest = ends.checked_ilog2().map_or(0, |b| b as usize);
    Some(m.furthest.max(longest))
}

/// For each part that opens something, where it is closed. `None` if a value
/// has what is not understood here.
fn closing(tokens: &[&Token]) -> Option<Vec<usize>> {
    let mut out = vec![0; tokens.len()];
    let mut open = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        match &t.kind {
            // For one browser, or a function of an author.
            Tok::Function(f) if f.starts_with('-') => return None,
            Tok::Ident(w) if w.starts_with('-') && !w.starts_with("--") => return None,
            Tok::Function(_) | Tok::Open(_) => open.push(i),
            Tok::Close(_) => out[open.pop()?] = i,
            Tok::Bad | Tok::Other | Tok::Semicolon | Tok::AtKeyword(_) => return None,
            _ => {}
        }
    }
    open.is_empty().then_some(out)
}

struct Matcher<'t> {
    tokens: &'t [&'t Token],
    src: &'t str,
    ends: Vec<usize>,
    /// Where a node that begins at a place can end, as bits. `None` while that
    /// is being found out.
    known: HashMap<(u16, usize), Option<u64>>,
    steps: usize,
    /// It is not known if the value is right.
    lost: bool,
    furthest: usize,
}

impl Matcher<'_> {
    fn after(&mut self, node: u16, at: usize) -> u64 {
        self.steps += 1;
        if self.lost || self.steps > MAX_STEPS {
            self.lost = true;
            return 0;
        }
        match self.known.get(&(node, at)) {
            Some(Some(ends)) => return *ends,
            // A type that begins with itself.
            Some(None) => {
                self.lost = true;
                return 0;
            }
            None => {}
        }
        self.known.insert((node, at), None);
        let ends = self.find(node, at);
        self.known.insert((node, at), Some(ends));
        ends
    }

    /// The same from each of these places.
    fn after_each(&mut self, node: u16, places: u64) -> u64 {
        let mut out = 0;
        let mut left = places;
        while left != 0 {
            out |= self.after(node, left.trailing_zeros() as usize);
            left &= left - 1;
        }
        out
    }

    fn one(&mut self, at: usize, fits: bool, to: usize) -> u64 {
        if fits {
            return 1 << to;
        }
        self.furthest = self.furthest.max(at);
        0
    }

    fn find(&mut self, node: u16, at: usize) -> u64 {
        let token = self.tokens.get(at).map(|t| &t.kind);
        match &NODES[node as usize] {
            Node::Word(w) => {
                let fits = matches!(token, Some(Tok::Ident(x)) if x.eq_ignore_ascii_case(w));
                self.one(at, fits, at + 1)
            }
            Node::Sign(c) => {
                let fits = match token {
                    Some(Tok::Delim(x) | Tok::Open(x) | Tok::Close(x)) => x == c,
                    Some(Tok::Comma) => *c == ',',
                    Some(Tok::Colon) => *c == ':',
                    _ => false,
                };
                self.one(at, fits, at + 1)
            }
            Node::Comma => {
                let edge = |t: Option<&Tok>| {
                    matches!(
                        t,
                        None | Some(
                            Tok::Comma
                                | Tok::Function(_)
                                | Tok::Open(_)
                                | Tok::Close(_)
                                | Tok::Delim('/')
                        )
                    )
                };
                if token == Some(&Tok::Comma) {
                    return 1 << (at + 1);
                }
                let before = at.checked_sub(1).map(|i| &self.tokens[i].kind);
                let fits = edge(before) || matches!(token, None | Some(Tok::Close(_)));
                self.one(at, fits, at)
            }
            Node::Basic(kind, least, most) => {
                let end = match token {
                    Some(Tok::Function(_)) => self.ends[at] + 1,
                    _ => at + 1,
                };
                let fits = token.is_some() && self.basic(*kind, *least, *most, at);
                self.one(at, fits, end)
            }
            Node::Function(name, inside) => {
                if !matches!(token, Some(Tok::Function(f)) if f.eq_ignore_ascii_case(name)) {
                    return self.one(at, false, at);
                }
                let close = self.ends[at];
                let ends = self.after(*inside, at + 1);
                // Without arguments, too.
                self.one(close, ends & (1 << close) != 0, close + 1)
            }
            Node::Row(list) => {
                let mut places = 1 << at;
                for n in *list {
                    places = self.after_each(*n, places);
                    if places == 0 {
                        break;
                    }
                }
                places
            }
            Node::One(list) => list.iter().fold(0, |all, n| all | self.after(*n, at)),
            Node::All(list) => self.unordered(list, at, true),
            Node::Some(list) => self.unordered(list, at, false),
            Node::Times(term, least, most, commas) => {
                let mut out = if *least == 0 { 1 << at } else { 0 };
                let mut places = 1 << at;
                let mut seen = 0;
                let mut n = 0;
                while places != 0 && (*most == 0 || n < *most) {
                    if n > 0 && *commas {
                        places = self.commas(places);
                    }
                    places = self.after_each(*term, places);
                    n += 1;
                    if n >= *least {
                        out |= places;
                        // What was there before only leads to the same again.
                        places &= !seen;
                        seen |= places;
                    }
                }
                out
            }
            Node::Type(t) => self.after(TYPES[*t as usize], at),
            Node::Anything => {
                self.lost = true;
                0
            }
        }
    }

    fn commas(&mut self, places: u64) -> u64 {
        let mut out = 0;
        for i in 0..self.tokens.len() {
            if places & (1 << i) != 0 {
                out |= self.one(i, self.tokens[i].kind == Tok::Comma, i + 1);
            }
        }
        out
    }

    /// Terms in any order, each at most once.
    fn unordered(&mut self, list: &[u16], at: usize, all: bool) -> u64 {
        if list.len() > 16 {
            self.lost = true;
            return 0;
        }
        // Which terms are used, and the places after them.
        let mut open: HashMap<u32, u64> = HashMap::from([(0, 1 << at)]);
        let mut out = 0;
        for _ in 0..list.len() {
            let mut next: HashMap<u32, u64> = HashMap::new();
            for (used, places) in &open {
                for (i, n) in list.iter().enumerate() {
                    if used & (1 << i) != 0 {
                        continue;
                    }
                    let ends = self.after_each(*n, *places);
                    if ends != 0 {
                        *next.entry(used | 1 << i).or_default() |= ends;
                    }
                }
                if self.lost {
                    return 0;
                }
            }
            if !all {
                out |= next.values().fold(0, |a, b| a | b);
            }
            open = next;
        }
        if all {
            out = open.values().fold(0, |a, b| a | b);
        }
        out
    }

    fn basic(&mut self, kind: Kind, least: f64, most: f64, at: usize) -> bool {
        let numeric = |k: Kind| {
            matches!(
                k,
                Kind::Number
                    | Kind::Integer
                    | Kind::Length
                    | Kind::Percentage
                    | Kind::Time
                    | Kind::Angle
                    | Kind::Flex
                    | Kind::Resolution
            )
        };
        let within = |n: f64| least <= n && n <= most;
        let token = self.tokens[at];
        match &token.kind {
            Tok::Number(n) => match kind {
                Kind::Number => within(*n),
                Kind::Integer => within(*n) && n.fract() == 0.0,
                // Which of them take a zero without a unit is known elsewhere.
                Kind::Length | Kind::Zero | Kind::Angle => *n == 0.0,
                _ => false,
            },
            Tok::Percentage => {
                // The number is not in the token. Only its sign matters.
                let negative = token.span.of(self.src).starts_with('-');
                kind == Kind::Percentage && (least < 0.0 || !negative)
            }
            Tok::Dimension(n, unit) => kind == unit_kind(unit) && within(*n),
            Tok::String(_) => kind == Kind::Str,
            Tok::Url(_) => kind == Kind::Url,
            Tok::Hash(..) => kind == Kind::Color,
            Tok::Ident(w) => {
                let w = w.to_ascii_lowercase();
                match kind {
                    Kind::Ident => true,
                    Kind::Dashed => w.starts_with("--"),
                    Kind::Name => !matches!(&*w, "inherit" | "initial" | "unset" | "default"),
                    Kind::Color => is_color(&w),
                    _ => false,
                }
            }
            Tok::Function(f) => match kind {
                Kind::Color => is_color_function(&f.to_ascii_lowercase()),
                Kind::Url => ["url", "src"].iter().any(|u| f.eq_ignore_ascii_case(u)),
                Kind::Integer => self.math(at) & bit(Kind::Number) != 0,
                k if numeric(k) => self.math(at) & bit(k) != 0,
                _ => false,
            },
            _ => false,
        }
    }

    /// What the function at this place can be, as bits of `Kind`: 0 if it is not
    /// math.
    fn math(&self, at: usize) -> u32 {
        let Some(Tok::Function(f)) = self.tokens.get(at).map(|t| &t.kind) else {
            return 0;
        };
        match &*f.to_ascii_lowercase() {
            "calc" | "min" | "max" | "clamp" | "round" | "mod" | "rem" | "abs" | "hypot" => {}
            "sin" | "cos" | "tan" | "pow" | "sqrt" | "log" | "exp" | "sign" | "progress"
            | "sibling-index" | "sibling-count" => return bit(Kind::Number),
            "asin" | "acos" | "atan" | "atan2" => return bit(Kind::Angle),
            // Its own grammar says where they can be.
            "anchor" | "anchor-size" | "calc-size" | "calc-mix" | "random" | "random-item" => {
                return u32::MAX;
            }
            _ => return 0,
        }
        let mut out = 0;
        for i in at + 1..self.ends[at] {
            match &self.tokens[i].kind {
                Tok::Percentage => out |= bit(Kind::Percentage),
                Tok::Dimension(_, u) => out |= bit(unit_kind(u)),
                Tok::Function(_) => match self.math(i) {
                    0 => return u32::MAX,
                    k => out |= k & !bit(Kind::Number),
                },
                // `1px / 1em` is a number.
                Tok::Delim('/') => {
                    let next = self.tokens.get(i + 1).map(|t| &t.kind);
                    if !matches!(next, Some(Tok::Number(_))) {
                        return u32::MAX;
                    }
                }
                _ => {}
            }
        }
        if out == 0 { bit(Kind::Number) } else { out }
    }
}

fn bit(kind: Kind) -> u32 {
    1 << kind as u32
}

fn unit_kind(unit: &str) -> Kind {
    match &*unit.to_ascii_lowercase() {
        "s" | "ms" => Kind::Time,
        "deg" | "rad" | "grad" | "turn" => Kind::Angle,
        "fr" => Kind::Flex,
        "dpi" | "dpcm" | "dppx" | "x" => Kind::Resolution,
        _ => Kind::Length,
    }
}
