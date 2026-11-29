# Plan: `retro` — game development platform crate

## Context
Right now a game for the console has to depend on `board` directly. It has to wire up esp-hal init, the heap, `esp_app_desc!`, a `build.rs` with `-Tlinkall.x`, its own poll loop and its own redraw logic. It also has to hand-build `GAME.BIN`, `GAME.TOM` and `ICON.RAW` (see `GAME_FORMAT.md`). The goal is one crate a game developer depends on: they implement a `Game` trait, call one macro, run one packaging script, and never touch `board`, esp-hal or the SPI details.

Decisions made (with the user):
- **Game trait + engine loop.** The platform owns `main`, timing, input, presenting frames and exiting.
- **Framebuffer + dirty tiles.** Games draw freely with embedded-graphics into RAM. Only tiles that changed go over the shared 20 MHz SPI bus, where a full frame costs about 61 ms.
- Hardware only, no simulator. Keep the backend internal so one could be added later.
- v1 scope: **exit-to-launcher combo**, **save data on SD**, **packaging script**. Sprites and tilemaps are left out of v1.

## Crate layout
New workspace member `crates/retro` (package `retro`):

```
crates/retro/src/
  lib.rs        // pub API, re-exports (embedded-graphics prelude, Rgb565, Button…)
  game.rs       // Game trait, game! macro
  engine.rs     // run loop: init, frame pacing, input, present, exit combo
  gfx.rs        // Framebuffer (DrawTarget) + dirty-tile tracking + present()
  input.rs      // Input view over board::ButtonEvents
  save.rs       // SaveData: load/save GAMES/<ID>/SAVE.DAT
  system.rs     // exit_to_launcher(): erase otadata + software_reset
```

Dependencies: `board`, `esp-hal`, `esp-bootloader-esp-idf`, `esp-backtrace`, `esp-println`, `esp-alloc`, `esp-storage`, `embedded-sdmmc`, `embedded-graphics`, `log`, `static_cell`. All of these are already in `[workspace.dependencies]`. The game depends only on `retro`.

## Public API (target shape)

```rust
#![no_std] #![no_main]
use retro::prelude::*;

struct Snake { /* … */ }

impl Game for Snake {
    const FPS: u32 = 30;                          // default 30
    fn init(ctx: &mut Context) -> Self { … }       // can call ctx.save().load(..)
    fn update(&mut self, ctx: &mut Context) { … }  // ctx.input().pressed(Button::A), ctx.frame(), ctx.save()
    fn draw(&mut self, gfx: &mut Gfx) { … }        // gfx: DrawTarget<Color = Rgb565>, 240×320
}

retro::game!(Snake);   // optional: retro::game!(Snake, heap = 96 * 1024);
```

- `Context`: `input() -> Input` (`held/pressed/released(Button)`, `any_pressed()`), `frame() -> u64`, `dt() -> Duration`, `save() -> &mut SaveData`, `exit()` (returns to the launcher), `id() -> &str`.
- `Gfx`: a newtype over the framebuffer. It implements `DrawTarget<Color = Rgb565>` and `OriginDimensions`, with fast `fill_solid`, `clear` and `fill_contiguous`. All of embedded-graphics, embedded-text and embedded-layout then work unchanged.
- `prelude` re-exports `Game`, `Context`, `Gfx`, `Button`, `Rgb565`, and `embedded_graphics::prelude::*`.

## Key internals

### `game!` macro (`game.rs`)
It expands, in the game crate, to:
- `$crate::__private::esp_app_desc!()`. It has to expand in the game crate so the app descriptor carries the game's own `CARGO_PKG_NAME`/`VERSION`.
- `$crate::__private::esp_backtrace` linked as the panic handler.
- A `#[esp_hal::main]` entry (through the re-export) that runs heap init (`esp_alloc::heap_allocator!`, default 64 KiB) and then `$crate::engine::run::<$game>(env!("CARGO_PKG_NAME"))`.
- **Verify early:** check that `#[esp_hal::main]` and `esp_app_desc!` work through a re-exported path. If either hard-codes `::esp_hal`, have the game depend on `esp-hal` directly, or move the entry into `retro` and call an `extern "Rust"` symbol that the macro defines.

**Game ID = package name upper-cased** (for example `snake` → `SNAKE`). That single value names the save directory and the SD directory the packager produces. The packager checks it against the 8.3 rules (1–8 chars, `[a-z0-9_-]`).

### Linker script
Move `-Tlinkall.x` from `crates/launcher/build.rs` into `.cargo/config.toml` `[target.xtensa-esp32s3-none-elf] rustflags`, so games need no `build.rs`. Keep the launcher's `linker_be_nice` / linker check, but delete its `-Tlinkall.x` line.

### Engine loop (`engine.rs`)
1. `esp_hal::init` (max CPU clock), then `board::Board::new`. The engine destructures `Board` the same way `launcher/src/main.rs` does.
2. Build `Fs = VolumeManager<BoardSdCard, NoClock>`. Copy the small `NoClock` from `launcher/src/games.rs` (or move it into `board`, which is preferred, so both crates share it).
3. `G::init(&mut ctx)`, then `gfx.mark_all_dirty()`.
4. Each frame: `buttons.update()` → exit-combo check → `game.update` → `game.draw(&mut gfx)` → `gfx.present(&mut screen)` → sleep until `frame_start + 1/FPS` (`esp_hal::time::Instant`). If the frame ran over budget, it doesn't sleep. `dt` is the measured time.
5. Exit combo: Start+Select held for ~1 s → `system::exit_to_launcher`.

### Framebuffer + dirty tiles (`gfx.rs`)
- `static FB: ConstStaticCell<[u16; 240*320]>`: 150 KiB, zero-initialised, so it goes in `.bss`.
- 16×16 tiles → a 15×20 grid. It keeps a `touched` bitset (300 bits) and a `sent: [u32; 300]` per-tile checksum.
- Every draw call clips, writes pixels and marks the tiles it covers as touched. `fill_solid` writes whole rows at a time.
- `present()`: for each touched tile it computes a cheap checksum (FNV or adler-style) and compares it with `sent`. That filters out "clear and redraw the same thing" frames. Runs of changed tiles in the same tile row are merged into one rectangle and sent with one `screen.fill_contiguous(rect, iter)`. That is one address window per run, so mipidsi streams it through its 512 B buffer. Then `touched` is cleared.
- Later optimisation, outside v1: raise the SPI clock for screen writes (the SD card limits the shared bus to 20 MHz) by switching frequency around SD access in `board`.

### Saves (`save.rs`)
- `SaveData { fs: &Fs, id }` with `load(&mut self, buf: &mut [u8]) -> Result<Option<usize>, SaveError>` (`None` = no save yet) and `save(&mut self, data: &[u8]) -> Result<(), SaveError>`.
- Path `GAMES/<ID>/SAVE.DAT`, opened with `Mode::ReadWriteCreateOrTruncate` for writes. Reuse the `read_full` pattern and the `with_dir` open sequence from `launcher/src/games.rs`.
- Max size is a const (for example 64 KiB). This is documented in `GAME_FORMAT.md`, which already says other files in the directory are the game's to use.

### Exit to launcher (`system.rs`)
- Read the partition table, find the `otadata` partition (same `find` helper as `launcher/src/flasher.rs:827`), erase all of it, then `esp_hal::system::software_reset()`. This is exactly what `scripts/flash.sh` does (`--erase-parts otadata`): with no valid otadata the bootloader falls back to `factory`. The launcher already rewrites otadata on every launch, so nothing breaks.

## Packaging (`scripts/package.sh <game-package>`)
This is bash, like `flash.sh`. A host Rust tool would fight the workspace's forced xtensa target and `build-std`.
1. `cargo metadata --no-deps --format-version 1 | jq` gets `version` and `[package.metadata.retro]`: `name` (required), `author`, `description`, `icon` (path to a PNG).
2. Check the ID: upper-case the package name, ≤8 chars, `[A-Z0-9_-]`. Check field lengths against `GAME_FORMAT.md` (name ≤24, version ≤16, author ≤24, description ≤128).
3. `cargo build --release -p <pkg>` → `espflash save-image --chip esp32s3 <elf> GAME.BIN` → check size ≤ `0x6E0000`.
4. `sha256sum` → write `GAME.TOM` (`format = 1`, …).
5. `ffmpeg … -pix_fmt rgb565be ICON.RAW` (the command from `GAME_FORMAT.md`), then check it is 8192 bytes. With no icon, write a solid-colour placeholder.
6. Output `dist/GAMES/<ID>/`, which is copied straight onto the SD card root. Add `dist/` to `.gitignore`.

Example game `Cargo.toml`:
```toml
[package.metadata.retro]
name = "Snake"
author = "…"
description = "Eat apples, don't eat yourself."
icon = "icon.png"
```

## Example game
`crates/games/demo`: a box moved with the D-pad, a counter saved with A, B to reload it, plus an FPS/frame readout. It serves as the template and as the end-to-end test. Add it to workspace `members`. `flash.sh` already sends any non-launcher ELF to `ota_0`.

## Files to change
- **New:** `crates/retro/**`, `crates/games/demo/**`, `scripts/package.sh`
- `Cargo.toml`: add members, plus `retro = { path = "crates/retro" }` in workspace deps
- `.cargo/config.toml`: add `-Tlinkall.x` to rustflags. `crates/launcher/build.rs`: drop that line
- `crates/board/src/lib.rs`: optionally take `NoClock` (moved from `launcher/src/games.rs`)
- `GAME_FORMAT.md`: replace "should use the `board` crate" with "use `retro`", and document `SAVE.DAT`, the exit combo and `scripts/package.sh`
- `.gitignore`: `dist/`

## Verification
1. `cargo build --release -p retro -p demo -p launcher` succeeds. `cargo clippy` is clean.
2. `cargo run --release -p demo` flashes to `ota_0` and boots straight in. Check that the box moves smoothly and the FPS readout shows the target with small redraws. Logs over the serial monitor should show how many tiles are sent per frame.
3. Hold Start+Select → the console resets into the launcher.
4. `scripts/package.sh demo` → copy `dist/GAMES/DEMO/` to the SD card → the launcher lists it with its icon, metadata and description, and launches it.
5. In the demo: save with A, exit to the launcher, relaunch, press B → the counter is restored. `SAVE.DAT` is on the card.
6. Re-flash the launcher with `cargo run -p launcher` and confirm it still boots (linker-script move).
