#!/usr/bin/env bash
# Builds a game and lays it out for the SD card, see GAME_FORMAT.md.
# Usage: scripts/package.sh <game-package>
# Output: dist/GAMES/<ID>/{GAME.BIN,GAME.TOM,ICON.RAW}, plus BANNER.RAW if there's a banner and ASSETS/ if there are assets,
# ready to copy to the card's root.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

pkg="${1:?usage: $0 <game-package>}"
partitions="$root/partitions.csv"
# The console's flash (an ESP32-S3-N16R8 module); espflash can't detect it without the chip.
flash_size=16mb
# GAME.BIN must fit in ota_0: its size column in the partition table.
max_bin=$(( $(awk -F, '$1 == "ota_0" { gsub(/ /, "", $5); print $5 }' "$partitions") ))

die() { echo "error: $*" >&2; exit 1; }

meta="$(cargo metadata --no-deps --format-version 1 |
    jq -e --arg pkg "$pkg" '.packages[] | select(.name == $pkg)')" ||
    die "no package named '$pkg' in the workspace"

field() { jq -r "$1 // empty" <<<"$meta"; }
version="$(field .version)"
name="$(field .metadata.retro.name)"
author="$(field .metadata.retro.author)"
description="$(field .metadata.retro.description)"
icon="$(field .metadata.retro.icon)"
banner="$(field .metadata.retro.banner)"
assets="$(field .metadata.retro.assets)"
manifest_dir="$(dirname "$(field .manifest_path)")"

id="${pkg^^}"
[[ "$id" =~ ^[A-Z0-9_-]{1,8}$ ]] || die "id '$id' must be 1-8 chars of A-Z, 0-9, _ or -"
[[ -n "$name" ]] || die "[package.metadata.retro] name is required"
check_len() { (( ${#2} <= $3 )) || die "$1 is longer than $3 characters"; }
check_len name "$name" 24
check_len version "$version" 16
check_len author "$author" 24
check_len description "$description" 128

out="$root/dist/GAMES/$id"
rm -rf "$out"
mkdir -p "$out"

cargo build --release -p "$pkg"
# Without the partition table and flash size, espflash checks the image against its default
# 4 MB layout and rejects games that fit in ota_0.
espflash save-image --chip esp32s3 --flash-size "$flash_size" \
    --partition-table "$partitions" --target-app-partition ota_0 \
    "$root/target/xtensa-esp32s3-none-elf/release/$pkg" "$out/GAME.BIN"
bin_len=$(stat -c %s "$out/GAME.BIN")
(( bin_len <= max_bin )) || die "GAME.BIN is $bin_len bytes, over the $max_bin-byte ota_0 partition"

# Basic TOML strings: escape backslashes and quotes.
toml_str() { local s="${1//\\/\\\\}"; printf '"%s"' "${s//\"/\\\"}"; }
{
    echo "format = 1"
    echo "name = $(toml_str "$name")"
    echo "version = $(toml_str "$version")"
    [[ -n "$author" ]] && echo "author = $(toml_str "$author")"
    [[ -n "$description" ]] && echo "description = $(toml_str "$description")"
    echo "sha256 = \"$(sha256sum "$out/GAME.BIN" | cut -d' ' -f1)\""
} >"$out/GAME.TOM"
(( $(stat -c %s "$out/GAME.TOM") <= 1024 )) || die "GAME.TOM is over 1 KiB"

if [[ -n "$icon" ]]; then
    ffmpeg -loglevel error -y -i "$manifest_dir/$icon" -vf scale=64:64:flags=neighbor \
        -f rawvideo -pix_fmt rgb565be "$out/ICON.RAW"
else
    echo "warning: no icon set, writing a placeholder" >&2
    head -c 8192 /dev/zero >"$out/ICON.RAW"
fi
(( $(stat -c %s "$out/ICON.RAW") == 8192 )) || die "ICON.RAW is not 8192 bytes"

if [[ -n "$banner" ]]; then
    ffmpeg -loglevel error -y -i "$manifest_dir/$banner" -vf scale=160:120:flags=neighbor \
        -f rawvideo -pix_fmt rgb565be "$out/BANNER.RAW"
    (( $(stat -c %s "$out/BANNER.RAW") == 38400 )) || die "BANNER.RAW is not 38400 bytes"
fi

# ASSETS/: the assets directory with names upper-cased, minus hidden files.
[[ -z "$assets" && -d "$manifest_dir/assets" ]] && assets=assets
if [[ -n "$assets" ]]; then
    src="$manifest_dir/$assets"
    [[ -d "$src" ]] || die "assets directory $src doesn't exist"
    mkdir -p "$out/ASSETS"
    while IFS= read -r -d '' rel; do
        upper="${rel^^}"
        IFS=/ read -ra parts <<<"$upper"
        for part in "${parts[@]}"; do
            [[ "$part" =~ ^[A-Z0-9_-]{1,8}(\.[A-Z0-9_-]{1,3})?$ ]] ||
                die "asset $rel: '$part' is not a FAT 8.3 name (A-Z, 0-9, _ and -)"
        done
        if [[ -d "$src/$rel" ]]; then
            mkdir -p "$out/ASSETS/$upper"
        else
            [[ -e "$out/ASSETS/$upper" ]] && die "two assets would both be ASSETS/$upper"
            cp "$src/$rel" "$out/ASSETS/$upper"
        fi
    done < <(cd "$src" && find -L . -mindepth 1 -name '.*' -prune -o -printf '%P\0')
fi

echo "Packaged $name $version -> ${out#"$root"/}"
