//! The trusted kernel: a small, dependency-free model of the CSS cascade.
//!
//! Every answer that could justify a rewrite or a "proven" diagnostic comes
//! from here. The rule throughout: when the model does not cover something,
//! say [`Tri::Unknown`], never guess. See `docs/cascade-model.md`.

pub mod condition;
pub mod precedence;
pub mod property;
mod property_data;
pub mod selector;
pub mod verify;

/// Three-valued answer to "can these two things apply together?".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tri {
    /// Proven: they can apply together (or: they do overlap).
    Yes,
    /// Proven: they can never apply together.
    No,
    /// Outside the modeled fragment, or a resource bound was hit.
    Unknown,
}

impl Tri {
    /// Both must hold. A proven `No` wins over `Unknown`.
    pub fn and(self, other: Tri) -> Tri {
        match (self, other) {
            (Tri::No, _) | (_, Tri::No) => Tri::No,
            (Tri::Unknown, _) | (_, Tri::Unknown) => Tri::Unknown,
            _ => Tri::Yes,
        }
    }

    /// Either may hold. A proven `Yes` wins over `Unknown`.
    pub fn or(self, other: Tri) -> Tri {
        match (self, other) {
            (Tri::Yes, _) | (_, Tri::Yes) => Tri::Yes,
            (Tri::Unknown, _) | (_, Tri::Unknown) => Tri::Unknown,
            _ => Tri::No,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Tri::Yes => "yes",
            Tri::No => "no",
            Tri::Unknown => "unknown",
        }
    }
}
