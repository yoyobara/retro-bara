//! `retroctl new`: scaffolding a game crate and adding it to the workspace.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::format::{self, Meta};
use crate::icon;
use crate::workspace::Workspace;

/// Where `retroctl new` puts games, relative to the workspace root.
pub const GAMES_PATH: &str = "crates/games";

pub struct NewGame {
    pub package: String,
    pub name: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
}

pub fn create(ws: &Workspace, new: NewGame) -> Result<PathBuf> {
    let package = new.package;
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
    format::id_for_package(&package)?;
    if matches!(
        package.as_str(),
        "retro" | "board" | "launcher" | "test" | "core" | "std"
    ) {
        bail!("`{package}` is reserved, pick another name");
    }
    if ws.games.iter().any(|g| g.package == package) {
        bail!("a game named `{package}` already exists");
    }

    let author = new.author.or_else(git_user_name);
    let meta = Meta {
        name: new.name.unwrap_or_else(|| title_case(&package)),
        version: "0.1.0".into(),
        author,
        description: new.description,
    };
    let problems = meta.problems();
    if !problems.is_empty() {
        bail!("{}", problems.join("\n"));
    }

    let rel = format!("{GAMES_PATH}/{package}");
    let dir = ws.root.join(&rel);
    if dir.exists() {
        bail!("{} already exists", dir.display());
    }
    fs::create_dir_all(dir.join("src"))?;
    fs::write(dir.join("Cargo.toml"), cargo_toml(&package, &meta))?;
    fs::write(
        dir.join("build.rs"),
        "fn main() {\n    println!(\"cargo:rustc-link-arg=-Tlinkall.x\");\n}\n",
    )?;
    fs::write(dir.join("src/main.rs"), main_rs(&package, &meta.name))?;
    icon::placeholder(&package.to_ascii_uppercase())
        .save(dir.join("icon.png"))
        .context("writing icon.png")?;

    add_member(&ws.root, &rel)?;
    Ok(dir)
}

fn cargo_toml(package: &str, meta: &Meta) -> String {
    let quote = |s: &str| toml::Value::String(s.to_owned()).to_string();
    let mut out = format!(
        "[package]\nname = \"{package}\"\nversion = {}\nedition = \"2024\"\n\n\
         [dependencies]\nretro.workspace = true\n\n\
         # Shown in the launcher; see GAME_FORMAT.md. The version comes from [package].\n\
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
    out += "icon = \"icon.png\"\n";
    out
}

fn main_rs(package: &str, name: &str) -> String {
    let ty = type_name(package);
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

/// Appends `member` to `[workspace] members`, keeping the manifest's formatting.
fn add_member(root: &Path, member: &str) -> Result<()> {
    let path = root.join("Cargo.toml");
    let mut doc: toml_edit::DocumentMut = fs::read_to_string(&path)?.parse()?;
    let members = doc["workspace"]["members"]
        .as_array_mut()
        .context("[workspace] members is not an array")?;
    if !members.iter().any(|m| m.as_str() == Some(member)) {
        members.push(member);
    }
    fs::write(&path, doc.to_string())?;
    Ok(())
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
    fn manifest_parses() {
        let meta = Meta {
            name: "Snake \"2\"".into(),
            version: "0.1.0".into(),
            author: Some("A".into()),
            description: None,
        };
        let table: toml::Table = cargo_toml("snake", &meta).parse().unwrap();
        let retro = &table["package"]["metadata"]["retro"];
        assert_eq!(retro["name"].as_str(), Some("Snake \"2\""));
        assert_eq!(retro["icon"].as_str(), Some("icon.png"));
    }
}
