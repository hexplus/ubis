//! Translation validation for the `safe` rewrites.
//!
//! The optimizer is not trusted. Its output is re-parsed, both stylesheets
//! are flattened to a list of [`Event`]s, and this function decides whether
//! the second list may replace the first.
//!
//! Accepted: the output is the input with some declarations left out, where
//! each omitted declaration has an identical twin (same selector list text,
//! same enclosing block, same name, value and importance) later in the
//! output. Why that is sound: a twin has the same origin, layer, scope and
//! specificity, is valid in exactly the same browsers, matches exactly the
//! same elements in the same environments, and comes later. So whenever the
//! omitted declaration applied, the twin applied too and beat it; the
//! omitted declaration never won. See `docs/safety-model.md`.
//!
//! A rule can also matter by merely existing: `@import` and its kind are
//! ignored after a style rule. [`Event::Header`] carries what precedes them,
//! so an output that would bring an ignored one to life is refused.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event<'a> {
    Declaration(Declaration<'a>),
    /// Everything that is not a plain declaration in a plain style rule, in
    /// source form. It must survive unchanged and in place.
    Other(&'a str),
    /// An at-rule that counts only at the start of the stylesheet. `after`
    /// identifies the selectors of the style rules before it. Which of those
    /// are valid, and so disable it, depends on the browser; with the same
    /// selectors the answer is the same in each.
    Header {
        text: &'a str,
        after: &'a str,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declaration<'a> {
    /// Identifies one enclosing block instance, not just its text.
    pub block: u32,
    pub selector: &'a str,
    pub name: &'a str,
    pub value: &'a str,
    pub important: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rejection {
    /// `after[index]` has no counterpart in `before`.
    Unexpected { index: usize },
    /// `before[index]` was dropped but is not a declaration.
    DroppedOther { index: usize },
    /// `before[index]` was dropped without a later identical twin.
    DroppedLive { index: usize },
}

pub fn verify(before: &[Event], after: &[Event]) -> Result<(), Rejection> {
    // Walk backwards, so the survivors already matched (`after[kept..]`) are
    // exactly the ones that come later than the event at hand.
    let mut kept = after.len();
    for (index, event) in before.iter().enumerate().rev() {
        if kept > 0 && after[kept - 1] == *event {
            kept -= 1;
            continue;
        }
        match event {
            Event::Other(_) | Event::Header { .. } => {
                return Err(Rejection::DroppedOther { index });
            }
            Event::Declaration(_) if after[kept..].contains(event) => {}
            Event::Declaration(_) => return Err(Rejection::DroppedLive { index }),
        }
    }
    if kept == 0 {
        Ok(())
    } else {
        Err(Rejection::Unexpected { index: kept - 1 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(selector: &'static str, name: &'static str, value: &'static str) -> Event<'static> {
        Event::Declaration(Declaration {
            block: 0,
            selector,
            name,
            value,
            important: false,
        })
    }

    #[test]
    fn accepts_identity_and_shadowed_twins() {
        let (a, b) = (d(".a", "color", "red"), d(".b", "color", "blue"));
        let before = [a.clone(), b.clone(), a.clone()];
        assert_eq!(verify(&before, &before), Ok(()));
        assert_eq!(verify(&before, &[b.clone(), a.clone()]), Ok(()));
        // Dropping the *last* twin instead changes the winner.
        assert!(verify(&before, &[a, b]).is_err());
    }

    #[test]
    fn rejects_anything_else() {
        let a = d(".a", "color", "red");
        let fallback = d(".a", "color", "oklch(0.6 0.2 30)");
        let other = Event::Other("@import 'x';");
        let before = [other.clone(), a.clone(), fallback.clone()];
        assert_eq!(
            verify(&before, &[other.clone(), fallback.clone()]),
            Err(Rejection::DroppedLive { index: 1 })
        );
        assert_eq!(
            verify(&before, &[a.clone(), fallback.clone()]),
            Err(Rejection::DroppedOther { index: 0 })
        );
        assert!(verify(&before, &[other.clone(), fallback.clone(), a.clone()]).is_err());
        assert!(verify(&before, &[other, a.clone(), fallback, a.clone()]).is_err());
        assert_eq!(verify(&[], &[a]), Err(Rejection::Unexpected { index: 0 }));
    }

    #[test]
    fn what_precedes_a_header_must_not_change() {
        let a = d(".a", "color", "red");
        let import = |after| Event::Header {
            text: "@import 'x';",
            after,
        };
        let before = [a.clone(), import(".a"), a.clone()];
        assert_eq!(verify(&before, &before), Ok(()));
        // The rule is still there, only empty.
        assert_eq!(verify(&before, &[import(".a"), a.clone()]), Ok(()));
        assert_eq!(
            verify(&before, &[import(""), a.clone()]),
            Err(Rejection::DroppedOther { index: 1 })
        );
        assert!(verify(&[import("")], &[import(".a")]).is_err());
        assert!(verify(&before, &[a]).is_err());
    }

    #[test]
    fn twins_must_share_block_selector_and_importance() {
        let base = Declaration {
            block: 0,
            selector: ".a",
            name: "color",
            value: "red",
            important: false,
        };
        for twin in [
            Declaration {
                block: 1,
                ..base.clone()
            },
            Declaration {
                selector: ".b",
                ..base.clone()
            },
            Declaration {
                important: true,
                ..base.clone()
            },
            Declaration {
                value: "blue",
                ..base.clone()
            },
        ] {
            let t = Event::Declaration(twin);
            let before = [Event::Declaration(base.clone()), t.clone()];
            assert!(verify(&before, &[t]).is_err());
        }
    }
}
