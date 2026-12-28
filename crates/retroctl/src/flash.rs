//! Flashing a game straight to the console's `ota_0` slot over USB.

use std::ffi::OsString;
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

/// Flashes `elf` to `ota_0` and opens the serial monitor.
pub fn flash(elf: &Path, espflash_args: &[OsString]) -> Result<()> {
    let table = partition_table(elf)?;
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
        "espflash flash (install it with `cargo install espflash`)",
    )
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
}
