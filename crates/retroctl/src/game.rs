//! The game `retroctl` works on: the cargo package around the current directory.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::format::{self, Meta};

/// Target retro games are built for.
pub const TARGET: &str = "xtensa-esp32s3-none-elf";

pub struct Game {
    pub package: String,
    pub version: String,
    pub bin: String,
    pub dir: PathBuf,
    pub target_dir: PathBuf,
    pub authors: Vec<String>,
    pub description: Option<String>,
    pub retro: RetroMetadata,
}

/// `[package.metadata.retro]` in the game's `Cargo.toml`.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetroMetadata {
    pub name: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub icon: Option<PathBuf>,
    pub banner: Option<PathBuf>,
    pub assets: Option<PathBuf>,
}

impl Game {
    /// Loads the package whose `Cargo.toml` is nearest to `cwd`.
    pub fn load(cwd: &Path) -> Result<Self> {
        let manifest = locate_manifest(cwd)?;
        let output = cargo(cwd)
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

        let Some(pkg) = metadata
            .packages
            .into_iter()
            .find(|p| p.manifest_path == manifest)
        else {
            bail!(
                "{} has no [package]; run this from a game's directory",
                manifest.display()
            );
        };
        if !pkg.dependencies.iter().any(|d| d.name == "retro") {
            bail!(
                "`{}` is not a retro game: it doesn't depend on `retro`",
                pkg.name
            );
        }
        let Some(bin) = pkg
            .targets
            .iter()
            .find(|t| t.kind.iter().any(|k| k == "bin"))
        else {
            bail!("`{}` has no binary target", pkg.name);
        };
        let retro = match pkg.metadata.as_ref().and_then(|m| m.get("retro")) {
            Some(value) => RetroMetadata::deserialize(value).with_context(|| {
                format!("invalid [package.metadata.retro] in {}", manifest.display())
            })?,
            None => RetroMetadata::default(),
        };

        Ok(Self {
            bin: bin.name.clone(),
            dir: manifest.parent().unwrap().to_owned(),
            target_dir: metadata.target_directory,
            package: pkg.name,
            version: pkg.version,
            authors: pkg.authors,
            description: pkg.description,
            retro,
        })
    }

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

    pub fn banner_path(&self) -> Option<PathBuf> {
        self.retro.banner.as_ref().map(|b| self.dir.join(b))
    }

    /// The directory packaged as `ASSETS/`: `assets` if it's set, otherwise `assets/` if the
    /// crate has one.
    pub fn assets_path(&self) -> Option<PathBuf> {
        match &self.retro.assets {
            Some(assets) => Some(self.dir.join(assets)),
            None => Some(self.dir.join("assets")).filter(|dir| dir.is_dir()),
        }
    }

    pub fn elf(&self, release: bool) -> PathBuf {
        let profile = if release { "release" } else { "debug" };
        self.target_dir.join(TARGET).join(profile).join(&self.bin)
    }

    /// Where `package` writes by default.
    pub fn dist_dir(&self) -> PathBuf {
        self.dir.join("dist")
    }

    /// `cargo` run in the game's directory.
    pub fn cargo(&self) -> Command {
        cargo(&self.dir)
    }
}

/// The nearest `Cargo.toml` at or above `cwd`.
fn locate_manifest(cwd: &Path) -> Result<PathBuf> {
    let output = cargo(cwd)
        .args(["locate-project", "--message-format", "plain"])
        .output()
        .context("running `cargo locate-project`")?;
    if !output.status.success() {
        bail!(
            "not inside a game. Create one with `retroctl new <name>`, \
             or run this from a game's directory"
        );
    }
    Ok(PathBuf::from(String::from_utf8(output.stdout)?.trim()))
}

/// `cargo` run in `dir`, so the game's `rust-toolchain.toml` and `.cargo/config.toml` apply.
pub fn cargo(dir: &Path) -> Command {
    let mut cmd = Command::new("cargo");
    cmd.current_dir(dir);
    // When `retroctl` itself runs under `cargo run`, these point at its own toolchain and
    // would override the game's `esp` toolchain.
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
