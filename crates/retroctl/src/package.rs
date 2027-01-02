//! Building a game into the `GAMES/<ID>/` directory the launcher reads.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::flash;
use crate::format::{
    self, ASSETS_DIR, BANNER_FILE, BANNER_HEIGHT, BANNER_WIDTH, BIN_FILE, GAMES_DIR, ICON_FILE,
    ICON_SIZE, IMAGE_MAGIC, MAX_BIN_LEN, META_FILE,
};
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

/// Builds `game` and writes `out/GAMES/<ID>/{GAME.TOM,GAME.BIN,ICON.RAW}`, plus `BANNER.RAW` if it
/// has a banner and `ASSETS/` if it has assets. Returns that directory.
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
        Some(path) => icon::from_file(&path, ICON_SIZE, ICON_SIZE)?,
        None => {
            eprintln!(
                "warning: {} has no `icon` in [package.metadata.retro], using a placeholder",
                game.package
            );
            icon::to_raw(&icon::placeholder(&id, &meta.name))
        }
    };
    fs::write(dir.join(ICON_FILE), raw)?;

    // BANNER.RAW
    let banner = dir.join(BANNER_FILE);
    match game.banner_path() {
        Some(path) => {
            let raw = icon::from_file(&path, BANNER_WIDTH, BANNER_HEIGHT)?;
            fs::write(banner, raw)?;
        }
        // Left over from when the game had one.
        None if banner.exists() => fs::remove_file(banner)?,
        None => {}
    }

    // ASSETS/, rebuilt from scratch so files deleted from the game go too.
    let assets = dir.join(ASSETS_DIR);
    if assets.exists() {
        fs::remove_dir_all(&assets).with_context(|| format!("removing {}", assets.display()))?;
    }
    if let Some(src) = game.assets_path() {
        if !src.is_dir() {
            bail!(
                "`assets` in [package.metadata.retro] is {}, which isn't a directory",
                src.display()
            );
        }
        copy_assets(&src, &assets)?;
    }

    Ok(dir)
}

/// Copies the tree at `src` to `dest`, upper-casing names, which must then be FAT 8.3 names.
/// Hidden files (starting with `.`) are left out.
fn copy_assets(src: &Path, dest: &Path) -> Result<()> {
    fs::create_dir_all(dest).with_context(|| format!("creating {}", dest.display()))?;
    let mut entries: Vec<_> = fs::read_dir(src)
        .with_context(|| format!("reading {}", src.display()))?
        .collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    let mut seen = std::collections::HashMap::new();
    for entry in entries {
        let from = entry.path();
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            bail!("{} isn't a UTF-8 name", from.display());
        };
        if name.starts_with('.') {
            continue;
        }
        let card_name = name.to_ascii_uppercase();
        format::check_asset_name(&card_name)
            .with_context(|| format!("can't package {}", from.display()))?;
        if let Some(other) = seen.insert(card_name.clone(), name.clone()) {
            bail!(
                "{} and {other} would both be {card_name} on the card",
                from.display()
            );
        }
        let to = dest.join(&card_name);
        // Follows links, like `fs::copy`.
        if fs::metadata(&from)?.is_dir() {
            copy_assets(&from, &to)?;
        } else {
            fs::copy(&from, &to).with_context(|| format!("copying {}", from.display()))?;
        }
    }
    Ok(())
}

/// Copies the tree at `src` to `dest` as is, syncing every file.
fn copy_tree(src: &Path, dest: &Path) -> Result<()> {
    fs::create_dir_all(dest).with_context(|| format!("creating {}", dest.display()))?;
    for entry in fs::read_dir(src).with_context(|| format!("reading {}", src.display()))? {
        let entry = entry?;
        let (from, to) = (entry.path(), dest.join(entry.file_name()));
        if entry.file_type()?.is_dir() {
            copy_tree(&from, &to)?;
        } else {
            fs::copy(&from, &to).with_context(|| format!("writing {}", to.display()))?;
            fs::File::open(&to)?.sync_all()?;
        }
    }
    Ok(())
}

/// Copies a packaged game directory onto the card. `ASSETS/` is replaced as a whole; other files,
/// such as the game's `SAVE/`, are left alone.
pub fn deploy(packaged: &Path, card: &Path) -> Result<PathBuf> {
    let id = packaged.file_name().context("packaged dir has no name")?;
    let dest = card.join(GAMES_DIR).join(id);
    fs::create_dir_all(&dest).with_context(|| format!("creating {}", dest.display()))?;

    let assets = dest.join(ASSETS_DIR);
    if packaged.join(ASSETS_DIR).is_dir() {
        if assets.exists() {
            fs::remove_dir_all(&assets)
                .with_context(|| format!("removing {}", assets.display()))?;
        }
        copy_tree(&packaged.join(ASSETS_DIR), &assets)?;
    } else if assets.exists() {
        // Someone may have put it there by hand, so don't delete it.
        eprintln!(
            "warning: the game has no assets, but the card has {}",
            assets.display()
        );
    }
    // GAME.BIN goes last: a card pulled out halfway then fails the sha256 check instead of
    // pairing a new binary with stale metadata the launcher would trust.
    for file in [META_FILE, ICON_FILE, BANNER_FILE, BIN_FILE] {
        if file == BANNER_FILE && !packaged.join(file).exists() {
            // Someone may have put it there by hand, so don't delete it.
            if dest.join(file).exists() {
                eprintln!(
                    "warning: the game has no `banner`, but the launcher will show the existing {}",
                    dest.join(file).display()
                );
            }
            continue;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deploys_the_banner_if_there_is_one() {
        let root = std::env::temp_dir().join(format!("retroctl-deploy-{}", std::process::id()));
        let packaged = root.join("DEMO");
        let card = root.join("card");
        fs::create_dir_all(&packaged).unwrap();
        fs::create_dir_all(&card).unwrap();
        for file in [META_FILE, ICON_FILE, BIN_FILE] {
            fs::write(packaged.join(file), file).unwrap();
        }

        let dest = deploy(&packaged, &card).unwrap();
        assert!(dest.join(BIN_FILE).exists());
        assert!(!dest.join(BANNER_FILE).exists());

        fs::write(packaged.join(BANNER_FILE), "new").unwrap();
        deploy(&packaged, &card).unwrap();
        assert_eq!(fs::read(dest.join(BANNER_FILE)).unwrap(), b"new");

        // A banner that's only on the card is kept.
        fs::remove_file(packaged.join(BANNER_FILE)).unwrap();
        deploy(&packaged, &card).unwrap();
        assert!(dest.join(BANNER_FILE).exists());

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn packages_assets_in_upper_case() {
        let root = std::env::temp_dir().join(format!("retroctl-assets-{}", std::process::id()));
        let src = root.join("assets");
        fs::create_dir_all(src.join("levels")).unwrap();
        fs::write(src.join("font.bin"), "font").unwrap();
        fs::write(src.join("levels").join("Level1.dat"), "1").unwrap();
        fs::write(src.join(".gitkeep"), "").unwrap();

        let dest = root.join("ASSETS");
        copy_assets(&src, &dest).unwrap();
        assert_eq!(fs::read(dest.join("FONT.BIN")).unwrap(), b"font");
        assert_eq!(
            fs::read(dest.join("LEVELS").join("LEVEL1.DAT")).unwrap(),
            b"1"
        );
        assert!(!dest.join(".GITKEEP").exists());

        fs::write(src.join("FONT.BIN"), "clash").unwrap();
        assert!(copy_assets(&src, &root.join("CLASH")).is_err());
        fs::remove_file(src.join("FONT.BIN")).unwrap();
        fs::write(src.join("too-long-name.png"), "").unwrap();
        assert!(copy_assets(&src, &root.join("LONG")).is_err());

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn deploy_replaces_assets_and_keeps_saves() {
        let root = std::env::temp_dir().join(format!("retroctl-saves-{}", std::process::id()));
        let packaged = root.join("DEMO");
        let card = root.join("card");
        fs::create_dir_all(packaged.join(ASSETS_DIR)).unwrap();
        for file in [META_FILE, ICON_FILE, BIN_FILE] {
            fs::write(packaged.join(file), file).unwrap();
        }
        fs::write(packaged.join(ASSETS_DIR).join("NEW.BIN"), "new").unwrap();

        let dest = card.join(GAMES_DIR).join("DEMO");
        let save = dest.join("SAVE").join("BEST.DAT");
        fs::create_dir_all(save.parent().unwrap()).unwrap();
        fs::write(&save, "42").unwrap();
        fs::create_dir_all(dest.join(ASSETS_DIR)).unwrap();
        fs::write(dest.join(ASSETS_DIR).join("OLD.BIN"), "old").unwrap();

        deploy(&packaged, &card).unwrap();
        assert_eq!(
            fs::read(dest.join(ASSETS_DIR).join("NEW.BIN")).unwrap(),
            b"new"
        );
        assert!(!dest.join(ASSETS_DIR).join("OLD.BIN").exists());
        assert_eq!(fs::read(&save).unwrap(), b"42");

        fs::remove_dir_all(&root).unwrap();
    }
}
