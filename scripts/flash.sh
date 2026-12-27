#!/usr/bin/env bash
# Cargo runner: flashes the launcher to `factory` and every other binary (games) to `ota_0`.
# When flashing the launcher, `otadata` is erased so the bootloader falls back to `factory`.
# When flashing a game, `otadata` is written so the bootloader starts `ota_0`.
# Usage (invoked by cargo): flash.sh <elf> [extra espflash args...]
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
elf="$1"
shift

extra=()
case "$(basename "$elf")" in
    launcher) partition=factory; extra+=(--erase-parts otadata) ;;
    *)        partition=ota_0 ;;
esac

echo "Flashing $(basename "$elf") to partition '$partition'"

if [[ $partition == ota_0 ]]; then
    # `write-bin` only takes the extra args that are about connecting to the board.
    write_args=(--chip esp32s3 --after no-reset)
    args=("$@")
    for ((i = 0; i < ${#args[@]}; i++)); do
        case "${args[i]}" in
            --confirm-port|--list-all-ports|--no-stub|--non-interactive|--wait) write_args+=("${args[i]}") ;;
            --port|-p|--baud|-B|--before|-b) write_args+=("${args[@]:i:2}"); i=$((i + 1)) ;;
            --port=*|-p*|--baud=*|-B*|--before=*|-b*) write_args+=("${args[i]}") ;;
        esac
    done
    offset="$(awk -F', *' '$1 == "otadata" { print $4 }' "$root/partitions.csv")"
    espflash write-bin "${write_args[@]}" "$offset" "$root/otadata.bin"
fi

exec espflash flash --monitor --chip esp32s3 \
    --partition-table "$root/partitions.csv" \
    --target-app-partition "$partition" \
    "${extra[@]}" \
    "$elf" "$@"
