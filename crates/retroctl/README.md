# `retroctl`: project tool for retro games

Create, build, flash, package and deploy games for the retro console. A game is a
cargo package that depends on the `retro` crate; `retroctl` works on the one whose
`Cargo.toml` is nearest to the current directory.

## Install

```sh
cargo install --git https://github.com/yoyobara/retro-bara retroctl
```

From a checkout of this repo, install from the crate's own directory (run from the repo
root, cargo would pick up the console's toolchain and build settings and fail):

```sh
cd crates/retroctl && cargo install --path .
```

Building and flashing games also needs:

- the Xtensa Rust toolchain: `cargo install espup && espup install`
- `espflash`: `cargo install espflash`

## Quick start

```sh
retroctl new snake      # creates ./snake, a game that builds for the console
cd snake
retroctl run            # build, flash over USB, open the serial monitor
retroctl deploy /run/media/$USER/SDCARD   # package and copy onto the SD card
```

`retroctl new` creates a standalone project:

| File                  | Purpose                                                                      |
| --------------------- | ---------------------------------------------------------------------------- |
| `Cargo.toml`          | Depends on `retro` from git, holds the launcher metadata and size-optimised profiles |
| `rust-toolchain.toml` | Selects the `esp` toolchain                                                  |
| `.cargo/config.toml`  | Builds for `xtensa-esp32s3-none-elf`; `cargo run` flashes via `retroctl flash` |
| `src/main.rs`         | A starter `Game`                                                             |
| `icon.png`            | Placeholder icon with the first letter of the game's name, replace it with your own |
| `banner.png`          | Placeholder cover with the game's name, replace it with your own or remove its `banner` line |
| `.claude/skills/retro-game/` | An agent skill: how to write, build and package the game, and a reference for the `retro` API |

Pass `--retro-path ../retro-bara/crates/retro` to use a local checkout of `retro`,
or `--retro-git <url>` to use a fork.

## Commands

| Command                          | What it does                                                                 |
| -------------------------------- | ---------------------------------------------------------------------------- |
| `retroctl new <pkg>`             | Creates `./<pkg>/` (or `--path`). Options: `--name`, `--author`, `--description`, `--retro-git`, `--retro-path` |
| `retroctl build`                 | Runs `cargo build --release` (`--debug` builds the debug profile instead)     |
| `retroctl run [-- args]`         | Builds the game, flashes it to the console's game slot (`ota_0`) and opens the monitor |
| `retroctl flash <elf> [args]`    | Flashes an already built ELF; this is the cargo runner in new projects       |
| `retroctl package`               | Writes `dist/GAMES/<ID>/{GAME.TOM,GAME.BIN,ICON.RAW}`, plus `BANNER.RAW` if the game has a banner and `ASSETS/` if it has assets (change the output folder with `-o`) |
| `retroctl deploy <card>`         | Packages the game, copies it to `<card>/GAMES/<ID>/`, then checks it          |
| `retroctl check [path]`          | Checks a card, a `dist/` folder or one game folder against the launcher's rules |

`new`, `flash` and `check <path>` work anywhere; the others need to run inside a game.

Flashing writes the game to `ota_0` and selects it in `otadata`, so the console starts it
right away. It also refreshes the bootloader and partition table, but the launcher in
`factory` stays installed: hold **Start + Select** to return to it.
`deploy` only overwrites the files `package` writes and replaces `ASSETS/`, so a game's
`SAVE/` directory and any other files on the card are left alone.

## Game metadata

The package name, upper-cased, is the game's id on the SD card, so it can be at most
8 characters. Launcher metadata lives in the game's `Cargo.toml`:

```toml
[package]
name = "snake"        # id: SNAKE
version = "1.2.0"     # -> GAME.TOM `version`

[package.metadata.retro]
name = "Snake"                                   # max 24, printable ASCII (default: package name)
author = "Someone"                               # max 24 (default: first of package.authors)
description = "Eat apples, don't eat yourself."  # max 128 (default: package.description)
icon = "icon.png"                                # a PNG, scaled to 64x64 if needed
banner = "banner.png"                            # optional PNG, scaled to 160x120 if needed
assets = "assets"                                # optional, this is the default if it exists
```

Everything in the assets directory is packaged into `ASSETS/`, for the game to read with
`ctx.assets()`. Names are upper-cased and must then be FAT 8.3 names (`LEVEL1.BIN`,
`levels/map.dat`); packaging stops at one that isn't. Hidden files are left out.

With no `icon`, packaging generates a placeholder tile with the first letter of the name. A `banner` is shown in
the launcher's menu instead of the icon; without one the menu shows a cartridge with the
icon on its label. `retroctl new` generates both images in the game's colour. See [`GAME_FORMAT.md`](../../docs/GAME_FORMAT.md) for the card format these rules come from.

## Developing retroctl

Inside this repo, run cargo from `crates/retroctl`. Its `rust-toolchain.toml` and
`.cargo/config.toml` override the repo root's console settings.
