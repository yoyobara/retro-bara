//! Flashing a game straight to the console's `ota_0` slot over USB.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

use crate::package::run;

/// The console's partition table; the launcher lives in `factory`, games in `ota_0`.
const PARTITIONS: &str = include_str!("../../../partitions.csv");

/// The console's flash size (an ESP32-S3-N16R8 module), which the partition table fills.
pub const FLASH_SIZE: &str = "16mb";

/// Writes the partition table next to `elf`, in the game's own `target/` directory, for
/// espflash, which only takes it as a file. Returns its path.
pub fn partition_table(elf: &Path) -> Result<PathBuf> {
    let dir = elf
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let path = dir.join("retroctl-partitions.csv");
    fs::write(&path, PARTITIONS).with_context(|| format!("writing {}", path.display()))?;
    Ok(path)
}

/// Contents for the `otadata` partition that make the bootloader start `ota_0`. While
/// `otadata` is blank, as it is after exiting a game, the bootloader starts the launcher.
const OTADATA: &[u8] = include_bytes!("../../../otadata.bin");

/// Flashes `elf` to `ota_0`, selects it for booting and opens the serial monitor.
pub fn flash(elf: &Path, espflash_args: &[OsString]) -> Result<()> {
    let table = partition_table(elf)?;
    let otadata = TempFile::new("otadata.bin", OTADATA)?;

    // Before the game, so that the reset after flashing already starts it. The board stays in
    // its serial bootloader in between, instead of booting whatever is in `ota_0` now.
    run(
        Command::new("espflash")
            .args(["write-bin", "--chip", "esp32s3", "--after", "no-reset"])
            .args(connection_args(espflash_args))
            .arg(partition_offset("otadata")?)
            .arg(&otadata.0),
        "espflash write-bin (install it with `cargo install espflash`)",
    )?;
    run(
        Command::new("espflash")
            .args([
                "flash",
                "--monitor",
                "--chip",
                "esp32s3",
                "--partition-table",
            ])
            .arg(&table)
            .args(["--target-app-partition", "ota_0"])
            .arg(elf)
            .args(espflash_args),
        "espflash flash",
    )
}

/// The offset column of partition `name`.
fn partition_offset(name: &str) -> Result<&'static str> {
    PARTITIONS
        .lines()
        .map(|line| line.split(',').map(str::trim).collect::<Vec<_>>())
        .find(|columns| columns[0] == name)
        .and_then(|columns| columns.get(3).copied())
        .with_context(|| format!("no {name} in the partition table"))
}

/// The options in `args` about connecting to the board. `args` are for `espflash flash`; its
/// other options don't exist in `espflash write-bin`.
fn connection_args(args: &[OsString]) -> Vec<&OsStr> {
    const FLAGS: [&str; 5] = [
        "--confirm-port",
        "--list-all-ports",
        "--no-stub",
        "--non-interactive",
        "--wait",
    ];
    const WITH_VALUE: [(&str, &str); 3] = [("--port", "-p"), ("--baud", "-B"), ("--before", "-b")];

    let mut out = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy();
        if FLAGS.contains(&&*text) {
            out.push(arg.as_os_str());
        } else if WITH_VALUE.iter().any(|(l, s)| text == *l || text == *s) {
            out.push(arg.as_os_str());
            out.extend(args.next().map(OsString::as_os_str));
        } else if WITH_VALUE.iter().any(|(l, s)| {
            // `--port=X` or `-pX`
            text.strip_prefix(l).is_some_and(|v| v.starts_with('='))
                || (text.starts_with(s) && !text.starts_with("--"))
        }) {
            out.push(arg.as_os_str());
        }
    }
    out
}

/// A file in the temp directory, removed when dropped.
struct TempFile(PathBuf);

impl TempFile {
    fn new(name: &str, contents: &[u8]) -> Result<Self> {
        let path = std::env::temp_dir().join(format!("retroctl-{}-{name}", std::process::id()));
        fs::write(&path, contents).with_context(|| format!("writing {}", path.display()))?;
        Ok(Self(path))
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::MAX_BIN_LEN;

    fn parse(n: &str) -> u64 {
        u64::from_str_radix(n.trim().trim_start_matches("0x"), 16).unwrap()
    }

    /// `ota_0` must be as big as the packaging limit and end exactly at the end of flash.
    #[test]
    fn ota_0_matches_limits() {
        let ota_0: Vec<&str> = PARTITIONS
            .lines()
            .find(|l| l.starts_with("ota_0"))
            .unwrap()
            .split(',')
            .map(str::trim)
            .collect();
        let (offset, size) = (parse(ota_0[3]), parse(ota_0[4]));
        assert_eq!(size, MAX_BIN_LEN);
        assert_eq!(offset + size, 16 << 20);
        assert_eq!(FLASH_SIZE, "16mb");
    }

    #[test]
    fn otadata_selects_ota_0() {
        // Two sectors, each starting with an `esp_ota_select_entry_t`: sequence number, label,
        // state, CRC32 of the sequence number. Number 1 is the first OTA slot.
        assert_eq!(OTADATA.len(), 0x2000);
        assert_eq!(OTADATA[..4], 1u32.to_le_bytes());
        assert_eq!(OTADATA[28..32], 0x4743_989a_u32.to_le_bytes());
        assert!(OTADATA[4..28].iter().all(|&b| b == 0xff));
        assert!(OTADATA[32..].iter().all(|&b| b == 0xff));
    }

    #[test]
    fn partition_offsets() {
        assert_eq!(partition_offset("otadata").unwrap(), "0xf000");
        assert_eq!(partition_offset("ota_0").unwrap(), "0x120000");
        assert!(partition_offset("nope").is_err());
    }

    #[test]
    fn only_connection_args_are_shared() {
        let args = [
            "--no-skip",
            "--port",
            "/dev/ttyACM0",
            "--monitor-baud",
            "115200",
            "-B921600",
            "--before=usb-reset",
            "--non-interactive",
            "-s",
            "16mb",
        ]
        .map(OsString::from);
        assert_eq!(
            connection_args(&args),
            [
                "--port",
                "/dev/ttyACM0",
                "-B921600",
                "--before=usb-reset",
                "--non-interactive"
            ]
        );
    }
}
