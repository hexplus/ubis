//! Analysis of native CSS: normalized declarations, competition between
//! them, diagnostics, and explanations.

pub mod check;
pub mod diagnostic;
pub mod explain;
pub mod imports;
pub mod ir;
mod matching;
pub mod page;
mod states;

pub use diagnostic::{Confidence, Diagnostic, Label, Severity, Source};
