//! Finding the retro workspace and the games in it.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::format::{self, Meta};

/// Target the firmware is built for (`.cargo/config.toml`).
pub const TARGET: &str = "xtensa-esp32s3-none-elf";

pub struct Workspace {
    pub root: PathBuf,
    pub target_dir: PathBuf,
    pub games: Vec<Game>,
}

/// A workspace package that depends on `retro`.
pub struct Game {
    pub package: String,
    pub version: String,
    pub bin: String,
    pub dir: PathBuf,
    pub authors: Vec<String>,
    pub description: Option<String>,
    pub retro: RetroMetadata,
}

/// `[package.metadata.retro]` in a game's `Cargo.toml`.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetroMetadata {
    pub name: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub icon: Option<PathBuf>,
}

impl Game {
    pub fn id(&self) -> Result<String> {
        format::id_for_package(&self.package)
    }

    /// `GAME.TOM` fields, falling back to the `[package]` ones.
    pub fn meta(&self) -> Meta {
        let author = self.retro.author.clone().or_else(|| {
            // Cargo's `authors` entries look like `Name <email>`; keep the name.
            self.authors
                .first()
                .map(|a| a.split('<').next().unwrap_or(a).trim().to_owned())
        });
        Meta {
            name: self
                .retro
                .name
                .clone()
                .unwrap_or_else(|| self.package.clone()),
            version: self.version.clone(),
            author: author.filter(|a| !a.is_empty()),
            description: self.retro.description.clone().or(self.description.clone()),
        }
    }

    pub fn icon_path(&self) -> Option<PathBuf> {
        self.retro.icon.as_ref().map(|icon| self.dir.join(icon))
    }

    pub fn elf(&self, ws: &Workspace, release: bool) -> PathBuf {
        let profile = if release { "release" } else { "debug" };
        ws.target_dir.join(TARGET).join(profile).join(&self.bin)
    }
}

impl Workspace {
    /// Loads the workspace containing `start` (or `RETRO_ROOT`, if set).
    pub fn load(start: &Path) -> Result<Self> {
        let root = match std::env::var_os("RETRO_ROOT") {
            Some(root) => PathBuf::from(root),
            None => find_root(start)?,
        };
        let output = cargo(&root)
            .args(["metadata", "--no-deps", "--format-version", "1"])
            .output()
            .context("running `cargo metadata`")?;
        if !output.status.success() {
            bail!(
                "`cargo metadata` failed:\n{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let metadata: CargoMetadata =
            serde_json::from_slice(&output.stdout).context("parsing `cargo metadata`")?;

        let mut games = Vec::new();
        for pkg in metadata.packages {
            if pkg.name == "retro" || !pkg.dependencies.iter().any(|d| d.name == "retro") {
                continue;
            }
            let Some(bin) = pkg
                .targets
                .iter()
                .find(|t| t.kind.iter().any(|k| k == "bin"))
            else {
                continue;
            };
            let retro = match pkg.metadata.as_ref().and_then(|m| m.get("retro")) {
                Some(value) => RetroMetadata::deserialize(value).with_context(|| {
                    format!(
                        "invalid [package.metadata.retro] in {}",
                        pkg.manifest_path.display()
                    )
                })?,
                None => RetroMetadata::default(),
            };
            games.push(Game {
                bin: bin.name.clone(),
                dir: pkg.manifest_path.parent().unwrap().to_owned(),
                package: pkg.name,
                version: pkg.version,
                authors: pkg.authors,
                description: pkg.description,
                retro,
            });
        }
        games.sort_by(|a, b| a.package.cmp(&b.package));

        Ok(Self {
            root,
            target_dir: metadata.target_directory,
            games,
        })
    }

    pub fn game(&self, name: &str) -> Result<&Game> {
        self.games
            .iter()
            .find(|g| g.package == name || g.package.eq_ignore_ascii_case(name))
            .with_context(|| format!("no game named `{name}`. Games: {}", self.game_names()))
    }

    /// The games named on the command line; with none, the one around `cwd`, or the only one.
    pub fn select(&self, names: &[String], all: bool, cwd: &Path) -> Result<Vec<&Game>> {
        if all {
            if self.games.is_empty() {
                bail!("there are no games in the workspace yet, create one with `retroctl new`");
            }
            return Ok(self.games.iter().collect());
        }
        if !names.is_empty() {
            return names.iter().map(|n| self.game(n)).collect();
        }
        if let Some(game) = self.games.iter().find(|g| cwd.starts_with(&g.dir)) {
            return Ok(vec![game]);
        }
        match self.games.as_slice() {
            [game] => Ok(vec![game]),
            [] => bail!("there are no games in the workspace yet, create one with `retroctl new`"),
            _ => bail!("which game? Pass one of: {}, or --all", self.game_names()),
        }
    }

    fn game_names(&self) -> String {
        let names: Vec<_> = self.games.iter().map(|g| g.package.as_str()).collect();
        if names.is_empty() {
            "(none)".into()
        } else {
            names.join(", ")
        }
    }

    pub fn cargo(&self) -> Command {
        cargo(&self.root)
    }
}

/// The nearest ancestor that is a cargo workspace and holds `crates/retro`.
fn find_root(start: &Path) -> Result<PathBuf> {
    for dir in start.ancestors() {
        let manifest = dir.join("Cargo.toml");
        if dir.join("crates/retro/Cargo.toml").is_file() && manifest.is_file() {
            let text = std::fs::read_to_string(&manifest)?;
            if text.parse::<toml::Table>()?.contains_key("workspace") {
                return Ok(dir.to_owned());
            }
        }
    }
    bail!(
        "not inside a retro workspace (no parent has `crates/retro`). \
         Run from the repo or set RETRO_ROOT"
    )
}

/// `cargo` run in the workspace, so its `rust-toolchain.toml` and `.cargo/config.toml` apply.
pub fn cargo(root: &Path) -> Command {
    let mut cmd = Command::new("cargo");
    cmd.current_dir(root);
    // When `retroctl` itself runs under `cargo run`, these point at the host toolchain and
    // would override the workspace's `esp` toolchain.
    for (key, _) in std::env::vars_os() {
        let Some(key) = key.to_str() else { continue };
        if matches!(key, "RUSTUP_TOOLCHAIN" | "CARGO" | "RUSTC" | "RUSTDOC")
            || key.starts_with("CARGO_PKG_")
            || key.starts_with("CARGO_MANIFEST_")
            || matches!(
                key,
                "CARGO_CRATE_NAME" | "CARGO_BIN_NAME" | "CARGO_PRIMARY_PACKAGE"
            )
        {
            cmd.env_remove(key);
        }
    }
    cmd
}

#[derive(Deserialize)]
struct CargoMetadata {
    packages: Vec<Package>,
    target_directory: PathBuf,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    version: String,
    authors: Vec<String>,
    description: Option<String>,
    manifest_path: PathBuf,
    dependencies: Vec<Dependency>,
    targets: Vec<Target>,
    metadata: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
}

#[derive(Deserialize)]
struct Target {
    name: String,
    kind: Vec<String>,
}
