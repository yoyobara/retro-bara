//! Validating packaged games (in `dist/` or on a mounted card) the way the launcher will.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::format::{
    self, ASSETS_DIR, BANNER_FILE, BANNER_LEN, BIN_FILE, FORMAT_VERSION, GAMES_DIR, ICON_FILE,
    ICON_LEN, IMAGE_MAGIC, MAX_BIN_LEN, MAX_TOM_LEN, META_FILE, Meta,
};

#[derive(Default)]
pub struct Report {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub meta: Option<Meta>,
}

/// Checks `path`: a card/dist root holding `GAMES/`, the `GAMES/` dir itself, or one game dir.
/// Prints a report per game and returns how many had errors.
pub fn check_path(path: &Path) -> Result<usize> {
    let games_dir = if path.join(GAMES_DIR).is_dir() {
        path.join(GAMES_DIR)
    } else if path.file_name().is_some_and(|n| n == GAMES_DIR) {
        path.to_owned()
    } else if path.join(META_FILE).exists() || path.join(BIN_FILE).exists() {
        return Ok(print_report(path, &check_game(path)) as usize);
    } else {
        bail!(
            "{} has no {GAMES_DIR}/ directory and isn't a game directory",
            path.display()
        );
    };

    let mut dirs: Vec<_> = fs::read_dir(&games_dir)
        .with_context(|| format!("reading {}", games_dir.display()))?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect();
    dirs.sort();
    if dirs.is_empty() {
        println!("{} has no games", games_dir.display());
    }
    Ok(dirs
        .iter()
        .filter(|dir| print_report(dir, &check_game(dir)))
        .count())
}

/// Prints the report; returns whether the game has errors.
fn print_report(dir: &Path, report: &Report) -> bool {
    let id = dir.file_name().unwrap_or_default().to_string_lossy();
    let status = if report.errors.is_empty() {
        "ok"
    } else {
        "INVALID"
    };
    match &report.meta {
        Some(meta) => println!("{id:<8}  {status:<7}  {} {}", meta.name, meta.version),
        None => println!("{id:<8}  {status}"),
    }
    for error in &report.errors {
        println!("    error: {error}");
    }
    for warning in &report.warnings {
        println!("    warning: {warning}");
    }
    !report.errors.is_empty()
}

pub fn check_game(dir: &Path) -> Report {
    let mut report = Report::default();
    let id = dir.file_name().unwrap_or_default().to_string_lossy();
    if let Err(e) = format::check_id(&id) {
        report.errors.push(e.to_string());
    }

    let sha = match fs::read(dir.join(META_FILE)) {
        Ok(bytes) => check_meta(&bytes, &mut report),
        Err(e) => {
            report.errors.push(format!("{META_FILE}: {e}"));
            None
        }
    };

    match fs::read(dir.join(BIN_FILE)) {
        Ok(bin) => {
            if bin.first() != Some(&IMAGE_MAGIC) {
                report.errors.push(format!(
                    "{BIN_FILE} is not an ESP-IDF app image (no 0xE9 magic)"
                ));
            }
            if bin.len() as u64 > MAX_BIN_LEN {
                report.errors.push(format!(
                    "{BIN_FILE} is {} bytes, max is {MAX_BIN_LEN} (ota_0)",
                    bin.len()
                ));
            }
            if let Some(sha) = sha
                && format::sha256_hex(&bin) != sha
            {
                report.errors.push(format!(
                    "{BIN_FILE} doesn't match the sha256 in {META_FILE}"
                ));
            }
        }
        Err(e) => report.errors.push(format!("{BIN_FILE}: {e}")),
    }

    match fs::metadata(dir.join(ICON_FILE)) {
        Ok(m) if m.len() as usize != ICON_LEN => report.warnings.push(format!(
            "{ICON_FILE} is {} bytes, not {ICON_LEN}: the launcher shows a placeholder",
            m.len()
        )),
        Ok(_) => {}
        Err(e) => report.errors.push(format!("{ICON_FILE}: {e}")),
    }

    // Optional, so it's fine if there isn't one.
    if let Ok(m) = fs::metadata(dir.join(BANNER_FILE))
        && m.len() as usize != BANNER_LEN
    {
        report.warnings.push(format!(
            "{BANNER_FILE} is {} bytes, not {BANNER_LEN}: the launcher shows the icon instead",
            m.len()
        ));
    }

    let assets = dir.join(ASSETS_DIR);
    if assets.is_dir() {
        check_assets(&assets, &mut report);
    }

    report
}

/// Every name in `ASSETS/` must be one the game can open.
fn check_assets(dir: &Path, report: &mut Report) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            report.errors.push(format!("{}: {e}", dir.display()));
            return;
        }
    };
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Err(e) = format::check_asset_name(&name) {
            report.errors.push(format!("{}: {e}", path.display()));
        } else if entry.file_type().is_ok_and(|t| t.is_dir()) {
            check_assets(&path, report);
        }
    }
}

/// Parses `GAME.TOM` with the launcher's rules; returns its sha256 if that field is valid.
fn check_meta(bytes: &[u8], report: &mut Report) -> Option<String> {
    let errors = &mut report.errors;
    if bytes.len() > MAX_TOM_LEN {
        errors.push(format!(
            "{META_FILE} is {} bytes, max is {MAX_TOM_LEN}",
            bytes.len()
        ));
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        errors.push(format!("{META_FILE} is not UTF-8"));
        return None;
    };
    let table: toml::Table = match text.parse() {
        Ok(t) => t,
        Err(e) => {
            errors.push(format!("{META_FILE}: {e}"));
            return None;
        }
    };

    let mut string = |key: &str, required: bool| match table.get(key) {
        Some(toml::Value::String(s)) => Some(s.clone()),
        Some(other) => {
            errors.push(format!(
                "`{key}` must be a string, not {}",
                other.type_str()
            ));
            None
        }
        None => {
            if required {
                errors.push(format!("`{key}` is missing"));
            }
            None
        }
    };
    let name = string("name", true);
    let version = string("version", true);
    let author = string("author", false);
    let description = string("description", false);
    let sha = string("sha256", true);

    match table.get("format") {
        Some(toml::Value::Integer(FORMAT_VERSION)) => {}
        Some(toml::Value::Integer(n)) => errors.push(format!("unsupported `format = {n}`")),
        Some(other) => errors.push(format!(
            "`format` must be an integer, not {}",
            other.type_str()
        )),
        None => errors.push("`format` is missing".into()),
    }
    let sha = sha.filter(|sha| {
        let ok = format::is_sha256_hex(sha);
        if !ok {
            errors.push("`sha256` must be 64 lower-case hex digits".into());
        }
        ok
    });

    if let (Some(name), Some(version)) = (name, version) {
        let meta = Meta {
            name,
            version,
            author,
            description,
        };
        report.errors.extend(meta.problems());
        report.meta = Some(meta);
    }
    sha
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catches_bad_meta() {
        let mut report = Report::default();
        let sha = check_meta(
            b"format = \"1\"\nname = 3\nversion = \"1\"\nsha256 = \"ABC\"",
            &mut report,
        );
        assert!(sha.is_none());
        assert_eq!(report.errors.len(), 3, "{:?}", report.errors);
    }

    #[test]
    fn accepts_generated_meta() {
        let meta = Meta {
            name: "Demo".into(),
            version: "0.1.0".into(),
            author: None,
            description: Some("A box.".into()),
        };
        let sha = format::sha256_hex(b"x");
        let mut report = Report::default();
        assert_eq!(
            check_meta(meta.to_tom(&sha).as_bytes(), &mut report),
            Some(sha)
        );
        assert!(report.errors.is_empty(), "{:?}", report.errors);
    }
}
