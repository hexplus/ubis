//! Which properties write the same underlying values.

use crate::Tri;
use crate::property_data::{EXPANSIONS, LONGHANDS};

/// Longhands a property writes. `None` when the property is not in the
/// metadata, in which case nothing may be assumed about it.
pub fn write_set(property: &str) -> Option<Vec<&'static str>> {
    if let Ok(i) = EXPANSIONS.binary_search_by_key(&property, |e| e.0) {
        return Some(EXPANSIONS[i].1.to_vec());
    }
    LONGHANDS
        .binary_search(&property)
        .ok()
        .map(|i| vec![LONGHANDS[i]])
}

pub fn is_shorthand(property: &str) -> bool {
    property == "all" || EXPANSIONS.binary_search_by_key(&property, |e| e.0).is_ok()
}

/// Do declarations of `a` and `b` write a common value? Names must be
/// lower-cased unless they are custom properties.
pub fn overlap(a: &str, b: &str) -> Tri {
    if a == b {
        return Tri::Yes;
    }
    if a.starts_with("--") || b.starts_with("--") {
        return Tri::No; // `all` does not reset custom properties either
    }
    if a == "all" || b == "all" {
        let other = if a == "all" { b } else { a };
        return if matches!(other, "direction" | "unicode-bidi") {
            Tri::No
        } else {
            Tri::Yes
        };
    }
    let (Some(x), Some(y)) = (write_set(a), write_set(b)) else {
        return Tri::Unknown;
    };
    if x.iter().any(|p| y.contains(p)) {
        return Tri::Yes;
    }
    // Logical and physical names meet depending on the writing mode.
    let clash = x.iter().any(|p| {
        y.iter().any(|q| {
            matches!((flow_group(p), flow_group(q)),
                (Some((g, x)), Some((h, y))) if g == h && x != y)
        })
    });
    if clash { Tri::Unknown } else { Tri::No }
}

/// Like [`overlap`], for elements whose writing mode is `horizontal-tb`. Only
/// the direction of text is open then, which decides between left and right.
pub fn overlap_horizontal(a: &str, b: &str) -> Tri {
    let general = overlap(a, b);
    let (Some(x), Some(y)) = (write_set(a), write_set(b)) else {
        return general;
    };
    if general != Tri::Unknown {
        return general;
    }
    let meet = |rtl: bool| {
        let y: Vec<String> = y.iter().map(|p| physical(p, rtl)).collect();
        x.iter().any(|p| y.contains(&physical(p, rtl)))
    };
    match (meet(false), meet(true)) {
        (true, true) => Tri::Yes,
        (false, false) => Tri::No,
        _ => Tri::Unknown,
    }
}

/// The physical longhand that a logical one is, in horizontal text.
fn physical(p: &str, rtl: bool) -> String {
    let (start, end) = if rtl {
        ("right", "left")
    } else {
        ("left", "right")
    };
    let radius = p
        .strip_prefix("border-")
        .and_then(|p| p.strip_suffix("-radius"));
    let shape = p
        .strip_prefix("corner-")
        .and_then(|p| p.strip_suffix("-shape"));
    if let Some(corner) = radius.or(shape)
        && let Some((block, inline)) = corner.split_once('-')
        && let (Some(y), Some(x)) = (
            [("start", "top"), ("end", "bottom")]
                .iter()
                .find(|s| s.0 == block),
            [("start", start), ("end", end)]
                .iter()
                .find(|s| s.0 == inline),
        )
    {
        return match shape {
            Some(_) => format!("corner-{}-{}-shape", y.1, x.1),
            None => format!("border-{}-{}-radius", y.1, x.1),
        };
    }
    for (logical, side) in [
        ("-block-start", "top"),
        ("-block-end", "bottom"),
        ("-inline-start", start),
        ("-inline-end", end),
    ] {
        if let Some(i) = p.find(logical) {
            let (before, after) = (&p[..i], &p[i + logical.len()..]);
            return if before == "inset" {
                side.to_string()
            } else {
                format!("{before}-{side}{after}")
            };
        }
    }
    for (logical, name) in [
        ("inline-size", "width"),
        ("block-size", "height"),
        ("-inline", "-x"),
        ("-block", "-y"),
    ] {
        if let Some(before) = p.strip_suffix(logical) {
            return format!("{before}{name}");
        }
    }
    p.to_string()
}

/// `(group, is_logical)` for properties in a logical property group.
/// <https://drafts.csswg.org/css-logical/#logical-property-group>
fn flow_group(p: &str) -> Option<(String, bool)> {
    const SIDES: [(&str, bool); 8] = [
        ("-block-start", true),
        ("-block-end", true),
        ("-inline-start", true),
        ("-inline-end", true),
        ("-top", false),
        ("-right", false),
        ("-bottom", false),
        ("-left", false),
    ];
    match p {
        "top" | "right" | "bottom" | "left" => return Some(("inset".into(), false)),
        "border-top-left-radius"
        | "border-top-right-radius"
        | "border-bottom-left-radius"
        | "border-bottom-right-radius" => return Some(("radius".into(), false)),
        "border-start-start-radius"
        | "border-start-end-radius"
        | "border-end-start-radius"
        | "border-end-end-radius" => return Some(("radius".into(), true)),
        _ => {}
    }
    if let Some(corner) = p.strip_prefix("corner-") {
        // Not `corner-top-shape`, which sets two of them.
        let logical = corner.starts_with(['s', 'e']);
        return (corner.matches('-').count() == 2).then(|| ("corner".into(), logical));
    }
    for (side, logical) in SIDES {
        if let Some(i) = p.find(side) {
            let rest = &p[i + side.len()..];
            if rest.is_empty() || rest.starts_with('-') {
                return Some((format!("{}{rest}", &p[..i]), logical));
            }
        }
    }
    // Sizes and two-axis properties: width/inline-size, overflow-x/-inline.
    for (suffix, name, logical) in [
        ("inline-size", "size", true),
        ("block-size", "size", true),
        ("width", "size", false),
        ("height", "size", false),
        ("-inline", "axis", true),
        ("-block", "axis", true),
        ("-x", "axis", false),
        ("-y", "axis", false),
    ] {
        if let Some(prefix) = p.strip_suffix(suffix)
            && (name == "axis" || matches!(prefix, "" | "min-" | "max-" | "contain-intrinsic-"))
        {
            return Some((format!("{prefix}{name}"), logical));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizontal_text_leaves_only_left_and_right_open() {
        for (a, b, want) in [
            ("padding-block", "padding-left", Tri::No),
            ("padding-block", "padding-top", Tri::Yes),
            ("padding-inline", "padding-left", Tri::Yes),
            ("padding-inline-start", "padding-left", Tri::Unknown),
            ("padding-inline-start", "padding-top", Tri::No),
            ("inset-block-start", "top", Tri::Yes),
            ("inset-inline", "right", Tri::Yes),
            ("inline-size", "width", Tri::Yes),
            ("max-block-size", "max-height", Tri::Yes),
            ("inline-size", "height", Tri::No),
            ("border-block-start-color", "border-top-color", Tri::Yes),
            ("border-block-start", "border-left-color", Tri::No),
            (
                "border-start-start-radius",
                "border-bottom-left-radius",
                Tri::No,
            ),
            (
                "border-start-start-radius",
                "border-top-left-radius",
                Tri::Unknown,
            ),
            (
                "corner-start-start-shape",
                "corner-top-left-shape",
                Tri::Unknown,
            ),
            (
                "corner-start-start-shape",
                "corner-bottom-left-shape",
                Tri::No,
            ),
            ("corner-shape", "corner-start-start-shape", Tri::Yes),
            ("margin", "margin-inline-end", Tri::Yes),
            ("color", "margin-inline-end", Tri::No),
        ] {
            assert_eq!(overlap_horizontal(a, b), want, "{a} {b}");
            assert_eq!(overlap_horizontal(b, a), want, "{b} {a}");
        }
    }

    #[test]
    fn data_is_sorted() {
        assert!(EXPANSIONS.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(LONGHANDS.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn overlaps() {
        for (a, b, want) in [
            ("margin", "margin-left", Tri::Yes),
            ("margin", "padding", Tri::No),
            ("border", "border-top-color", Tri::Yes),
            ("border", "border-image-source", Tri::Yes), // reset by the shorthand
            ("font", "line-height", Tri::Yes),
            ("background", "background-clip", Tri::Yes),
            ("inset", "top", Tri::Yes),
            ("padding-left", "padding-inline-start", Tri::Unknown),
            ("padding-left", "padding-right", Tri::No),
            ("padding-inline", "padding-block", Tri::No),
            ("width", "inline-size", Tri::Unknown),
            ("min-width", "inline-size", Tri::No),
            (
                "border-left-color",
                "border-inline-start-color",
                Tri::Unknown,
            ),
            ("border-left-color", "border-inline-start-width", Tri::No),
            (
                "border-top-left-radius",
                "border-start-start-radius",
                Tri::Unknown,
            ),
            ("overflow-x", "overflow-inline", Tri::Unknown),
            (
                "corner-top-left-shape",
                "corner-start-start-shape",
                Tri::Unknown,
            ),
            ("corner-top-left-shape", "corner-top-right-shape", Tri::No),
            ("backdrop-filter", "-webkit-backdrop-filter", Tri::Yes),
            ("ruby-position", "-webkit-ruby-position", Tri::Yes),
            ("text-combine-upright", "-webkit-text-combine", Tri::Yes),
            ("mask-mode", "-webkit-mask-source-type", Tri::Yes),
            ("color", "background-color", Tri::No),
            ("all", "color", Tri::Yes),
            ("all", "direction", Tri::No),
            ("all", "--x", Tri::No),
            ("--x", "--x", Tri::Yes),
            ("made-up", "color", Tri::Unknown),
        ] {
            assert_eq!(overlap(a, b), want, "{a} / {b}");
            assert_eq!(overlap(b, a), want, "{b} / {a}");
        }
    }
}
