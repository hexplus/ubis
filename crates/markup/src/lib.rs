//! Reads markup and scripts: which elements there are, which classes they are
//! given, and what an expression can give. Knows nothing about stylesheets.

mod embedded;
mod names;
mod scan;
pub mod values;

pub use values::classes::{Class, Guard, List, classes};

pub use embedded::{Embedded, embedded, tags};
pub use names::{name_char, origins, words};
pub use scan::{
    Attr, Element, Given, SUFFIXES, Tag, attributes, braces, literal, scan, script, skip_space, tag,
};
