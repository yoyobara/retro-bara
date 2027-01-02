# The `retro` API

Everything a game needs is in `retro::prelude`:

```rust
#![no_std]
#![no_main]

use retro::prelude::*;
```

The prelude has `Game`, `Context`, `Gfx`, `Button`, `StrBuf`, `Rgb565`, everything in
`embedded_graphics::prelude` (`Point`, `Size`, `Drawable`, `Primitive`, `DrawTarget`, ...),
`core::fmt::Write` for `write!`, and the `log` macros `trace!`, `debug!`, `info!`, `warn!`
and `error!`.

`retro` re-exports `embedded_graphics` (version 0.8). Import fonts, primitives and text
from `retro::embedded_graphics`, and don't add `embedded-graphics` to `Cargo.toml`: a
second copy of a different version doesn't work with `Gfx`.

## The game

```rust
struct MyGame { /* all state */ }

impl Game for MyGame {
    const FPS: u32 = 30;               // optional, 30 by default
    const HEAP_SIZE: usize = 72 * 1024; // optional, see "Memory"

    fn init(ctx: &mut Context) -> Self { /* ... */ }
    fn update(&mut self, ctx: &mut Context) { /* input and game logic */ }
    fn draw(&mut self, gfx: &mut Gfx) { /* drawing only */ }
}

retro::retro_game!(MyGame);
```

`retro_game!` writes `main`: it sets up the board, calls `init` once, then
`update` and `draw` once per frame, `FPS` times a second. There is exactly one
`retro_game!` per game.

A frame that takes longer than `1 / FPS` doesn't get dropped; the game just runs slower.
So count time in frames, not milliseconds: "move every 6 frames", "flash for 15 frames".

## Input: `Context`

| Method                      | Returns                                         |
| --------------------------- | ----------------------------------------------- |
| `ctx.held(Button::A)`       | `true` while the button is down                 |
| `ctx.pressed(Button::A)`    | `true` only on the frame it went down           |
| `ctx.released(Button::A)`   | `true` only on the frame it went up             |
| `ctx.any_pressed()`         | `true` if any button went down this frame       |
| `ctx.current_frame()`       | Frames since the game started, a `u64`          |
| `ctx.rng()`                 | The hardware RNG (see Randomness below)         |
| `ctx.assets()`              | The game's read-only files (see SD card below)  |
| `ctx.saves()`               | The game's save files (see SD card below)       |

Buttons: `Button::Left`, `Up`, `Down`, `Right`, `A`, `B`, `Start`, `Select`.
`Button::ALL` lists them. Use `pressed` for menus and one-off actions, `held` for
movement. Start usually pauses; holding Start + Select exits the game, so never need both
at once for anything else.

`Context` is only passed to `init` and `update`, not `draw`: decide in `update`, draw the
result in `draw`.

## Randomness

`ctx.rng()` is the hardware RNG as a [`rand`](https://docs.rs/rand/0.10) `Rng`, and
`retro::prelude::*` brings in the `rand` traits, so the usual `rand` 0.10 API works on it:

```rust
let roll: u8 = ctx.rng().random_range(1..=6);
let dx = ctx.rng().random_range(-3..=3);
let coin = ctx.rng().random_bool(0.5);
let seed: u32 = ctx.rng().random();
bag.shuffle(ctx.rng());
let pick = COLORS.choose(ctx.rng()); // None if empty
```

`random_range` panics on an empty range such as `0..0`. `ctx.rng()` needs `&mut Context`,
so helpers that use it take `ctx: &mut Context`. `rand` is re-exported as `retro::rand`;
there is no need to add it to `Cargo.toml`.

## SD card: assets and saves

Each game has a directory on the SD card, `GAMES/<ID>/`, where `<ID>` is the package name
in upper case. Two directories in it are the game's:

- `ASSETS/`: read-only files, packaged from the crate's `assets/` directory. Use it for
  levels, tile sheets, pictures and other big data instead of `include_bytes!`, which makes
  `GAME.BIN` bigger and slower to flash.
- `SAVE/`: files the game writes, kept between boots and when the game is updated.

```rust
extern crate alloc;
use alloc::vec::Vec;

const BEST_FILE: &str = "BEST.DAT";

// In init: read what the game needs.
let level: Vec<u8> = ctx.assets().read("LEVELS/LEVEL1.BIN").unwrap_or_default();
let mut bytes = [0; 4];
let best = match ctx.saves().read_into(BEST_FILE, &mut bytes) {
    Ok(4) => u32::from_le_bytes(bytes),
    _ => 0, // no save yet, or no card
};

// In update, when something changed (game over, new best):
if let Err(e) = ctx.saves().write(BEST_FILE, &best.to_le_bytes()) {
    warn!("saving: {e}");
}
```

| `ctx.assets()` method            | Does                                                         |
| -------------------------------- | ------------------------------------------------------------ |
| `read(path)`                     | The whole file as a `Vec<u8>`                                |
| `read_into(path, &mut buf)`      | The whole file into `buf`, returns its length; `TooLarge` if it doesn't fit |
| `read_at(path, offset, &mut buf)`| Part of the file from `offset`, returns bytes read (`0` past the end) |
| `len(path)`                      | The file's length, a `u32`                                   |

`ctx.saves()` has `read`, `read_into` and `len` too, plus `write(name, &data)`, which
replaces the file (creating it and `SAVE/` if needed), and `remove(name)`.

- Every name is a FAT 8.3 name: 1-8 characters of `A-Z`, `0-9`, `_` or `-`, optionally a
  `.` and 1-3 more. Case doesn't matter. Asset paths may have directories (`LEVELS/A.BIN`);
  save names can't.
- Errors are `StorageError` (in the prelude): `NoCard`, `NotFound`, `InvalidName`,
  `TooLarge`, `Full` and `Io`. It implements `Display`. A game should still run without a
  card or a save file, with defaults.
- Every call goes to the card and blocks for milliseconds, longer for big files. Load assets
  in `init` or between levels and save on events, never every frame.
- A save is written in place, so a power cut in the middle of writing it can corrupt it.
  Check what comes back (its length, a version byte) before trusting it.
- The format of each file is the game's choice. Pictures are quickest to draw as raw RGB565
  big-endian pixels, the format `ICON.RAW` uses (`ffmpeg -i in.png -f rawvideo -pix_fmt
  rgb565be OUT.RAW`), drawn with `gfx.fill_contiguous` and `Rgb565::from(RawU16::new(..))` (`RawU16` is in
  `retro::embedded_graphics::pixelcolor::raw`).

## Drawing: `Gfx`

`Gfx` is an `embedded_graphics` `DrawTarget<Color = Rgb565>` for the whole screen,
320x240, origin at the top left. Anything from `embedded_graphics` draws on it, and the
useful direct methods are:

```rust
gfx.clear(Rgb565::BLACK).ok();
gfx.fill_solid(&Rectangle::new(Point::new(10, 10), Size::new(20, 20)), Rgb565::RED).ok();
let center = gfx.bounding_box().center();
```

Drawing returns a `Result`; the built-in games ignore it with `.ok()`.

**There is no frame buffer.** Every draw call goes straight to the screen over SPI, and
the screen keeps what was drawn until something draws over it. That decides how a game
draws:

- Don't clear and redraw the whole screen every frame. It's slow, and it flickers.
- Draw everything once (on start, or after a state change), then each frame redraw only
  what changed: erase an object at its old position with the background colour, draw it
  at the new one, redraw the score only when it changes.
- `fill_solid` on a rectangle is the fastest thing to draw. Prefer it to many small
  pixels or outlined shapes for things that move.

The usual way to do this is to keep "dirty" flags in the game state, set them in `update`
and clear them in `draw`:

```rust
struct MyGame {
    player: Point,
    old_player: Option<Point>, // where to erase
    score: u32,
    full_redraw: bool,
    score_dirty: bool,
}

const PLAYER: Size = Size::new(8, 8);

impl Game for MyGame {
    fn init(_ctx: &mut Context) -> Self {
        Self {
            player: Point::new(156, 116),
            old_player: None,
            score: 0,
            full_redraw: true,
            score_dirty: true,
        }
    }

    fn update(&mut self, ctx: &mut Context) {
        let mut next = self.player;
        if ctx.held(Button::Left) { next.x -= 2; }
        if ctx.held(Button::Right) { next.x += 2; }
        if next != self.player {
            self.old_player.get_or_insert(self.player);
            self.player = next;
        }
    }

    fn draw(&mut self, gfx: &mut Gfx) {
        if self.full_redraw {
            self.full_redraw = false;
            self.old_player = None;
            gfx.clear(Rgb565::BLACK).ok();
        }
        if let Some(old) = self.old_player.take() {
            gfx.fill_solid(&Rectangle::new(old, PLAYER), Rgb565::BLACK).ok();
        }
        gfx.fill_solid(&Rectangle::new(self.player, PLAYER), Rgb565::GREEN).ok();
        if self.score_dirty {
            self.score_dirty = false;
            // draw the score, see "Text"
        }
    }
}
```

(`Rectangle` comes from `retro::embedded_graphics::primitives`.)

### Colours

`Rgb565::new(r, g, b)` takes red 0–31, green 0–63, blue 0–31. Named colours such as
`Rgb565::BLACK`, `WHITE`, `RED`, `GREEN`, `BLUE`, `YELLOW`, `CYAN` and `MAGENTA` come
from `RgbColor`, which is in the prelude. Define the game's palette as `const`s.

## Text

Fonts come from `embedded_graphics::mono_font`. `FONT_6X10` and `FONT_10X20` are the ones
the built-in games use:

```rust
use retro::embedded_graphics::{
    mono_font::{MonoTextStyle, ascii::FONT_10X20},
    text::{Alignment, Baseline, Text, TextStyleBuilder},
};

fn centered(gfx: &mut Gfx, text: &str, y: i32, style: MonoTextStyle<'_, Rgb565>) {
    let align = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Middle)
        .build();
    Text::with_text_style(text, Point::new(160, y), style, align)
        .draw(gfx)
        .ok();
}
```

Text only draws its glyphs' pixels, not a background, so redrawing changed text over old
text leaves both. Use `MonoTextStyleBuilder::new().font(..).text_color(..).background_color(..)`,
or `fill_solid` the text's area first.

To format numbers without a heap, write into a `StrBuf<N>`, a string of at most `N` bytes:

```rust
let mut s = StrBuf::<16>::new();
write!(s, "SCORE {}", self.score).ok();
centered(gfx, s.as_str(), 10, style);
```

Text past `N` bytes is dropped and `write!` returns `Err`. `s.clear()` empties it.

## Memory

The heap starts with `HEAP_SIZE` bytes of internal RAM (72 KiB by default) and then uses
the console's 8 MB of PSRAM, which is slower. The built-in games use no heap at all:
fixed-size arrays and `const` sizes in the game struct. Do the same where you can. If the
game needs `Vec` or `Box`, add `extern crate alloc;` and use `alloc::vec::Vec`. Raise
`HEAP_SIZE` only if the game allocates a lot of small data it uses every frame.

Large arrays belong in the game struct, which `retro_game!` keeps for the whole run, not
in locals of `update` or `draw`, where they'd go on the stack.

## Logging and panics

`info!("score {}", self.score)` and the other `log` macros print to the serial monitor
that `retroctl run` opens. `ESP_LOG` in `.cargo/config.toml` sets which levels are built
in. A panic prints a backtrace to the same monitor and stops the game loop, so the
Start + Select combo stops working too: the user has to reset the console.

## What's not there

`retro` has no sound. Don't use `esp_hal` or the board's hardware directly: `retro` owns
it, the SD card included, so go through `ctx.assets()` and `ctx.saves()`.
