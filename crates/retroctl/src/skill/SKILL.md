---
name: retro-game
description: Writes, changes, builds and packages this game for the retro console, an ESP32-S3 handheld with a 320x240 screen and eight buttons. Use for any change to the game's code, art or launcher metadata, and to build, flash, package or deploy it with `retroctl`.
---

# Writing a retro game

This project is a game for the retro console. It is a `no_std` Rust binary for
`{target}` that depends on the `retro` crate, which runs the game loop. `retroctl`
builds it, flashes it and packages it for the console's SD card.

For the `retro` API and the patterns the built-in games use, read
[reference/api.md](reference/api.md) before writing game code.

## Project layout

| File                  | What it is                                                         |
| --------------------- | ------------------------------------------------------------------ |
| `src/main.rs`         | The game: a type that implements `Game`, and `retro::retro_game!(Type);` |
| `Cargo.toml`          | `[package.metadata.retro]` holds what the launcher shows           |
| `icon.png`            | The launcher icon, scaled to {icon_size}x{icon_size}               |
| `banner.png`          | Optional menu cover, scaled to {banner_width}x{banner_height}      |
| `.cargo/config.toml`  | Target, build flags, and `retroctl flash` as the cargo runner      |
| `rust-toolchain.toml` | The `esp` toolchain                                                |

Keep the files in `.cargo/`, `rust-toolchain.toml` and the `[profile.*]` and `[[bin]]`
sections of `Cargo.toml` as they are: the game doesn't build or fit without them.

## Workflow

1. Change the code.
2. Build: `retroctl build`. Fix every error and warning it reports.
3. Package and check: `retroctl package`, then `retroctl check`. `package` builds the
   release profile and writes `dist/GAMES/<ID>/`; `check` validates it the way the
   launcher will. Both must pass before you call a change done.
4. Try it on the console, only if the user has it ready (see below).

These commands need the device:

| Command                 | Needs                        | What it does                                   |
| ----------------------- | ---------------------------- | ---------------------------------------------- |
| `retroctl run`          | The console on USB           | Builds, flashes the game slot, opens the serial monitor |
| `retroctl deploy <card>` | The SD card mounted at `<card>` | Packages the game and copies it onto the card |

Run them only when the user says the console is connected or names the card's mount
point. Otherwise stop after step 3 and tell the user to run `retroctl run` themselves.
Never guess a serial port or a mount point. `retroctl run` doesn't exit on its own: it
keeps the serial monitor open until it's stopped.

`cargo build` and `cargo run` work too (`cargo run` flashes through `retroctl flash`),
but `cargo test` doesn't: there is no test harness for the console's target.

If the build fails because the `esp` toolchain is missing, tell the user to run
`cargo install espup && espup install`. If `espflash` is missing, `cargo install espflash`.

## Hard limits

- The package name, upper-cased, is the game's id on the card. It is at most
  {max_id_len} characters, and it must not change once the game has been released.
  Don't rename the package unless the user asks.
- `[package.metadata.retro]`: `name` at most {max_name_len} characters of printable
  ASCII, `author` at most {max_author_len}, `description` at most {max_description_len}.
  The version comes from `[package] version`, at most {max_version_len} characters.
  Raise it when the user releases a new build.
- The packaged `GAME.BIN` must fit in the game slot: {max_bin_kib} KiB.
- No `std`. Use `core`, and `alloc` if the game needs a heap.
- Holding Start + Select for a second always exits to the launcher. Don't give that
  combination any other meaning.
- `retro` has no sound, no file access and no saves. Don't invent APIs for them; tell the
  user what's missing instead.

## Art

`icon.png` and `banner.png` can be any PNG; packaging scales them and converts them to
RGB565. Draw them at {icon_size}x{icon_size} and {banner_width}x{banner_height} so
nothing gets blurred. Without a `banner` line in `Cargo.toml` the launcher shows a
cartridge with the icon on its label.

## More

- The SD card format: <https://github.com/yoyobara/retro-bara/blob/main/docs/GAME_FORMAT.md>
- `retroctl`: <https://github.com/yoyobara/retro-bara/blob/main/crates/retroctl/README.md>
- Complete games to learn from (Pong, Simon, Snake, Stacker):
  <https://github.com/yoyobara/retro-bara/tree/main/crates/games>
