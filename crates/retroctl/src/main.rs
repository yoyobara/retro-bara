//! `retroctl`: the project tool for retro games.

mod check;
mod flash;
mod format;
mod icon;
mod new;
mod package;
mod workspace;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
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
    /// List the games in this project and their launcher metadata
    List,
    /// Build games
    Build {
        #[command(flatten)]
        games: GameArgs,
        /// Build the debug profile instead of release
        #[arg(long)]
        debug: bool,
    },
    /// Build a game, flash it to the console over USB and open the serial monitor
    Run {
        /// Game to run (default: the one in the current directory, or the only one)
        game: Option<String>,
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
    /// Build games into <OUT>/GAMES/<ID>/, ready to copy to the SD card
    Package {
        #[command(flatten)]
        games: GameArgs,
        /// Output directory (default: <project>/dist)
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
        /// Default: <project>/dist
        path: Option<PathBuf>,
    },
}

#[derive(Args)]
struct GameArgs {
    /// Games to use (default: the one in the current directory, or the only one)
    games: Vec<String>,
    /// Use every game in the project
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
    let ws = || Workspace::load(&cwd);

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
                package: package.clone(),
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
        Cmd::List => {
            let ws = ws()?;
            if ws.games.is_empty() {
                println!("No games here. Create one with `retroctl new <name>`.");
            }
            for game in &ws.games {
                let meta = game.meta();
                let id = game.id().unwrap_or_else(|_| "(bad id)".into());
                let dir = game.dir.strip_prefix(&ws.root).unwrap_or(&game.dir);
                let dir = if dir.as_os_str().is_empty() {
                    ".".into()
                } else {
                    dir.display().to_string()
                };
                println!("{id:<8}  {:<24}  {:<8}  {dir}", meta.name, meta.version);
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
            let ws = ws()?;
            let games = ws.select(&games.games, games.all, &cwd)?;
            package::build(&ws, &games, !debug)?;
        }
        Cmd::Run {
            game,
            debug,
            espflash_args,
        } => {
            let ws = ws()?;
            let names: Vec<String> = game.into_iter().collect();
            let game = ws.select(&names, false, &cwd)?[0];
            package::build(&ws, &[game], !debug)?;
            flash::flash(&game.elf(&ws, !debug), &espflash_args)?;
        }
        Cmd::Flash { elf, espflash_args } => flash::flash(&elf, &espflash_args)?,
        Cmd::Package { games, out } => {
            let ws = ws()?;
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
            let ws = ws()?;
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
            let path = match path {
                Some(path) => path,
                None => ws()
                    .context("pass the path of a card or a packaged game")?
                    .root
                    .join("dist"),
            };
            if check::check_path(&path)? > 0 {
                return Ok(ExitCode::FAILURE);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
