//! The stylesheets that an HTML file loads.

use crate::files;
use std::path::{Path, PathBuf};
use ubis_analysis::Source;
use ubis_analysis::imports::{Linked, link};
use ubis_analysis::page::Page;

/// After the path of the HTML file, so that every `<style>` has its own name.
const PART: &str = "#style";

/// Every `<link>` and `<style>` in order, with what they import. What cannot
/// be found, such as a web address, counts as an import that is not loaded.
///
/// A path from the root of the site is looked for in `roots`.
pub fn styles(page: &Page, path: &str, roots: &[PathBuf]) -> Linked {
    // `<link media="print">` loads what `@import url() print` does.
    let quoted = |s: &str| {
        let s = s.replace('\\', "\\\\").replace('"', "\\\"");
        s.replace('\n', " ")
    };
    let mut parts = Vec::new();
    let mut top = Vec::new();
    for (i, s) in page.sheets.iter().enumerate() {
        let name = format!("{path}{PART}{i}");
        let text = match &s.href {
            Some(href) => format!("@import \"{}\" {};", quoted(href), s.media),
            None if s.media.trim().is_empty() => s.text.clone(),
            None => {
                parts.push(Source {
                    path: format!("{name}-"),
                    text: s.text.clone(),
                });
                format!("@import \"{}-\" {};", quoted(&name), s.media)
            }
        };
        top.push(Source { path: name, text });
    }
    let base = page.base.as_deref().unwrap_or("");
    link(top, &|from, url| {
        if let Some(p) = parts.iter().find(|p| p.path == url) {
            return Some(p.clone());
        }
        // Of a `<style>`, addresses are relative to the page.
        let of_page = from.starts_with(path) && from[path.len()..].starts_with(PART);
        let from = if of_page { path } else { from };
        let joined;
        let url = if of_page && !base.is_empty() && !url.starts_with('/') && !url.contains(':') {
            let dir = base.rfind('/').map_or("", |i| &base[..=i]);
            joined = format!("{dir}{url}");
            &joined
        } else {
            url
        };
        match url.strip_prefix('/').filter(|u| !u.starts_with('/')) {
            Some(below) => roots.iter().find_map(|r| {
                let page = r.join("page");
                files::imported(&files::display(&page), below)
            }),
            None => files::imported(from, url),
        }
    })
}

/// Where a site usually has its files, for a page in this directory.
pub fn roots(page: &Path) -> Vec<PathBuf> {
    let dir = page.parent().unwrap_or(Path::new("")).to_path_buf();
    let mut out = vec![dir];
    out.extend(["", "public", "static", "dist"].map(PathBuf::from));
    out
}

/// The file that somebody knows, without the name of a part.
pub fn file(path: &str) -> &str {
    path.rfind(PART).map_or(path, |i| {
        let part = path[i + PART.len()..].trim_end_matches('-');
        let number = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        if number { &path[..i] } else { path }
    })
}
