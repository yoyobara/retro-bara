//! Flashing a game straight to the console's `ota_0` slot over USB.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

use crate::package::run;

/// The console's partition table; the launcher lives in `factory`, games in `ota_0`.
const PARTITIONS: &str = include_str!("../../../partitions.csv");

/// The console's flash size (an ESP32-S3-N16R8 module). The partition table only uses the first
/// 8 MiB of it.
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
