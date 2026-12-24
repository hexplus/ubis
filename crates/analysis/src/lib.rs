//! Analysis of native CSS: normalized declarations, competition between
//! them, diagnostics, and explanations.

pub mod check;
pub mod codes;
pub mod diagnostic;
pub mod effects;
pub mod explain;
pub mod imports;
pub mod ir;
mod matching;
pub mod page;
mod states;
pub mod suppress;
pub mod validity;
mod validity_data;

pub use diagnostic::{Confidence, Diagnostic, Label, Severity, Source};
pub use suppress::Severities;
