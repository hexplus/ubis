//! Conditional group rules: can two sets of conditions hold together?

use crate::Tri;

/// One enclosing condition, e.g. `@media (min-width: 40px)`.
#[derive(Clone, Debug, PartialEq)]
pub struct Condition {
    /// At-rule name plus whitespace-normalised prelude; identity.
    pub text: String,
    /// Conjunction of understood media terms; `None` when any part of the
    /// condition is outside the model.
    pub terms: Option<Vec<Term>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Term {
    /// Bounds are `(value, inclusive)`.
    Range {
        feature: String,
        unit: String,
        low: Option<(f64, bool)>,
        high: Option<(f64, bool)>,
    },
    /// A feature with exactly one value at a time.
    Discrete { feature: String, value: String },
}

/// Can both hold at once, given that each one holds in some environment?
pub fn compatible(a: &[Condition], b: &[Condition]) -> Tri {
    let mut terms: Vec<&Term> = Vec::new();
    for c in a.iter().chain(b) {
        if let Some(t) = &c.terms {
            for t in t {
                if terms.iter().any(|u| excludes(t, u)) {
                    return Tri::No;
                }
                terms.push(t);
            }
        }
    }
    if implies(a, b) || implies(b, a) {
        return Tri::Yes;
    }
    let understood = |cs: &[Condition]| cs.iter().all(|c| c.terms.is_some());
    if !understood(a) || !understood(b) {
        return Tri::Unknown;
    }
    // Pairwise-compatible intervals on one axis have a common point, and
    // different features are treated as independent only when units agree.
    for (i, t) in terms.iter().enumerate() {
        for u in &terms[i + 1..] {
            if let (
                Term::Range {
                    feature: f,
                    unit: x,
                    ..
                },
                Term::Range {
                    feature: g,
                    unit: y,
                    ..
                },
            ) = (t, u)
                && f == g
                && x != y
            {
                return Tri::Unknown;
            }
        }
    }
    Tri::Yes
}

/// Every condition of `b` is textually one of `a`'s, so `a` implies `b`.
pub fn implies(a: &[Condition], b: &[Condition]) -> bool {
    b.iter().all(|c| a.iter().any(|d| d.text == c.text))
}

fn excludes(a: &Term, b: &Term) -> bool {
    match (a, b) {
        (
            Term::Range {
                feature: f,
                unit: x,
                low: l1,
                high: h1,
            },
            Term::Range {
                feature: g,
                unit: y,
                low: l2,
                high: h2,
            },
        ) => f == g && x == y && (empty(*l1, *h2) || empty(*l2, *h1)),
        (
            Term::Discrete {
                feature: f,
                value: v,
            },
            Term::Discrete {
                feature: g,
                value: w,
            },
        ) => f == g && v != w,
        _ => false,
    }
}

fn empty(low: Option<(f64, bool)>, high: Option<(f64, bool)>) -> bool {
    match (low, high) {
        (Some((l, li)), Some((h, hi))) => l > h || (l == h && !(li && hi)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn width(low: Option<(f64, bool)>, high: Option<(f64, bool)>, unit: &str) -> Vec<Condition> {
        vec![Condition {
            text: format!("{low:?}{high:?}{unit}"),
            terms: Some(vec![Term::Range {
                feature: "width".into(),
                unit: unit.into(),
                low,
                high,
            }]),
        }]
    }

    #[test]
    fn ranges() {
        let up = width(Some((600.0, true)), None, "px");
        let below = width(None, Some((600.0, false)), "px");
        let upto = width(None, Some((600.0, true)), "px");
        let em = width(None, Some((30.0, true)), "em");
        assert_eq!(compatible(&up, &below), Tri::No);
        assert_eq!(compatible(&up, &upto), Tri::Yes);
        assert_eq!(compatible(&up, &em), Tri::Unknown);
        assert_eq!(compatible(&up, &[]), Tri::Yes);
    }

    #[test]
    fn opaque_conditions_are_unknown_unless_shared() {
        let o = |t: &str| {
            vec![Condition {
                text: t.into(),
                terms: None,
            }]
        };
        assert_eq!(compatible(&o("a"), &o("b")), Tri::Unknown);
        assert_eq!(compatible(&o("a"), &o("a")), Tri::Yes);
        assert_eq!(compatible(&o("a"), &[]), Tri::Yes);
    }
}
