//! Recordings replayed through the tracker: one drawn from a known game, and, when
//! `AJI_FOX_RECORDINGS` names a folder, the owner's private recordings of Fox.

mod common;

use std::path::Path;

use aji_core::game::{AnalysisRules, Game, Step};
use aji_core::{Point, sgf};
use aji_sync::recording::{Method, Recorder, Sample, WindowState};
use aji_sync::replay::Replay;
use aji_sync::track::{TrackState, Tracker};
use common::{Random, Scene, draw};

fn samsung_game() -> Game {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../aji-core/tests/fixtures/sgf/samsung-2025-final-2.sgf");
    let text = sgf::decode(&std::fs::read(path).unwrap()).text;
    let tree = sgf::parse_sgf(&text).unwrap().games.remove(0);
    Game::from_sgf(tree, AnalysisRules::default()).unwrap().0
}

/// The board after move `number`, with the last move marked by a dot as Fox marks it.
fn scene(game: &Game, number: usize) -> Scene {
    let node = game.main_line()[number];
    let mut scene = Scene::new(19, 20.0);
    for (i, stone) in game.board_at(node).stones().into_iter().enumerate() {
        let p = Point {
            x: (i % 19) as u8,
            y: (i / 19) as u8,
        };
        scene.stones.extend(stone.map(|color| (color, p)));
    }
    if let Some(aji_core::Move::Play(p)) = game.last_move(node) {
        scene.dots.push(p);
    }
    scene
}

fn title(number: usize) -> String {
    format!("> [高级房1] > 1号对弈房 观战中[第{number}手] - 升降级")
}

/// Records moves `from` to `to` of `game`, a little over a second each, as the probe would:
/// each move's title comes 100 ms before its picture, and some samples are lost.
fn record_game(folder: &Path, game: &Game, from: usize, to: usize, random: &mut Random) {
    let mut recorder = Recorder::create(folder).unwrap();
    let mut at = 0;
    for number in from..=to {
        let picture = draw(&scene(game, number));
        let before = draw(&scene(game, number.saturating_sub(1).max(from)));
        recorder
            .add(Sample {
                at_ms: at,
                step: "watch",
                method: Method::Surface,
                window: WindowState::Normal,
                title: &title(number),
                picture: Ok(before),
            })
            .unwrap();
        at += 100;
        for _ in 0..6 {
            if random.below(10) == 0 {
                at += 200;
                continue;
            }
            recorder
                .add(Sample {
                    at_ms: at,
                    step: "watch",
                    method: Method::Surface,
                    window: WindowState::Normal,
                    title: &title(number),
                    picture: Ok(picture.clone()),
                })
                .unwrap();
            at += 200;
        }
    }
    recorder.finish(at).unwrap();
}

#[test]
fn a_drawn_recording_replays_into_the_games_line() {
    let game = samsung_game();
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("drawn");
    record_game(&folder, &game, 20, 58, &mut Random(7));
    let replay = Replay::open(&folder).unwrap();
    let mut tracker = Tracker::new();
    for sample in replay.samples() {
        tracker.push(sample);
    }
    let tracked = tracker.tracked();
    assert_eq!(tracked.state, TrackState::Following);
    let line = tracked.line.expect("a line");
    let start = game.main_line()[20];
    assert_eq!(
        line.start.setup.len(),
        game.board_at(start).stones().iter().flatten().count()
    );
    let expected: Vec<Step> = game.main_line()[21..=58]
        .iter()
        .map(|&node| game.step_at(node).unwrap())
        .collect();
    assert_eq!(line.steps, expected);
}

#[test]
fn replay_resamples_so_steady_pictures_are_accepted() {
    let game = samsung_game();
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("steady");
    let mut recorder = Recorder::create(&folder).unwrap();
    // Each picture is written once, as the recorder keeps only changes.
    for (i, number) in [10, 11].into_iter().enumerate() {
        recorder
            .add(Sample {
                at_ms: i as u64 * 2000,
                step: "watch",
                method: Method::Surface,
                window: WindowState::Normal,
                title: &title(number),
                picture: Ok(draw(&scene(&game, number))),
            })
            .unwrap();
    }
    recorder.finish(4000).unwrap();
    let replay = Replay::open(&folder).unwrap();
    assert_eq!(replay.duration_ms(), 4000);
    let samples: Vec<_> = replay.samples().collect();
    assert_eq!(samples.len(), 20);
    assert_eq!(samples[1].at_ms - samples[0].at_ms, 200);
    let mut tracker = Tracker::new();
    for sample in samples {
        tracker.push(sample);
    }
    assert_eq!(tracker.tracked().line.unwrap().steps.len(), 1);
}

/// The owner's recordings of Fox, kept out of git. Run with
/// `AJI_FOX_RECORDINGS=<folder> cargo test -p aji-sync --test replay -- --nocapture`.
#[test]
fn a_real_recording_tracks_consistently() {
    let Some(root) = std::env::var_os("AJI_FOX_RECORDINGS") else {
        return;
    };
    let mut folders: Vec<_> = std::fs::read_dir(root)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("recording.jsonl").exists())
        .collect();
    folders.sort();
    assert!(!folders.is_empty(), "no recording in AJI_FOX_RECORDINGS");
    for folder in folders {
        let replay = Replay::open(&folder).unwrap();
        let mut tracker = Tracker::new();
        let mut step = String::new();
        let mut positions_while_watching = 0;
        println!("{}", folder.display());
        for (name, sample) in replay.timeline() {
            if name != step {
                if !step.is_empty() {
                    let t = tracker.tracked();
                    let steps = t.line.as_ref().map_or(0, |l| l.steps.len());
                    println!(
                        "  end of {step}: {:?}, {steps} steps, move {:?}",
                        t.state, t.number
                    );
                    if step == "minimised" {
                        assert!(matches!(t.state, TrackState::Minimised { .. }), "{step}");
                    }
                }
                step = name.to_owned();
            }
            let before = tracker.tracked().line.map_or(0, |l| l.steps.len());
            if let Some(t) = tracker.push(sample) {
                let Some(line) = t.line else {
                    println!("    {step}: {:?}, no line yet", t.state);
                    continue;
                };
                for s in &line.steps[before.min(line.steps.len())..] {
                    let text = format!("{step}: {s:?}");
                    println!("    {}", text.chars().take(120).collect::<String>());
                    if step == "watch" && matches!(s, Step::Position { .. }) {
                        positions_while_watching += 1;
                    }
                }
            }
        }
        let t = tracker.tracked();
        println!("  end of {step}: {:?}, move {:?}", t.state, t.number);
        if step == "next-game" {
            assert!(matches!(t.state, TrackState::NewGame { .. }), "next-game");
        }
        assert_eq!(
            positions_while_watching, 0,
            "a move while watching became a position"
        );
    }
}
