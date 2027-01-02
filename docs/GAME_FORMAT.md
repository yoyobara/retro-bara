# SD Card Game Format

This document describes how games must be laid out on the SD card so the launcher
can list them, show them in the menu, and flash them into the `ota_0` partition.

> You rarely need to build these files by hand. `retroctl package` produces them from a
> game crate, `retroctl deploy <card>` copies them to a mounted card, and `retroctl check`
> validates a card against the rules below. See [`crates/retroctl`](../crates/retroctl/README.md).

## Card layout

The card must be formatted as **FAT16 or FAT32** (MBR partition table, first partition).
Every game lives in its own directory under `GAMES/` in the card's root:

```
/
└── GAMES/
    ├── SNAKE/
    │   ├── GAME.TOM
    │   ├── GAME.BIN
    │   ├── ICON.RAW
    │   ├── BANNER.RAW
    │   ├── ASSETS/
    │   │   ├── TILES.RAW
    │   │   └── LEVELS/
    │   │       └── LEVEL1.BIN
    │   └── SAVE/
    │       └── BEST.DAT
    └── TETRIS/
        ├── GAME.TOM
        ├── GAME.BIN
        └── ICON.RAW
```

### Naming rules

The launcher uses `embedded-sdmmc`, which only understands **8.3 short file names**:

- Directory names: 1–8 characters, `A–Z`, `0–9`, `_` or `-`, no extension.
- Write all names in **upper case**. Long or lower-case names get a mangled short
  alias (e.g. `SUPERM~1`) that the launcher won't recognise reliably.
- The directory name is the game's **id**. It must be unique on the card and must
  not change between versions of the same game.
- Hidden entries and entries that aren't directories are ignored inside `GAMES/`.
- The menu lists games sorted by `name` (byte order, so upper case sorts before lower case),
  not by id.

A game directory holds the files below. A directory missing a required one is skipped
(and logged) by the launcher.

| File         | Required | Contents                                              |
| ------------ | -------- | ----------------------------------------------------- |
| `GAME.TOM`   | yes      | Metadata, a TOML file                                 |
| `GAME.BIN`   | yes      | ESP32-S3 application image                            |
| `ICON.RAW`   | yes      | 64×64 icon, raw RGB565 big-endian pixels              |
| `BANNER.RAW` | no       | 160×120 cover picture, in the same format as the icon |

Any other files in the directory are ignored by the launcher, and `retroctl deploy` leaves
them alone, except for [`ASSETS/`](#assets--read-only-game-files) which it replaces. Two
directories in it belong to the game itself, and the launcher ignores them too.

## `ASSETS/` — read-only game files

Optional. Files the game reads with `ctx.assets()`, so they don't have to be compiled in
with `include_bytes!`: levels, tile sheets, pictures, music. It may have subdirectories.

- Every file and directory name in it is an upper-case **8.3 name**, like the game's id:
  1–8 characters of `A–Z`, `0–9`, `_` or `-`, optionally followed by `.` and 1–3 more.
- `retroctl package` copies it from the game crate's `assets/` directory (or the one set by
  `assets` in the metadata, see [Packaging](#packaging)), upper-casing names and leaving out
  hidden files. `retroctl deploy` replaces `ASSETS/` on the card with it, so files deleted
  from the crate are deleted from the card too.
- The format of each file is up to the game. A picture to draw with `Gfx` is fastest as raw
  RGB565 big-endian pixels, like `ICON.RAW`.

## `SAVE/` — save data

Created by the game, with `ctx.saves()`, the first time it saves something. It holds flat
files named like assets (no subdirectories), in a format of the game's choosing. Nothing
else writes to it: `retroctl` never touches it, so saves survive new versions of the game.
Deleting it resets the game's saves.

Because the game's directory is its id, a game finds these two directories under
`GAMES/<its package name, upper-cased>/`. A game copied to a directory with another name
doesn't see them.

## `GAME.TOM` — metadata

A small UTF-8 [TOML](https://toml.io) file with the keys below at the top level:

```toml
format = 1
name = "Snake"
version = "1.2.0"
author = "Yotam Barak"
description = "Eat apples, don't eat yourself."
sha256 = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
```

Rules:

- Any valid TOML is accepted: comments, basic or literal strings, escapes, etc.
- Values must have the types in the table below (e.g. `format = "1"` is rejected).
- Unknown keys and tables are ignored, so future fields can be added without breaking
  older launchers.
- The whole file must be at most **1 KiB**.

| Key           | Type    | Required | Description                                                     |
| ------------- | ------- | -------- | --------------------------------------------------------------- |
| `format`      | integer | yes      | Version of this spec. Currently `1`. Other values are rejected. |
| `name`        | string  | yes      | Display name in the menu. Max 24 characters, printable ASCII.   |
| `version`     | string  | yes      | Free-form version string, e.g. `1.2.0`. Max 16 characters.      |
| `sha256`      | string  | yes      | Lower-case hex SHA-256 of `GAME.BIN` (64 characters).           |
| `author`      | string  | no       | Max 24 characters. Shown in the menu and on the detail screen.  |
| `description` | string  | no       | Max 128 characters. Shown on the game's detail screen.          |

`version`, `author` and `description` may hold any Unicode, and their limits count characters,
not bytes. The launcher's fonts only have ASCII, though, so stick to it for text that should
display properly.

The `sha256` is used to:

1. Verify `GAME.BIN` was read from the card correctly before and after flashing.
2. Skip re-flashing when `ota_0` already holds the exact same image.

Generate it with:

```sh
sha256sum GAME.BIN | cut -d' ' -f1
```

## `GAME.BIN` — the binary

A standard **ESP-IDF application image** (the format with the `0xE9` magic byte),
not a raw ELF and not a merged image containing a bootloader or partition table.

Requirements:

- Built for `esp32s3` (target `xtensa-esp32s3-none-elf`).
- Must include an app descriptor, otherwise the second-stage bootloader refuses to boot
  it. `retro_game!` adds it; a game that doesn't use `retro` needs `esp_app_desc!()` from
  `esp-bootloader-esp-idf`.
- Size must not exceed the `ota_0` partition: **0xEE0000 bytes (15 232 KiB)**.
  See `partitions.csv`.
- Should be built with the `retro` crate, which keeps pin assignments in sync with the
  launcher and adds the [exit combo](#returning-to-the-launcher).

Producing it from an ELF with `espflash`:

```sh
cargo build --release -p <your-game>
espflash save-image --chip esp32s3 --flash-size 16mb \
    --partition-table partitions.csv --target-app-partition ota_0 \
    target/xtensa-esp32s3-none-elf/release/<your-game> GAME.BIN
```

Without the flash size and partition table, `espflash` checks the image against its default
4 MB layout and rejects games that would fit in `ota_0`.

The launcher writes `GAME.BIN` byte-for-byte to the start of `ota_0`, marks
`ota_0` as the boot partition in `otadata`, and resets.

The size limit is checked twice: when the card is scanned, against the 0xEE0000 bytes above,
and when the game is launched, against `ota_0` in the partition table actually on the
console's flash. A console flashed with an older, smaller table shows "Game too big for
ota_0" until the launcher is reflashed.

## `ICON.RAW` — the icon

Headerless pixel data in the screen's native format, so the launcher can stream it
straight to the display without decoding:

- Size: **64 × 64** pixels.
- Pixel format: **RGB565, big-endian** (high byte first), 2 bytes per pixel.
- Order: row-major, top-left pixel first, no padding between rows.
- File size: exactly **8 192 bytes** (64 × 64 × 2). Any other size is rejected
  and a placeholder icon is shown instead.
- No transparency: draw the background colour you want into the icon itself. The menu
  shows the icon on the label of a cartridge, inside a coloured border. `retroctl` draws
  transparent pixels of a PNG over black.

Converting a PNG with `ffmpeg`:

```sh
ffmpeg -i icon.png -vf scale=64:64:flags=neighbor \
    -f rawvideo -pix_fmt rgb565be ICON.RAW
```

Or with Python + Pillow:

```python
from PIL import Image

img = Image.open("icon.png").convert("RGB").resize((64, 64), Image.NEAREST)
with open("ICON.RAW", "wb") as f:
    for r, g, b in img.getdata():
        px = ((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3)
        f.write(px.to_bytes(2, "big"))
```

## `BANNER.RAW` — the cover (optional)

A picture that fills the game's whole cover in the menu. Without one, the launcher draws a
cartridge with the icon on its label. `ICON.RAW` is required either way.

- Size: **160 × 120** pixels.
- Pixel format and order: the same as `ICON.RAW`.
- File size: exactly **38 400 bytes** (160 × 120 × 2). Any other size is ignored and the
  cartridge is shown instead.

The conversions above work for it too, with `160:120` or `(160, 120)` as the size.

## Packaging

`retroctl package`, run in a game's directory, does all of the above. It builds the game,
writes the files to `dist/GAMES/<ID>/` in that directory, where `<ID>` is the package name in
upper case, and stops if a limit in this document is broken. Copy `dist/GAMES/` to the card's
root, or let `retroctl deploy <card>` do it.

The metadata comes from the game's `Cargo.toml`. The version is the package version:

```toml
[package.metadata.retro]
name = "Snake"                # default: the package name
author = "Yotam Barak"        # default: the first of the package's authors
description = "Eat apples..." # default: the package description
icon = "icon.png"             # default: a generated placeholder with the name's first letter
banner = "banner.png"         # default: no banner
assets = "assets"             # default: `assets/` if the crate has one, otherwise none
```

The image and assets paths are relative to the crate. `retroctl` reads PNGs and scales them (nearest
neighbour) if they aren't the right size. `retroctl new` generates an `icon.png` with the first
letter of the game's name and a `banner.png` with all of it, both in a colour picked from its
id, for you to replace. A game with no `icon` gets the same generated icon when packaged.

For games in this workspace there is also `scripts/package.sh <package>`, which needs `jq` and
`ffmpeg` instead of `retroctl`. It reads the same metadata but has no defaults: `name` is
required, and a missing icon becomes a black square. Its output goes in `dist/` in the
repo's root.

## Returning to the launcher

Games built with `retro` return to the launcher when **Start + Select** are held for
one second. The console erases the `otadata` partition and resets, and with no valid
`otadata` the bootloader starts the launcher in `factory`. The game is still in `ota_0`,
so launching it again from the menu skips the flash when `GAME.BIN` hasn't changed.

## Checklist

Before copying a game to the card, check that:

- [ ] Directory is `GAMES/<ID>/` with an upper-case id of at most 8 characters.
- [ ] `GAME.TOM` has `format = 1`, `name`, `version` and `sha256`.
- [ ] `GAME.BIN` is an ESP32-S3 app image no larger than 15 232 KiB.
- [ ] `sha256` in `GAME.TOM` matches `sha256sum GAME.BIN`.
- [ ] `ICON.RAW` is exactly 8 192 bytes.
- [ ] `BANNER.RAW`, if there is one, is exactly 38 400 bytes.
- [ ] Every name in `ASSETS/`, if there is one, is an upper-case 8.3 name.
