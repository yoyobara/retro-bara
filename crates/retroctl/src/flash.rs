//! Flashing a game straight to the console's `ota_0` slot over USB.

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};

use crate::package::run;

/// The console's partition table; the launcher lives in `factory`, games in `ota_0`.
const PARTITIONS: &str = include_str!("../../../partitions.csv");

/// Flashes `elf` to `ota_0` and opens the serial monitor.
pub fn flash(elf: &Path, espflash_args: &[OsString]) -> Result<()> {
    let table =
        std::env::temp_dir().join(format!("retroctl-partitions-{}.csv", std::process::id()));
    std::fs::write(&table, PARTITIONS).with_context(|| format!("writing {}", table.display()))?;
    let result = run(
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
    );
    let _ = std::fs::remove_file(&table);
    result
}
