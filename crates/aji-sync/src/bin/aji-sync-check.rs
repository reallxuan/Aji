//! Reads a recording of Fox's board and reports how well the board reader did.
//!
//! `aji-sync-check [--timeline] <recording folder> [game.sgf]`
//!
//! Without an SGF file it takes the only one in the folder. `--timeline` also lists every entry,
//! which shows what Fox's title does while the owner looks back or tries moves.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use aji_core::game::{AnalysisRules, Game};
use aji_core::sgf;
use aji_sync::check::check;

const USAGE: &str = "usage: aji-sync-check [--timeline] <recording folder> [game.sgf]";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<(), String> {
    let mut timeline = false;
    let mut paths = Vec::new();
    for arg in std::env::args_os().skip(1) {
        if arg == "--timeline" {
            timeline = true;
        } else {
            paths.push(PathBuf::from(arg));
        }
    }
    let (folder, record) = match paths.as_slice() {
        [folder] => (folder, only_sgf(folder)),
        [folder, record] => (folder, Some(record.clone())),
        _ => return Err(USAGE.into()),
    };
    let game = record.as_deref().map(open).transpose()?;
    match &record {
        Some(path) => println!("Compared with {}\n", path.display()),
        None => println!("No single SGF file in the folder, so nothing to compare with.\n"),
    }
    let report = check(folder, game.as_ref()).map_err(|e| format!("{}: {e}", folder.display()))?;
    if timeline {
        println!("{}", report.timeline());
    }
    print!("{report}");
    Ok(())
}

fn only_sgf(folder: &Path) -> Option<PathBuf> {
    let mut found = std::fs::read_dir(folder)
        .ok()?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sgf")));
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

fn open(path: &Path) -> Result<Game, String> {
    let fail = |e: String| format!("{}: {e}", path.display());
    let bytes = std::fs::read(path).map_err(|e| fail(e.to_string()))?;
    let games = sgf::parse_sgf(&sgf::decode(&bytes).text)
        .map_err(|e| fail(format!("{e:?}")))?
        .games;
    let first = games
        .into_iter()
        .next()
        .ok_or_else(|| fail("no game".into()))?;
    // Only the moves matter here, so any rules do.
    Game::from_sgf(first, AnalysisRules::default())
        .map(|(game, _)| game)
        .map_err(|e| fail(format!("{e:?}")))
}
