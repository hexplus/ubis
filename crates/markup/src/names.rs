//! Words in a script, and what the names of files mean.

pub fn name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Places where `name` stands as a whole word.
pub fn words<'a>(src: &'a str, name: &'a str) -> impl Iterator<Item = usize> + 'a {
    src.match_indices(name).map(|m| m.0).filter(move |i| {
        !src[..*i].ends_with(name_char) && !src[i + name.len()..].starts_with(name_char)
    })
}

/// The files that `import … from "./b"` can mean.
pub fn origins(file: &str, from: &str) -> Vec<String> {
    let origin = resolve(file, from);
    let ends = [
        "",
        ".js",
        ".ts",
        ".mjs",
        ".cjs",
        ".mts",
        ".cts",
        ".jsx",
        ".tsx",
        ".vue",
        ".svelte",
        ".astro",
        "/index.js",
        "/index.ts",
        "/index.mjs",
        "/index.jsx",
        "/index.tsx",
    ];
    let mut out: Vec<String> = ends.iter().map(|e| format!("{origin}{e}")).collect();
    // TypeScript is imported by the name of what it will be.
    for (js, ts) in [
        (".js", ".ts"),
        (".js", ".tsx"),
        (".jsx", ".tsx"),
        (".mjs", ".mts"),
        (".cjs", ".cts"),
    ] {
        out.extend(origin.strip_suffix(js).map(|o| format!("{o}{ts}")));
    }
    out
}

/// `./b` seen from `src/a.js` is `src/b`.
fn resolve(file: &str, from: &str) -> String {
    let file = file.replace('\\', "/");
    let mut parts: Vec<&str> = file.split('/').collect();
    parts.pop();
    if !from.starts_with('.') {
        return String::new(); // a package
    }
    for p in from.split('/') {
        match p {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}
