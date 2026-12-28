//! `retroctl`: the project tool for retro games.

mod check;
mod flash;
mod font;
mod format;
mod game;
mod icon;
mod new;
mod package;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};

use crate::game::Game;

/// Create, build, flash, package and deploy a retro game.
///
/// Except for `new`, `flash` and `check <PATH>`, commands work on the game in the
/// current directory.
#[derive(Parser)]
#[command(name = "retroctl", version)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Create a new game project
    New {
        /// Package name; upper-cased, it is the game's id on the card (max 8 characters)
        package: String,
        /// Directory to create (default: ./<PACKAGE>)
        #[arg(long)]
        path: Option<PathBuf>,
        /// Name shown in the launcher (default: from the package name)
        #[arg(long)]
        name: Option<String>,
        /// Author (default: `git config user.name`)
        #[arg(long)]
        author: Option<String>,
        #[arg(long)]
        description: Option<String>,
        /// Git repository to get the `retro` crate from
        #[arg(long, default_value = new::RETRO_GIT)]
        retro_git: String,
        /// Use a local checkout of the `retro` crate instead of git
        #[arg(long, conflicts_with = "retro_git")]
        retro_path: Option<PathBuf>,
    },
    /// Build the game
    Build {
        /// Build the debug profile instead of release
        #[arg(long)]
        debug: bool,
    },
    /// Build the game, flash it to the console over USB and open the serial monitor
    Run {
        /// Run the debug profile instead of release
        #[arg(long)]
        debug: bool,
        /// Extra arguments for espflash
        #[arg(last = true)]
        espflash_args: Vec<OsString>,
    },
    /// Flash a built game to the console over USB (used as the cargo runner)
    Flash {
        /// The game's ELF file
        elf: PathBuf,
        /// Extra arguments for espflash
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        espflash_args: Vec<OsString>,
    },
    /// Build the game into <OUT>/GAMES/<ID>/, ready to copy to the SD card
    Package {
        /// Output directory (default: ./dist in the game)
        #[arg(long, short)]
        out: Option<PathBuf>,
    },
    /// Package the game and copy it onto a mounted SD card
    Deploy {
        /// Mount point of the SD card
        card: PathBuf,
    },
    /// Check packaged games (a card, dist/ or one game directory) against the launcher's rules
    Check {
        /// Default: the game's dist/
        path: Option<PathBuf>,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    let cwd = std::env::current_dir()?;
    let game = || Game::load(&cwd);

    match cli.command {
        Cmd::New {
            package,
            path,
            name,
            author,
            description,
            retro_git,
            retro_path,
        } => {
            let dir = path.unwrap_or_else(|| cwd.join(&package));
            new::create(new::NewGame {
                package,
                dir: dir.clone(),
                name,
                author,
                description,
                retro: match retro_path {
                    Some(path) => new::RetroSource::Path(path),
                    None => new::RetroSource::Git(retro_git),
                },
            })?;
            println!("Created {}", dir.display());
            println!("  cd {}", dir.display());
            println!("  retroctl run        flash it over USB");
            println!("  retroctl package    build it for the SD card");
        }
        Cmd::Build { debug } => package::build(&game()?, !debug)?,
        Cmd::Run {
            debug,
            espflash_args,
        } => {
            let game = game()?;
            package::build(&game, !debug)?;
            flash::flash(&game.elf(!debug), &espflash_args)?;
        }
        Cmd::Flash { elf, espflash_args } => flash::flash(&elf, &espflash_args)?,
        Cmd::Package { out } => {
            let game = game()?;
            let out = out.unwrap_or_else(|| game.dist_dir());
            package::build(&game, true)?;
            let dir = package::package(&game, &out)?;
            println!("Packaged {} -> {}", game.package, dir.display());
            println!(
                "Copy {} to the root of the SD card.",
                out.join(format::GAMES_DIR).display()
            );
        }
        Cmd::Deploy { card } => {
            if !card.is_dir() {
                bail!(
                    "{} is not a directory; is the card mounted?",
                    card.display()
                );
            }
            let game = game()?;
            package::build(&game, true)?;
            let packaged = package::package(&game, &game.dist_dir())?;
            let dest = package::deploy(&packaged, &card)?;
            println!("Deployed {} -> {}", game.package, dest.display());
            if check::check_path(&dest)? > 0 {
                return Ok(ExitCode::FAILURE);
            }
            println!("Done. Unmount the card before removing it.");
        }
        Cmd::Check { path } => {
            let path = match path {
                Some(path) => path,
                None => game()
                    .context("pass the path of a card or a packaged game")?
                    .dist_dir(),
            };
            if check::check_path(&path)? > 0 {
                return Ok(ExitCode::FAILURE);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
