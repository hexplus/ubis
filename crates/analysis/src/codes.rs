//! Every code there is, as listed in `docs/diagnostics.md`.

use crate::diagnostic::Severity::{self, Error, Info, Warning};

pub struct Code {
    pub id: &'static str,
    /// The highest it is reported with, unless a project says otherwise.
    pub severity: Severity,
    pub meaning: &'static str,
}

const fn code(id: &'static str, severity: Severity, meaning: &'static str) -> Code {
    Code {
        id,
        severity,
        meaning,
    }
}

pub const CODES: &[Code] = &[
    code("UB0001", Warning, "Browsers discard this syntax"),
    code(
        "UB0002",
        Warning,
        "A block, string, comment or `url()` is never closed",
    ),
    code("UB0003", Error, "Nested too deeply to analyze"),
    code(
        "UB0004",
        Warning,
        "No tested browser knows this property. A note if a specification has it",
    ),
    code("UB0005", Warning, "No tested browser accepts this value"),
    code(
        "UB0006",
        Warning,
        "A number with a unit that CSS does not have",
    ),
    code(
        "UB0007",
        Warning,
        "Browsers drop the rule because of its selector: broken, or with an unknown pseudo-class or pseudo-element. A note if a specification has it",
    ),
    code("UB0008", Warning, "Unknown at-rule"),
    code(
        "UB0009",
        Warning,
        "A comment that ignores findings and has no effect",
    ),
    code(
        "UB0010",
        Info,
        "A comment that ignores findings without a reason",
    ),
    code(
        "UB0011",
        Warning,
        "Condition of `@media`, `@container` or `@supports` that browsers do not understand. A note if a specification has it",
    ),
    code(
        "UB0012",
        Warning,
        "Keyframe, or declaration in it, that browsers skip",
    ),
    code(
        "UB0013",
        Warning,
        "At-rule that browsers ignore at this place, or with this name",
    ),
    code(
        "UB0014",
        Warning,
        "`@property` that browsers skip, because something in it is missing or wrong",
    ),
    code(
        "UB0015",
        Warning,
        "Something that one of the browsers named by the project does not have",
    ),
    code("UB1101", Error, "Malformed or misplaced directive"),
    code("UB1102", Error, "Unknown axis, value or slot"),
    code("UB1103", Error, "Defined twice"),
    code(
        "UB1104",
        Warning,
        "An axis value other than the default has no `@variant`",
    ),
    code(
        "UB1105",
        Error,
        "Selector is invalid or cannot be used in a recipe",
    ),
    code("UB1106", Error, "Default is not one of the values"),
    code("UB1107", Error, "Unknown recipe in `@compose`"),
    code("UB1108", Error, "Not supported here"),
    code(
        "UB1109",
        Info,
        "A short modifier is ambiguous in its recipe; only `axis:value` works",
    ),
    code(
        "UB1110",
        Error,
        "One class would select two recipes, because of the names for legacy attributes",
    ),
    code("UB1111", Error, "An imported `.ubis.css` file was not read"),
    code("UB1112", Error, "Imports lead back to the same file"),
    code(
        "UB1201",
        Warning,
        "Undefined token without a fallback. Reported once for each name, with the other places it is used",
    ),
    code("UB1202", Error, "Tokens refer to each other in a cycle"),
    code(
        "UB1203",
        Error,
        "A theme sets something that is not a token",
    ),
    code(
        "UB1204",
        Warning,
        "A theme changes a token's kind, such as length to color",
    ),
    code("UB1205", Error, "Token defined twice"),
    code(
        "UB1207",
        Error,
        "A token's value is not of its declared type",
    ),
    code(
        "UB1208",
        Warning,
        "A token is used where its type cannot be, such as a color in `padding`",
    ),
    code("UB1301", Error, "Recipes compose each other"),
    code(
        "UB1302",
        Error,
        "`@compose` lists require contradictory orders",
    ),
    code(
        "UB1303",
        Warning,
        "Composed recipes disagree about a shared axis",
    ),
    code(
        "UB1304",
        Info,
        "Composed recipes give a short modifier different meanings",
    ),
    code(
        "UB1401",
        Error,
        "With `split`, something would make the order of files matter",
    ),
    code(
        "UB2102",
        Warning,
        "Composed recipes compete for a property and nothing says which should win",
    ),
    code(
        "UB2103",
        Warning,
        "`@override` for something that does not compete",
    ),
    code(
        "UB3001",
        Warning,
        "Declaration repeated later for the same selector",
    ),
    code(
        "UB3002",
        Info,
        "Set again later for the same selector, with another value",
    ),
    code("UB3003", Warning, "Selector that can never match"),
    code(
        "UB3004",
        Info,
        "Custom property not defined in the analyzed files",
    ),
    code(
        "UB3005",
        Warning,
        "An `@import` that browsers ignore, for example because it comes after other rules",
    ),
    code(
        "UB3006",
        Info,
        "Animation whose `@keyframes` is not in the analyzed files",
    ),
    code("UB4001", Error, "Two values of one axis on an element"),
    code(
        "UB4002",
        Warning,
        "`axis:value` where the axis has no such value, or a class that resembles a modifier. The second is a warning if `externalCss` is set, otherwise a note",
    ),
    code(
        "UB4003",
        Warning,
        "Modifier that is ambiguous here, or has no effect",
    ),
    code(
        "UB4004",
        Warning,
        "Recipes on one element that no `@compose` combines",
    ),
    code("UB4005", Warning, "A class of a composed recipe is missing"),
    code("UB4006", Warning, "Legacy attribute that has no effect"),
    code(
        "UB4007",
        Warning,
        "With `split`, one element has classes from two files that set the same property",
    ),
    code(
        "UB5001",
        Warning,
        "A class that does nothing on an element, because its other classes set the same properties and win",
    ),
    code("UB5002", Warning, "A name that a CSS Module does not have"),
];

pub fn find(id: &str) -> Option<&'static Code> {
    CODES.iter().find(|c| c.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_documentation_lists_the_same_codes() {
        let docs = include_str!("../../../docs/diagnostics.md");
        let listed: Vec<&str> = docs
            .lines()
            .filter_map(|l| l.strip_prefix("| UB")?.split(' ').next())
            .collect();
        let ours: Vec<&str> = CODES.iter().map(|c| &c.id[2..]).collect();
        assert_eq!(listed, ours);
        assert!(ours.is_sorted());
    }
}
