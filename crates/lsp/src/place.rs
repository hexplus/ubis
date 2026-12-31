//! Positions and addresses as the protocol writes them.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use ubis_syntax::{Span, locate};

/// Byte offset of a position. One beyond the end of its line, or of the
/// text, means that end.
pub fn offset(text: &str, line: usize, character: usize) -> usize {
    let mut start = 0;
    for _ in 0..line {
        match text[start..].find('\n') {
            Some(p) => start += p + 1,
            None => return text.len(),
        }
    }
    let end = text[start..].find('\n').map_or(text.len(), |p| start + p);
    let mut units = 0;
    for (i, c) in text[start..end].char_indices() {
        if units >= character {
            return start + i;
        }
        units += c.len_utf16();
    }
    end
}

pub fn position(text: &str, offset: usize) -> Value {
    let (line, column) = locate(text, offset);
    json!({ "line": line - 1, "character": column - 1 })
}

pub fn range(text: &str, span: Span) -> Value {
    json!({ "start": position(text, span.start), "end": position(text, span.end) })
}

/// `None` for anything that is not a file, such as an unsaved document.
pub fn path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let mut bytes = Vec::new();
    let mut b = rest.bytes();
    while let Some(c) = b.next() {
        if c == b'%' {
            let hex = [b.next()?, b.next()?];
            let hex = std::str::from_utf8(&hex).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
        } else {
            bytes.push(c);
        }
    }
    let text = String::from_utf8(bytes).ok()?;
    let drive = text.as_bytes().get(2) == Some(&b':');
    Some(match text.strip_prefix('/') {
        Some(local) if drive => PathBuf::from(local),
        Some(_) => PathBuf::from(text),
        None => PathBuf::from(format!("//{text}")), // a network share
    })
}

pub fn uri(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file://");
    let rest = match text.strip_prefix("//") {
        Some(share) => share,
        None => {
            if !text.starts_with('/') {
                out.push('/');
            }
            &text
        }
    };
    for b in rest.bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            out.push(b as char);
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}

/// The same for every spelling of a path that editors and the file system
/// use for one file.
pub fn key(path: &Path) -> String {
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let text = ubis_compiler::clean(&full)
        .to_string_lossy()
        .replace('\\', "/");
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_utf16() {
        let text = "a🦀b\r\né\n";
        for (line, character, at) in [
            (0, 0, 0),
            (0, 1, 1),
            (0, 3, 5),
            (0, 99, 7),
            (1, 1, 10),
            (2, 0, 11),
            (9, 9, 11),
        ] {
            assert_eq!(offset(text, line, character), at, "{line}:{character}");
        }
        assert_eq!(position(text, 5), json!({ "line": 0, "character": 3 }));
    }

    #[test]
    fn addresses_and_paths() {
        for (address, local) in [
            ("file:///c%3A/a%20b/%C3%A9.css", "c:/a b/é.css"),
            ("file:///home/a%23b", "/home/a#b"),
            ("file://server/share/x", "//server/share/x"),
        ] {
            let p = path(address).unwrap();
            assert_eq!(p, PathBuf::from(local));
            assert_eq!(uri(&p), address);
        }
        assert_eq!(path("untitled:x"), None);
        assert_eq!(path("file:///%zz"), None);
    }
}
