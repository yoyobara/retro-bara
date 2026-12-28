//! `retroctl new`: creating a standalone game project.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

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

    fs::create_dir_all(dir.join("src")).with_context(|| format!("creating {}", dir.display()))?;
    fs::create_dir_all(dir.join(".cargo"))?;
    fs::write(
        dir.join("Cargo.toml"),
        cargo_toml(package, &meta, &retro_dep),
    )?;
    fs::write(dir.join("rust-toolchain.toml"), RUST_TOOLCHAIN)?;
    fs::write(dir.join(".cargo/config.toml"), cargo_config())?;
    fs::write(dir.join(".gitignore"), "/target\n/dist\n")?;
    fs::write(dir.join("src/main.rs"), main_rs(package, &meta.name))?;
    let id = package.to_ascii_uppercase();
    icon::placeholder(&id, &meta.name)
        .save(dir.join("icon.png"))
        .context("writing icon.png")?;
    icon::placeholder_banner(&id, &meta.name)
        .save(dir.join("banner.png"))
        .context("writing banner.png")?;
    write_skill(dir)?;
    git_init(dir);
    Ok(())
}

/// Where `new` puts the agent skill for writing the game.
const SKILL_DIR: &str = ".claude/skills/retro-game";

/// Writes the agent skill: `SKILL.md`, and `reference/api.md` for the `retro` API.
fn write_skill(dir: &Path) -> Result<()> {
    let skill = dir.join(SKILL_DIR);
    fs::create_dir_all(skill.join("reference"))
        .with_context(|| format!("creating {}", skill.display()))?;
    fs::write(skill.join("SKILL.md"), skill_md())?;
    fs::write(skill.join("reference/api.md"), include_str!("skill/api.md"))?;
    Ok(())
}

/// `skill/SKILL.md` with the console's limits filled in from the format's constants.
fn skill_md() -> String {
    let values = [
        ("{target}", TARGET.to_owned()),
        ("{max_id_len}", MAX_ID_LEN.to_string()),
        ("{max_name_len}", MAX_NAME_LEN.to_string()),
        ("{max_author_len}", MAX_AUTHOR_LEN.to_string()),
        ("{max_description_len}", MAX_DESCRIPTION_LEN.to_string()),
        ("{max_version_len}", MAX_VERSION_LEN.to_string()),
        ("{max_bin_kib}", (MAX_BIN_LEN / 1024).to_string()),
        ("{icon_size}", ICON_SIZE.to_string()),
        ("{banner_width}", BANNER_WIDTH.to_string()),
        ("{banner_height}", BANNER_HEIGHT.to_string()),
    ];
    values.iter().fold(
        include_str!("skill/SKILL.md").to_owned(),
        |md, (key, value)| md.replace(key, value),
    )
}

const RUST_TOOLCHAIN: &str = "\
# The Xtensa toolchain, installed with `espup install`.
[toolchain]
channel = \"esp\"
";

fn cargo_config() -> String {
    format!(
        r#"[build]
target = "{TARGET}"

[target.{TARGET}]
# `cargo run` flashes the game to the console's game slot and opens the serial monitor.
runner = "retroctl flash"
rustflags = [
  "-C", "link-arg=-nostartfiles",
  "-C", "link-arg=-Tlinkall.x",
  "-Z", "stack-protector=all",
]

[unstable]
build-std = ["alloc", "core"]

[env]
ESP_LOG = "info"
"#
    )
}

fn cargo_toml(package: &str, meta: &Meta, retro_dep: &str) -> String {
    let mut out = format!(
        "[package]\nname = \"{package}\"\nversion = {}\nedition = \"2024\"\n\n\
         # Its own workspace, so it builds even when created inside another one.\n\
         [workspace]\n\n\
         # There is no `test` crate for the console's target, so the binary has no test harness.\n\
         [[bin]]\nname = \"{package}\"\npath = \"src/main.rs\"\ntest = false\nbench = false\n\n\
         [dependencies]\nretro = {retro_dep}\n\n\
         # Shown in the launcher. The version comes from [package].\n\
         [package.metadata.retro]\nname = {}\n",
        quote(&meta.version),
        quote(&meta.name)
    );
    if let Some(author) = &meta.author {
        out += &format!("author = {}\n", quote(author));
    }
    match &meta.description {
        Some(d) => out += &format!("description = {}\n", quote(d)),
        None => out += "# description = \"Up to 128 characters, shown on the detail screen.\"\n",
    }
    out += "icon = \"icon.png\"      # 64x64\n";
    out +=
        "banner = \"banner.png\"  # 160x120, shown in the menu instead of the icon; optional\n\n";
    out += "\
# Unoptimised builds are too big and slow for the console.
[profile.dev]
opt-level = \"s\"

[profile.release]
codegen-units = 1
debug = 2
lto = \"fat\"
opt-level = \"s\"
";
    out
}

fn main_rs(package: &str, name: &str) -> String {
    let ty = struct_name(package);
    format!(
        r#"#![no_std]
#![no_main]

use retro::embedded_graphics::{{
    mono_font::{{MonoTextStyle, ascii::FONT_10X20}},
    text::{{Alignment, Text}},
}};
use retro::prelude::*;

struct {ty} {{
    drawn: bool,
}}

impl Game for {ty} {{
    fn init(_ctx: &mut Context) -> Self {{
        Self {{ drawn: false }}
    }}

    fn update(&mut self, _ctx: &mut Context) {{}}

    fn draw(&mut self, gfx: &mut Gfx) {{
        // The screen keeps what was drawn last, so only redraw what changed.
        if self.drawn {{
            return;
        }}
        gfx.clear(Rgb565::BLACK).ok();
        let style = MonoTextStyle::new(&FONT_10X20, Rgb565::WHITE);
        let center = gfx.bounding_box().center();
        Text::with_alignment({name:?}, center, style, Alignment::Center)
            .draw(gfx)
            .ok();
        self.drawn = true;
    }}
}}

retro::retro_game!({ty});
"#
    )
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
    use super::*;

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
        let main = main_rs("game", "Game");
        assert!(main.contains("impl Game for GameGame"));
        assert!(main.contains("retro::retro_game!(GameGame);"));
    }

    #[test]
    fn generated_files_parse() {
        let meta = Meta {
            name: "Snake \"2\"".into(),
            version: "0.1.0".into(),
            author: Some("A".into()),
            description: None,
        };
        let dep = format!("{{ git = {} }}", quote(RETRO_GIT));
        let table: toml::Table = cargo_toml("snake", &meta, &dep).parse().unwrap();
        let retro = &table["package"]["metadata"]["retro"];
        assert_eq!(retro["name"].as_str(), Some("Snake \"2\""));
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

        let config: toml::Table = cargo_config().parse().unwrap();
        assert_eq!(config["build"]["target"].as_str(), Some(TARGET));
        let _: toml::Table = RUST_TOOLCHAIN.parse().unwrap();
    }
}
