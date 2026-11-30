//! `retroctl`: the project tool for retro games.

mod check;
mod format;
mod icon;
mod new;
mod package;
mod workspace;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Result, bail};
use clap::{Args, Parser, Subcommand};

use crate::workspace::Workspace;

#[derive(Parser)]
#[command(
    name = "retroctl",
    version,
    about = "Create, build, flash, package and deploy retro games"
)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Create a new game in crates/games/<PACKAGE> and add it to the workspace
    New {
        /// Package name; upper-cased, it is the game's id on the card (max 8 characters)
        package: String,
        /// Name shown in the launcher (default: from the package name)
        #[arg(long)]
        name: Option<String>,
        /// Author (default: `git config user.name`)
        #[arg(long)]
        author: Option<String>,
        #[arg(long)]
        description: Option<String>,
    },
    /// List the games in the workspace and their launcher metadata
    List,
    /// Build games
    Build {
        #[command(flatten)]
        games: GameArgs,
        /// Build the debug profile instead of release
        #[arg(long)]
        debug: bool,
    },
    /// Build a game, flash it to ota_0 over USB and open the serial monitor
    Run {
        /// Game to run (default: the one in the current directory, or the only one)
        game: Option<String>,
        /// Run the debug profile instead of release
        #[arg(long)]
        debug: bool,
        /// Extra arguments for espflash
        #[arg(last = true)]
        espflash_args: Vec<String>,
    },
    /// Build games into <OUT>/GAMES/<ID>/, ready to copy to the SD card
    Package {
        #[command(flatten)]
        games: GameArgs,
        /// Output directory (default: <workspace>/dist)
        #[arg(long, short)]
        out: Option<PathBuf>,
    },
    /// Package games and copy them onto a mounted SD card
    Deploy {
        /// Mount point of the SD card
        card: PathBuf,
        #[command(flatten)]
        games: GameArgs,
    },
    /// Check packaged games (a card, dist/ or one game directory) against the launcher's rules
    Check {
        /// Default: <workspace>/dist
        path: Option<PathBuf>,
    },
}

#[derive(Args)]
struct GameArgs {
    /// Games to use (default: the one in the current directory, or the only one)
    games: Vec<String>,
    /// Use every game in the workspace
    #[arg(long, conflicts_with = "games")]
    all: bool,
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
    let ws = Workspace::load(&cwd)?;

    match cli.command {
        Cmd::New {
            package,
            name,
            author,
            description,
        } => {
            let dir = new::create(
                &ws,
                new::NewGame {
                    package: package.clone(),
                    name,
                    author,
                    description,
                },
            )?;
            println!("Created {}", dir.display());
            println!("  retroctl run {package}       flash it over USB");
            println!("  retroctl package {package}   build it for the SD card");
        }
        Cmd::List => {
            if ws.games.is_empty() {
                println!("No games yet. Create one with `retroctl new <name>`.");
            }
            for game in &ws.games {
                let meta = game.meta();
                let id = game.id().unwrap_or_else(|_| "(bad id)".into());
                let dir = game.dir.strip_prefix(&ws.root).unwrap_or(&game.dir);
                println!(
                    "{id:<8}  {:<24}  {:<8}  {}",
                    meta.name,
                    meta.version,
                    dir.display()
                );
                for problem in meta.problems() {
                    println!("    error: {problem}");
                }
                if game.retro.icon.is_none() {
                    println!("    warning: no icon set, packaging uses a placeholder");
                } else if let Some(icon) = game.icon_path().filter(|p| !p.is_file()) {
                    println!("    error: icon {} doesn't exist", icon.display());
                }
            }
        }
        Cmd::Build { games, debug } => {
            let games = ws.select(&games.games, games.all, &cwd)?;
            package::build(&ws, &games, !debug)?;
        }
        Cmd::Run {
            game,
            debug,
            espflash_args,
        } => {
            let names: Vec<String> = game.into_iter().collect();
            let game = ws.select(&names, false, &cwd)?[0];
            let mut cmd = ws.cargo();
            cmd.args(["run", "-p", &game.package]);
            if !debug {
                cmd.arg("--release");
            }
            if !espflash_args.is_empty() {
                cmd.arg("--").args(espflash_args);
            }
            package::run(&mut cmd, "cargo run")?;
        }
        Cmd::Package { games, out } => {
            let games = ws.select(&games.games, games.all, &cwd)?;
            let out = out.unwrap_or_else(|| ws.root.join("dist"));
            package::build(&ws, &games, true)?;
            for game in games {
                let dir = package::package(&ws, game, &out)?;
                println!("Packaged {} -> {}", game.package, dir.display());
            }
            println!(
                "Copy {} to the root of the SD card.",
                out.join(format::GAMES_DIR).display()
            );
        }
        Cmd::Deploy { card, games } => {
            if !card.is_dir() {
                bail!(
                    "{} is not a directory; is the card mounted?",
                    card.display()
                );
            }
            let games = ws.select(&games.games, games.all, &cwd)?;
            let out = ws.root.join("dist");
            package::build(&ws, &games, true)?;
            for game in games {
                let packaged = package::package(&ws, game, &out)?;
                let dest = package::deploy(&packaged, &card)?;
                println!("Deployed {} -> {}", game.package, dest.display());
            }
            if check::check_path(&card)? > 0 {
                return Ok(ExitCode::FAILURE);
            }
            println!("Done. Unmount the card before removing it.");
        }
        Cmd::Check { path } => {
            let path = path.unwrap_or_else(|| ws.root.join("dist"));
            if check::check_path(&path)? > 0 {
                return Ok(ExitCode::FAILURE);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
