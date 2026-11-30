# `retroctl`: project tool for retro games

A host-side CLI for creating, building, flashing, packaging and deploying games
built on the `retro` crate.

## Install

Run this from this directory. Its `rust-toolchain.toml` and `.cargo/config.toml`
make it build with stable Rust for your machine, not for the console:

```sh
cd crates/retroctl
cargo install --path .
```

Building, packaging and flashing games still need the `esp` toolchain and
`espflash`. Source `~/export-esp.sh` first.

## Commands

Run these anywhere inside the repo, or set `RETRO_ROOT` to the repo path. When a
command takes a game, it defaults to the game in the current directory, or to the
only game if there is just one. `--all` selects every game.

| Command                            | What it does                                                                 |
| ---------------------------------- | ---------------------------------------------------------------------------- |
| `retroctl new <pkg>`               | Creates `crates/games/<pkg>/` with a starter game and `icon.png`, and adds it to the workspace. Options: `--name`, `--author`, `--description` |
| `retroctl list`                    | Lists the games with their id, launcher name and version, and flags any problems with their metadata |
| `retroctl build [games] [--all]`   | Runs `cargo build --release` for the selected games (`--debug` builds the debug profile instead) |
| `retroctl run [game] [-- args]`    | Flashes the game to `ota_0` over USB and opens the monitor (passes the rest to espflash) |
| `retroctl package [games]`         | Writes `dist/GAMES/<ID>/{GAME.TOM,GAME.BIN,ICON.RAW}` (change the output folder with `-o`) |
| `retroctl deploy <card> [games]`   | Packages the games, copies them to `<card>/GAMES/`, then checks the card     |
| `retroctl check [path]`            | Checks a card, a `dist/` folder or one game folder against the launcher's rules |

`deploy` only overwrites the three game files, so a game's `SAVE.DAT` and any
other files it keeps on the card are left alone.

## Game metadata

A game is any workspace package that depends on `retro`. The package name,
upper-cased, is the game's id on the card, so it can be at most 8 characters.
Launcher metadata lives in the game's `Cargo.toml`:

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
