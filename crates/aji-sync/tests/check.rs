//! A recording is judged against the game's record.

mod common;

use std::path::Path;

use aji_core::game::{AnalysisRules, Game};
use aji_core::{Color, Point, sgf};
use aji_sync::Picture;
use aji_sync::check::{Report, Verdict, check};
use aji_sync::recording::{Method, Recorder, Sample, WindowState};
use common::{Scene, draw};

/// The public-domain final the other tests use.
fn samsung_game() -> Game {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../aji-core/tests/fixtures/sgf/samsung-2025-final-2.sgf");
    let text = sgf::decode(&std::fs::read(path).unwrap()).text;
    let tree = sgf::parse_sgf(&text).unwrap().games.remove(0);
    Game::from_sgf(tree, AnalysisRules::default()).unwrap().0
}

fn board(game: &Game, number: usize) -> Scene {
    let node = game.main_line()[number];
    assert_eq!(game.move_number(node), number as u32);
    let mut scene = Scene::new(19, 20.0);
    for (i, stone) in game.board_at(node).stones().into_iter().enumerate() {
        let p = Point {
            x: (i % 19) as u8,
            y: (i / 19) as u8,
        };
        scene.stones.extend(stone.map(|color| (color, p)));
    }
    scene
}

fn title(number: usize) -> String {
    format!("> [高级房1] > 43581号对弈房 观战中[第{number:02}手] - 升降级")
}

/// Plays the first 30 moves, a second each, as `show` draws them under the titles `name` gives.
fn record(
    folder: &Path,
    game: &Game,
    name: impl Fn(usize) -> String,
    show: impl Fn(usize) -> Picture,
) -> Report {
    let mut recorder = Recorder::create(folder).unwrap();
    for number in 1..=30 {
        for tick in 0..5 {
            recorder
                .add(Sample {
                    at_ms: number as u64 * 1000 + tick * 200,
                    step: "watch",
                    method: Method::Surface,
                    window: WindowState::Normal,
                    title: &name(number),
                    picture: Ok(show(number)),
                })
                .unwrap();
        }
    }
    recorder.finish(31_000).unwrap();
    check(folder, Some(game)).unwrap()
}

#[test]
fn a_game_read_right_passes() {
    let dir = tempfile::tempdir().unwrap();
    let game = samsung_game();
    let report = record(&dir.path().join("r"), &game, title, |n| {
        draw(&board(&game, n))
    });
    let counts = &report.counts()[0].2;
    assert_eq!((counts.steady, counts.read, counts.right), (30, 30, 30));
    assert!(report.passes(Method::Surface), "{report}");
    assert!(!report.passes(Method::PrintWindow));
    let text = report.to_string();
    assert!(text.contains("surface: passes"), "{text}");
    assert!(text.contains("print-window: not recorded"), "{text}");
}

#[test]
fn one_wrong_stone_fails() {
    let dir = tempfile::tempdir().unwrap();
    let game = samsung_game();
    let report = record(&dir.path().join("r"), &game, title, |n| {
        let mut scene = board(&game, n);
        if n == 12 {
            // K1 is empty all through these moves.
            scene.stones.push((Color::White, Point { x: 9, y: 18 }));
        }
        draw(&scene)
    });
    let counts = &report.counts()[0].2;
    assert_eq!((counts.right, counts.wrong), (29, 1));
    assert!(!report.passes(Method::Surface));
    assert!(report.to_string().contains("WRONG"), "{report}");
}

#[test]
fn pictures_that_show_nothing_are_counted_as_that() {
    let dir = tempfile::tempdir().unwrap();
    let game = samsung_game();
    let report = record(&dir.path().join("r"), &game, title, |_| {
        Picture::new(60, 60, vec![0; 10_800]).unwrap()
    });
    let counts = &report.counts()[0].2;
    assert_eq!((counts.steady, counts.read), (30, 0));
    assert_eq!(counts.refused.get("blank"), Some(&30));
    assert!(!report.passes(Method::Surface));
}

/// Fox may change the title before it draws the stone, or the other way round.
#[test]
fn a_title_ahead_of_the_board_is_told_apart_from_a_wrong_board() {
    let dir = tempfile::tempdir().unwrap();
    let game = samsung_game();
    let report = record(
        &dir.path().join("r"),
        &game,
        |n| title(n + 1),
        |n| draw(&board(&game, n)),
    );
    let counts = &report.counts()[0].2;
    assert_eq!(counts.off.get(&-1), Some(&30));
    assert_eq!((counts.right, counts.wrong), (0, 0));
    assert_eq!(report.lines[0].verdict, Some(Verdict::Off(-1)));
}

#[test]
fn a_brief_picture_does_not_count() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("r");
    let game = samsung_game();
    let mut recorder = Recorder::create(&folder).unwrap();
    for (at_ms, number) in [(0, 1), (1000, 2), (1200, 3)] {
        recorder
            .add(Sample {
                at_ms,
                step: "watch",
                method: Method::Surface,
                window: WindowState::Normal,
                title: &title(number),
                picture: Ok(draw(&board(&game, number))),
            })
            .unwrap();
    }
    // Closed without an end: nobody knows how long the last picture stayed.
    drop(recorder);
    let report = check(&folder, Some(&game)).unwrap();
    let steady: Vec<bool> = report.lines.iter().map(|l| l.steady).collect();
    assert_eq!(steady, [true, false, false]);
}

#[test]
fn without_a_record_it_says_what_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let game = samsung_game();
    let folder = dir.path().join("r");
    record(&folder, &game, title, |n| draw(&board(&game, n)));
    let report = check(&folder, None).unwrap();
    assert!(report.lines.iter().all(|l| l.verdict.is_none()));
    assert!(report.to_string().contains("give the game's SGF"));
}
