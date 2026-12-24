//! Which of two competing declarations wins, following css-cascade-6 §2.1
//! restricted to author styles: importance, layer, specificity, scoping
//! proximity, order.

use crate::selector::Specificity;
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layer {
    Unlayered,
    /// Position in the final layer order; a layer's own rules rank after the
    /// rules of its sublayers.
    Ranked(u32),
    /// The layer's position cannot be known statically (for example it is
    /// first named inside `@media`). The number only identifies the layer.
    Unordered(u32),
    /// Not in a rule, but in the `style` attribute of the element.
    Attached,
}

/// Where a rule stands with respect to `@scope`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Proximity {
    /// Outside any scope, which counts as infinitely far away.
    Unscoped,
    /// Steps from the element up to the root of the innermost scope.
    Steps(u32),
    /// In a scope, but how near its root is depends on the document.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Precedence {
    pub important: bool,
    pub layer: Layer,
    pub specificity: Option<Specificity>,
    /// Compared after specificity.
    pub proximity: Proximity,
    /// Position in the concatenated stylesheet.
    pub order: u32,
}

/// The first criterion that separated two declarations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Criterion {
    Importance,
    Attached,
    Layer,
    Specificity,
    Proximity,
    Order,
}

impl Criterion {
    pub fn as_str(self) -> &'static str {
        match self {
            Criterion::Importance => "importance",
            Criterion::Attached => "being in a rule and not in the `style` attribute",
            Criterion::Layer => "layer order",
            Criterion::Specificity => "specificity",
            Criterion::Proximity => "`@scope`, which comes before source order",
            Criterion::Order => "source order",
        }
    }
}

/// `Greater` means `a` wins. `None`: the model cannot decide.
pub fn compare(a: &Precedence, b: &Precedence) -> Option<(Ordering, Criterion)> {
    if a.important != b.important {
        return Some((a.important.cmp(&b.important), Criterion::Importance));
    }
    // Also over layers, and also if both are important.
    if (a.layer == Layer::Attached) != (b.layer == Layer::Attached) {
        let o = (a.layer == Layer::Attached).cmp(&(b.layer == Layer::Attached));
        return Some((o, Criterion::Attached));
    }
    if a.layer != b.layer {
        let rank = |l: Layer| match l {
            Layer::Unlayered => Some(u32::MAX),
            Layer::Ranked(n) => Some(n),
            Layer::Unordered(_) | Layer::Attached => None,
        };
        let mut o = match (a.layer, b.layer) {
            // Unlayered styles come last whatever the layer order is.
            (Layer::Unlayered, _) => Ordering::Greater,
            (_, Layer::Unlayered) => Ordering::Less,
            (x, y) => rank(x)?.cmp(&rank(y)?),
        };
        if a.important {
            o = o.reverse();
        }
        return Some((o, Criterion::Layer));
    }
    let (sa, sb) = (a.specificity?, b.specificity?);
    if sa != sb {
        return Some((sa.cmp(&sb), Criterion::Specificity));
    }
    let nearer = match (a.proximity, b.proximity) {
        (Proximity::Unscoped, Proximity::Unscoped) => Ordering::Equal,
        (Proximity::Unscoped, _) => Ordering::Less,
        (_, Proximity::Unscoped) => Ordering::Greater,
        (Proximity::Steps(x), Proximity::Steps(y)) => y.cmp(&x),
        _ => return None,
    };
    if nearer != Ordering::Equal {
        return Some((nearer, Criterion::Proximity));
    }
    Some((a.order.cmp(&b.order), Criterion::Order))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(important: bool, layer: Layer, s: (u32, u32, u32), order: u32) -> Precedence {
        Precedence {
            important,
            layer,
            specificity: Some(Specificity(s.0, s.1, s.2)),
            proximity: Proximity::Unscoped,
            order,
        }
    }

    #[test]
    fn layers_invert_for_important() {
        let (lo, hi, un) = (Layer::Ranked(0), Layer::Ranked(1), Layer::Unlayered);
        let win = |a, b| compare(&a, &b).unwrap();
        let s = (0, 1, 0);
        assert_eq!(
            win(p(false, hi, s, 0), p(false, lo, (1, 0, 0), 1)),
            (Ordering::Greater, Criterion::Layer)
        );
        assert_eq!(
            win(p(true, hi, s, 0), p(true, lo, s, 1)),
            (Ordering::Less, Criterion::Layer)
        );
        assert_eq!(
            win(p(false, un, s, 0), p(false, hi, s, 1)).0,
            Ordering::Greater
        );
        assert_eq!(win(p(true, un, s, 0), p(true, hi, s, 1)).0, Ordering::Less);
        assert_eq!(
            win(p(true, lo, s, 0), p(false, un, s, 1)),
            (Ordering::Greater, Criterion::Importance)
        );
    }

    #[test]
    fn unknown_inputs_do_not_produce_a_winner() {
        let a = p(false, Layer::Unordered(1), (0, 1, 0), 0);
        let b = p(false, Layer::Ranked(1), (0, 1, 0), 1);
        assert_eq!(compare(&a, &b), None);
        let mut c = p(false, Layer::Unlayered, (0, 1, 0), 0);
        let d = c;
        c.specificity = None;
        assert_eq!(compare(&c, &d), None);
        let mut e = d;
        e.proximity = Proximity::Unknown;
        assert_eq!(compare(&e, &e), None);
        assert_eq!(
            compare(&e, &d),
            Some((Ordering::Greater, Criterion::Proximity))
        );
    }
}
