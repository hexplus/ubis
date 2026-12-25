//! Analysis of native CSS: normalized declarations, competition between
//! them, diagnostics, and explanations.

mod at_rules;
pub mod check;
pub mod codes;
mod conditions;
pub mod diagnostic;
pub mod effects;
pub mod explain;
mod grammar;
mod grammar_data;
pub mod imports;
mod inherit_data;
pub mod ir;
mod matching;
pub mod page;
pub mod same;
pub mod source_map;
mod states;
pub mod support;
pub mod suppress;
pub mod validity;
mod validity_data;
pub mod value;

pub use diagnostic::{Confidence, Diagnostic, Edit, Fix, Label, Severity, Source};
pub use support::Browsers;
pub use suppress::Severities;
