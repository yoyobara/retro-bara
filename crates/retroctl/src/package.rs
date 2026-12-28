//! Building a game into the `GAMES/<ID>/` directory the launcher reads.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::flash;
use crate::format::{self, BIN_FILE, GAMES_DIR, ICON_FILE, IMAGE_MAGIC, MAX_BIN_LEN, META_FILE};
use crate::game::Game;
use crate::icon;

pub fn build(game: &Game, release: bool) -> Result<()> {
    let mut cmd = game.cargo();
    cmd.args(["build", "-p", &game.package]);
    if release {
        cmd.arg("--release");
    }
    run(&mut cmd, "cargo build")
}

/// Builds `game` and writes `out/GAMES/<ID>/{GAME.TOM,GAME.BIN,ICON.RAW}`. Returns that directory.
/// Expects `build` to have been run for it in release mode.
pub fn package(game: &Game, out: &Path) -> Result<PathBuf> {
    let id = game.id()?;
    let meta = game.meta();
    let problems = meta.problems();
    if !problems.is_empty() {
        bail!(
            "{}: invalid game metadata:\n  - {}\nFix [package.metadata.retro] in {}",
            game.package,
            problems.join("\n  - "),
            game.dir.join("Cargo.toml").display()
        );
    }

    let dir = out.join(GAMES_DIR).join(&id);
    fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;

    // GAME.BIN
    let elf = game.elf(true);
    if !elf.is_file() {
        bail!("{} doesn't exist, build it first", elf.display());
    }
    let bin_path = dir.join(BIN_FILE);
    // Without the console's partition table and flash size, espflash checks the image against
    // its default 4 MB layout and rejects games that would fit in `ota_0`.
    let table = flash::partition_table(&elf)?;
    run(
        Command::new("espflash")
            .args([
                "save-image",
                "--chip",
                "esp32s3",
                "--flash-size",
                flash::FLASH_SIZE,
            ])
            .arg("--partition-table")
            .arg(&table)
            .args(["--target-app-partition", "ota_0"])
            .arg(&elf)
            .arg(&bin_path),
        "espflash save-image (install it with `cargo install espflash`)",
    )?;
    let bin = fs::read(&bin_path).with_context(|| format!("reading {}", bin_path.display()))?;
    if bin.first() != Some(&IMAGE_MAGIC) {
        bail!("{} is not an ESP-IDF app image", bin_path.display());
    }
    if bin.len() as u64 > MAX_BIN_LEN {
        bail!(
            "{} is {} KiB, but the ota_0 partition only holds {} KiB",
            bin_path.display(),
            bin.len() / 1024,
            MAX_BIN_LEN / 1024
        );
    }

    // GAME.TOM
    let tom = meta.to_tom(&format::sha256_hex(&bin));
    if tom.len() > format::MAX_TOM_LEN {
        bail!(
            "{META_FILE} would be {} bytes, max is {}",
            tom.len(),
            format::MAX_TOM_LEN
        );
    }
    fs::write(dir.join(META_FILE), tom)?;

    // ICON.RAW
    let raw = match game.icon_path() {
        Some(path) => icon::from_file(&path)?,
        None => {
            eprintln!(
                "warning: {} has no `icon` in [package.metadata.retro], using a placeholder",
                game.package
            );
            icon::to_raw(&icon::placeholder(&id))
        }
    };
    fs::write(dir.join(ICON_FILE), raw)?;

    Ok(dir)
}

/// Copies a packaged game directory onto the card, leaving other files (like `SAVE.DAT`) alone.
pub fn deploy(packaged: &Path, card: &Path) -> Result<PathBuf> {
    let id = packaged.file_name().context("packaged dir has no name")?;
    let dest = card.join(GAMES_DIR).join(id);
    fs::create_dir_all(&dest).with_context(|| format!("creating {}", dest.display()))?;
    // GAME.BIN goes last: a card pulled out halfway then fails the sha256 check instead of
    // pairing a new binary with stale metadata the launcher would trust.
    for file in [META_FILE, ICON_FILE, BIN_FILE] {
        let to = dest.join(file);
        fs::copy(packaged.join(file), &to).with_context(|| format!("writing {}", to.display()))?;
        fs::File::open(&to)?.sync_all()?;
    }
    Ok(dest)
}

pub fn run(cmd: &mut Command, what: &str) -> Result<()> {
    let status = cmd.status().with_context(|| format!("running {what}"))?;
    if !status.success() {
        bail!("{what} failed ({status})");
    }
    Ok(())
}
