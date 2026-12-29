//! `retroctl new`: creating a standalone game project.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use include_dir::{Dir, DirEntry, include_dir};

use crate::format::{
    self, BANNER_HEIGHT, BANNER_WIDTH, ICON_SIZE, MAX_AUTHOR_LEN, MAX_BIN_LEN, MAX_DESCRIPTION_LEN,
    MAX_ID_LEN, MAX_NAME_LEN, MAX_VERSION_LEN, Meta,
};
use crate::game::TARGET;
use crate::icon;

pub const RETRO_GIT: &str = "https://github.com/yoyobara/retro-bara";

/// Where the new game gets the `retro` crate from.
pub enum RetroSource {
    Git(String),
    Path(PathBuf),
}

pub struct NewGame {
    pub package: String,
    pub dir: PathBuf,
    pub name: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub retro: RetroSource,
}

pub fn create(new: NewGame) -> Result<()> {
    let package = &new.package;
    let is_valid = package
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_lowercase())
        && package
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
    if !is_valid {
        bail!("`{package}`: use lower-case letters, digits, `_` and `-`, starting with a letter");
    }
    format::id_for_package(package)?;
    if matches!(
        package.as_str(),
        "retro" | "test" | "core" | "std" | "alloc"
    ) {
        bail!("`{package}` is reserved, pick another name");
    }

    let meta = Meta {
        name: new.name.clone().unwrap_or_else(|| title_case(package)),
        version: "0.1.0".into(),
        author: new.author.clone().or_else(git_user_name),
        description: new.description.clone(),
    };
    let problems = meta.problems();
    if !problems.is_empty() {
        bail!("{}", problems.join("\n"));
    }

    let dir = &new.dir;
    if dir.exists() {
        bail!("{} already exists", dir.display());
    }
    let retro_dep = match &new.retro {
        RetroSource::Git(url) => format!("{{ git = {} }}", quote(url)),
        RetroSource::Path(path) => {
            let path = path
                .canonicalize()
                .with_context(|| format!("--retro-path {}", path.display()))?;
            if !path.join("Cargo.toml").is_file() {
                bail!("--retro-path {} has no Cargo.toml", path.display());
            }
            format!("{{ path = {} }}", quote(&path.to_string_lossy()))
        }
    };

    fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    write_template(dir, &template_vars(package, &meta, &retro_dep))?;
    let id = package.to_ascii_uppercase();
    icon::placeholder(&id, &meta.name)
        .save(dir.join("icon.png"))
        .context("writing icon.png")?;
    icon::placeholder_banner(&id, &meta.name)
        .save(dir.join("banner.png"))
        .context("writing banner.png")?;
    git_init(dir);
    Ok(())
}

/// The files of a new game, embedded from `template/`. A file whose name ends in `.tmpl` has
/// its `{key}` placeholders filled in and loses the suffix; the others are copied as they are.
/// `gitignore` is written as `.gitignore`, so the template doesn't apply to this repository.
static TEMPLATE: Dir = include_dir!("$CARGO_MANIFEST_DIR/template");

/// The values for the template's placeholders.
fn template_vars(package: &str, meta: &Meta, retro_dep: &str) -> Vec<(&'static str, String)> {
    vec![
        ("package", package.to_owned()),
        ("struct_name", struct_name(package)),
        ("name", quote(&meta.name)),
        ("name_str", format!("{:?}", meta.name)),
        ("version", quote(&meta.version)),
        ("retro_dep", retro_dep.to_owned()),
        (
            "author_line",
            meta.author
                .as_ref()
                .map_or_else(String::new, |a| format!("author = {}", quote(a))),
        ),
        (
            "description_line",
            match &meta.description {
                Some(d) => format!("description = {}", quote(d)),
                None => {
                    "# description = \"Up to 128 characters, shown on the detail screen.\"".into()
                }
            },
        ),
        // The console's limits, for the skill.
        ("target", TARGET.to_owned()),
        ("max_id_len", MAX_ID_LEN.to_string()),
        ("max_name_len", MAX_NAME_LEN.to_string()),
        ("max_author_len", MAX_AUTHOR_LEN.to_string()),
        ("max_description_len", MAX_DESCRIPTION_LEN.to_string()),
        ("max_version_len", MAX_VERSION_LEN.to_string()),
        ("max_bin_kib", (MAX_BIN_LEN / 1024).to_string()),
        ("icon_size", ICON_SIZE.to_string()),
        ("banner_width", BANNER_WIDTH.to_string()),
        ("banner_height", BANNER_HEIGHT.to_string()),
    ]
}

/// The template's files as `(path in the new game, contents)`.
fn render_template(vars: &[(&str, String)]) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    let mut dirs = vec![&TEMPLATE];
    while let Some(d) = dirs.pop() {
        for entry in d.entries() {
            match entry {
                DirEntry::Dir(sub) => dirs.push(sub),
                DirEntry::File(file) => {
                    let mut path = file.path().to_path_buf();
                    if path == Path::new("gitignore") {
                        path = ".gitignore".into();
                    }
                    let contents = match path.to_str().and_then(|p| p.strip_suffix(".tmpl")) {
                        Some(stripped) => {
                            let text = file
                                .contents_utf8()
                                .expect("`.tmpl` files in the template are UTF-8");
                            let out = substitute(text, vars).into_bytes();
                            path = stripped.into();
                            out
                        }
                        None => file.contents().to_vec(),
                    };
                    files.push((path, contents));
                }
            }
        }
    }
    files
}

fn write_template(dir: &Path, vars: &[(&str, String)]) -> Result<()> {
    for (path, contents) in render_template(vars) {
        let path = dir.join(path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        fs::write(&path, contents).with_context(|| format!("writing {}", path.display()))?;
    }
    Ok(())
}

/// Replaces each `{key}` of `vars` in one pass, so a value is never itself substituted. Other
/// braces, like Rust's, are left alone. A line that is only a placeholder whose value is empty
/// is dropped.
fn substitute(text: &str, vars: &[(&str, String)]) -> String {
    let lookup = |key: &str| {
        vars.iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.as_str())
    };
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end_matches('\n');
        if let Some(key) = bare.strip_prefix('{').and_then(|l| l.strip_suffix('}'))
            && lookup(key) == Some("")
        {
            continue;
        }
        let mut rest = line;
        while let Some(open) = rest.find('{') {
            out += &rest[..open];
            rest = &rest[open..];
            let value = rest[1..]
                .find('}')
                .and_then(|close| Some((close, lookup(&rest[1..1 + close])?)));
            match value {
                Some((close, value)) => {
                    out += value;
                    rest = &rest[close + 2..];
                }
                None => {
                    out += "{";
                    rest = &rest[1..];
                }
            }
        }
        out += rest;
    }
    out
}

fn quote(s: &str) -> String {
    toml::Value::String(s.to_owned()).to_string()
}

/// Like `cargo new`: start a repository unless the project is already inside one.
fn git_init(dir: &Path) {
    let inside_repo = Command::new("git")
        .args(["rev-parse", "--is-inside-work-tree"])
        .current_dir(dir)
        .output()
        .is_ok_and(|o| o.status.success());
    if !inside_repo {
        let _ = Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(dir)
            .status();
    }
}

fn git_user_name() -> Option<String> {
    let out = Command::new("git")
        .args(["config", "user.name"])
        .output()
        .ok()?;
    let name = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (out.status.success() && !name.is_empty()).then_some(name)
}

/// `my-game` → `My Game`
fn title_case(package: &str) -> String {
    package
        .split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            chars.next().map_or_else(String::new, |c| {
                c.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `my-game` → `MyGame`
fn type_name(package: &str) -> String {
    title_case(package).replace(' ', "")
}

/// The name of the game's struct: `snake` → `SnakeGame`, `my-game` → `MyGame`, `game` →
/// `GameGame`. Nothing in scope in the template ends in `Game` except the `Game` trait itself, so
/// this name never shadows one the template uses.
fn struct_name(package: &str) -> String {
    let ty = type_name(package);
    if ty.ends_with("Game") && ty != "Game" {
        ty
    } else {
        ty + "Game"
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn meta(author: Option<&str>, description: Option<&str>) -> Meta {
        Meta {
            name: "Snake \"2\"".into(),
            version: "0.1.0".into(),
            author: author.map(Into::into),
            description: description.map(Into::into),
        }
    }

    /// The new game's text files, by path.
    fn render(package: &str, meta: &Meta) -> BTreeMap<String, String> {
        let dep = format!("{{ git = {} }}", quote(RETRO_GIT));
        render_template(&template_vars(package, meta, &dep))
            .into_iter()
            .map(|(path, bytes)| {
                let path = path.to_str().unwrap().replace('\\', "/");
                (path, String::from_utf8(bytes).unwrap())
            })
            .collect()
    }

    #[test]
    fn names() {
        assert_eq!(title_case("my-game_2"), "My Game 2");
        assert_eq!(type_name("snake"), "Snake");
        assert_eq!(type_name("my-game"), "MyGame");
    }

    #[test]
    fn struct_names_end_in_game() {
        assert_eq!(struct_name("snake"), "SnakeGame");
        assert_eq!(struct_name("text"), "TextGame");
        assert_eq!(struct_name("self"), "SelfGame");
        assert_eq!(struct_name("my-game"), "MyGame");
        assert_eq!(struct_name("game"), "GameGame");
        let main = &render("game", &meta(None, None))["src/main.rs"];
        assert!(main.contains("impl Game for GameGame"));
        assert!(main.contains("retro::retro_game!(GameGame);"));
        assert!(main.contains(r#"Text::with_alignment("Snake \"2\"", center"#));
    }

    #[test]
    fn template_files() {
        let files = render("snake", &meta(None, None));
        let paths: Vec<_> = files.keys().map(String::as_str).collect();
        assert_eq!(
            paths,
            [
                ".cargo/config.toml",
                ".claude/skills/retro-game/SKILL.md",
                ".claude/skills/retro-game/reference/api.md",
                ".gitignore",
                "Cargo.toml",
                "rust-toolchain.toml",
                "src/main.rs",
            ]
        );
    }

    /// Every `{key}` left in a rendered `.tmpl` file is one the template meant literally.
    #[test]
    fn placeholders_are_filled() {
        let files = render("snake", &meta(Some("A"), Some("D")));
        let keys: Vec<_> = template_vars("x", &meta(None, None), "")
            .into_iter()
            .map(|(k, _)| format!("{{{k}}}"))
            .collect();
        for (path, text) in &files {
            for key in &keys {
                assert!(!text.contains(key.as_str()), "{path} still has {key}");
            }
        }
        let skill = &files[".claude/skills/retro-game/SKILL.md"];
        assert!(skill.contains(TARGET));
    }

    #[test]
    fn substitute_is_one_pass() {
        let vars = [
            ("a", "{b}".to_owned()),
            ("b", "B".to_owned()),
            ("e", String::new()),
        ];
        assert_eq!(
            substitute("{a} {b} {c} { a }\n{e}\nx{e}\n", &vars),
            "{b} B {c} { a }\nx\n"
        );
    }

    #[test]
    fn generated_files_parse() {
        let files = render("snake", &meta(Some("A"), None));
        let table: toml::Table = files["Cargo.toml"].parse().unwrap();
        let retro = &table["package"]["metadata"]["retro"];
        assert_eq!(retro["name"].as_str(), Some("Snake \"2\""));
        assert_eq!(retro["author"].as_str(), Some("A"));
        assert!(retro.get("description").is_none());
        assert_eq!(retro["icon"].as_str(), Some("icon.png"));
        assert_eq!(retro["banner"].as_str(), Some("banner.png"));
        let bin = &table["bin"][0];
        assert_eq!(bin["name"].as_str(), Some("snake"));
        assert_eq!(bin["test"].as_bool(), Some(false));
        assert!(table["workspace"].as_table().is_some_and(|w| w.is_empty()));
        assert_eq!(
            table["dependencies"]["retro"]["git"].as_str(),
            Some(RETRO_GIT)
        );

        let files = render("snake", &meta(None, Some("D")));
        let table: toml::Table = files["Cargo.toml"].parse().unwrap();
        let retro = &table["package"]["metadata"]["retro"];
        assert!(retro.get("author").is_none());
        assert_eq!(retro["description"].as_str(), Some("D"));

        let config: toml::Table = files[".cargo/config.toml"].parse().unwrap();
        assert_eq!(config["build"]["target"].as_str(), Some(TARGET));
        let _: toml::Table = files["rust-toolchain.toml"].parse().unwrap();
    }
}
