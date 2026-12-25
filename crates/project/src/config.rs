use serde_json::Value;
use std::path::{Path, PathBuf};
use ubis_analysis::suppress::severity;
use ubis_analysis::{Browsers, Severities};
use ubis_compiler::clean;

/// `ubis.config.json`. Data only: nothing in it is executed.
#[derive(Clone, Debug, Default)]
pub struct Config {
    pub input: Vec<PathBuf>,
    pub out_dir: Option<PathBuf>,
    pub namespace: Option<String>,
    pub legacy_attributes: bool,
    pub markup: Vec<PathBuf>,
    /// An empty list says that there are no other stylesheets.
    pub external_css: Option<Vec<PathBuf>>,
    pub layer: Option<String>,
    pub strict: bool,
    pub prune: bool,
    pub keep: Vec<String>,
    pub split: bool,
    /// By code; see `docs/diagnostics.md`.
    pub severity: Severities,
    /// What one of them does not have is reported.
    pub browsers: Browsers,
    /// Files and directories in which nothing is reported. They are read.
    pub exclude: Vec<PathBuf>,
}

impl Config {
    /// A missing file is an empty configuration.
    pub fn load(path: &Path) -> Result<Config, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => Config::parse(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// The same configuration, with its paths taken from `dir`.
    pub fn below(mut self, dir: &Path) -> Config {
        let lists = [&mut self.input, &mut self.markup, &mut self.exclude]
            .into_iter()
            .chain(&mut self.external_css);
        for p in lists.flatten() {
            *p = dir.join(&p);
        }
        self.out_dir = Some(dir.join(self.out_dir.unwrap_or_else(|| "generated".into())));
        self
    }

    /// Who names a path wants it checked, also if it is in what is excluded.
    pub fn naming(mut self, paths: &[PathBuf]) -> Config {
        self.exclude.retain(|e| {
            let e = whole(e);
            !paths.iter().any(|p| whole(p).starts_with(&e))
        });
        self
    }

    /// Is nothing to be reported in this file?
    pub(crate) fn excluded(&self) -> impl Fn(&str) -> bool + use<> {
        let list: Vec<PathBuf> = self.exclude.iter().map(|p| whole(p)).collect();
        let here = std::env::current_dir().unwrap_or_default();
        move |path| {
            !list.is_empty() && {
                let path = clean(&here.join(path));
                list.iter().any(|e| path.starts_with(e))
            }
        }
    }

    fn parse(text: &str) -> Result<Config, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let Value::Object(map) = v else {
            return Err("expected an object".into());
        };
        let mut c = Config::default();
        for (key, value) in map {
            let bad = || format!("`{key}` has the wrong type");
            let text = || value.as_str().map(str::to_string).ok_or_else(bad);
            let paths = || -> Result<Vec<PathBuf>, String> {
                let list = value.as_array().ok_or_else(bad)?;
                let paths: Option<_> = list.iter().map(|v| v.as_str().map(PathBuf::from)).collect();
                paths.ok_or_else(bad)
            };
            match key.as_str() {
                "input" => c.input = paths()?,
                "markup" => c.markup = paths()?,
                "exclude" => c.exclude = paths()?,
                "externalCss" => c.external_css = Some(paths()?),
                "outDir" => c.out_dir = Some(text()?.into()),
                "namespace" => c.namespace = Some(text()?),
                "legacyAttributes" => c.legacy_attributes = value.as_bool().ok_or_else(bad)?,
                "layer" => c.layer = Some(text()?),
                "strict" => c.strict = value.as_bool().ok_or_else(bad)?,
                "prune" => c.prune = value.as_bool().ok_or_else(bad)?,
                "keep" => {
                    let list = value.as_array().ok_or_else(bad)?;
                    let words: Option<_> = list
                        .iter()
                        .map(|v| v.as_str().map(str::to_string))
                        .collect();
                    c.keep = words.ok_or_else(bad)?;
                }
                "browsers" => {
                    for name in value.as_array().ok_or_else(bad)? {
                        let name = name.as_str().ok_or_else(bad)?;
                        c.browsers.add(name).map_err(|e| format!("`{key}`: {e}"))?;
                    }
                }
                "severity" => {
                    for (code, level) in value.as_object().ok_or_else(bad)? {
                        let level = level.as_str().ok_or_else(bad)?;
                        let level = severity(code, level).map_err(|e| format!("`{key}`: {e}"))?;
                        c.severity.insert(code.clone(), level);
                    }
                }
                "split" => c.split = value.as_bool().ok_or_else(bad)?,
                _ => return Err(format!("unknown key `{key}`")),
            }
        }
        Ok(c)
    }
}

/// From the root, and without `.` and `..`.
fn whole(p: &Path) -> PathBuf {
    clean(&std::env::current_dir().unwrap_or_default().join(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excluding() {
        let c = Config::parse(r#"{"exclude":["./vendor/","src/old.css"]}"#).unwrap();
        let out = c.excluded();
        for (path, want) in [
            ("vendor/a.css", true),
            ("./vendor/b/a.css", true),
            ("src/../vendor/a.css", true),
            ("vendors/a.css", false),
            ("src/vendor/a.css", false),
            ("src/old.css", true),
            ("src/old.css.html", false),
        ] {
            assert_eq!(out(path), want, "{path}");
        }
        let named = |p: &str| c.clone().naming(&[p.into()]).exclude.len();
        assert_eq!((named("."), named("src")), (2, 2));
        assert_eq!((named("vendor"), named("vendor/b/a.css")), (1, 1));
        assert!(!Config::default().excluded()(""));
    }

    #[test]
    fn parsing() {
        let c = Config::parse(r#"{"input":["a","b"],"outDir":"o","strict":true}"#).unwrap();
        assert_eq!((c.input.len(), c.strict), (2, true));
        for bad in [
            "[]",
            "{",
            r#"{"inptu":[]}"#,
            r#"{"input":"a"}"#,
            r#"{"input":[1]}"#,
            r#"{"severity":{"UB0004":"loud"}}"#,
            r#"{"severity":{"UB1101":"off"}}"#,
            r#"{"severity":["UB0004"]}"#,
            r#"{"browsers":["safari"]}"#,
            r#"{"browsers":"webkit"}"#,
            r#"{"exclude":"vendor"}"#,
        ] {
            assert!(Config::parse(bad).is_err(), "{bad}");
        }
    }
}
