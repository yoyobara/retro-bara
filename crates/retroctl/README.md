# `retroctl`: project tool for retro games

Create, build, flash, package and deploy games for the retro console. It works on
any cargo project whose packages depend on the `retro` crate, whether that's a
standalone game or a workspace with several games.

## Install

```sh
cargo install --git https://github.com/yoyobara/retro-bara retroctl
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
| `icon.png`            | Placeholder launcher icon, replace it with your own                           |

Pass `--retro-path ../retro-bara/crates/retro` to use a local checkout of `retro`,
or `--retro-git <url>` to use a fork.

## Commands

When a command takes a game, it defaults to the game in the current directory, or
to the only game in the project. `--all` selects every game.

| Command                          | What it does                                                                 |
| -------------------------------- | ---------------------------------------------------------------------------- |
| `retroctl new <pkg>`             | Creates `./<pkg>/` (or `--path`). Options: `--name`, `--author`, `--description`, `--retro-git`, `--retro-path` |
| `retroctl list`                  | Lists the games with their id, launcher name and version, and flags any problems with their metadata |
| `retroctl build [games]`         | Runs `cargo build --release` for the selected games (`--debug` builds the debug profile instead) |
| `retroctl run [game] [-- args]`  | Builds the game, flashes it to the console's game slot (`ota_0`) and opens the monitor |
| `retroctl flash <elf> [args]`    | Flashes an already built ELF; this is the cargo runner in new projects       |
| `retroctl package [games]`       | Writes `dist/GAMES/<ID>/{GAME.TOM,GAME.BIN,ICON.RAW}` (change the output folder with `-o`) |
| `retroctl deploy <card> [games]` | Packages the games, copies them to `<card>/GAMES/`, then checks the card     |
| `retroctl check [path]`          | Checks a card, a `dist/` folder or one game folder against the launcher's rules |

Flashing writes only `ota_0`, so the launcher in `factory` stays installed.
`deploy` only overwrites the three game files, so a game's `SAVE.DAT` and any
other files it keeps on the card are left alone.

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
```

With no `icon`, packaging generates a coloured placeholder tile. See
[`GAME_FORMAT.md`](../../GAME_FORMAT.md) for the card format these rules come from.

## Developing retroctl

Inside this repo, run cargo from `crates/retroctl`. Its `rust-toolchain.toml` and
`.cargo/config.toml` override the repo root's console settings.
