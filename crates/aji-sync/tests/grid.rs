//! The board's lines are found at every size and scale, and nowhere else.

mod common;

use aji_core::Point;
use aji_sync::{Grid, Picture, grid};
use common::{Look, Random, Scene, canvas, draw, samsung, screenshot};

const STEPS: [f32; 4] = [14.5, 20.0, 28.3, 46.7];
const LOOKS: [Look; 3] = [Look::Flat, Look::Shaded, Look::Raised];

/// How far the grid's corners are from where the scene drew them.
fn off(grid: &Grid, scene: &Scene) -> f32 {
    let far = scene.size - 1;
    [(0, 0), (far, 0), (0, far), (far, far)]
        .into_iter()
        .map(|(x, y)| {
            let (fx, fy) = grid.point(Point { x, y });
            (fx - scene.line(x) - 0.5)
                .abs()
                .max((fy - scene.line(y) - 0.5).abs())
        })
        .fold(0.0, f32::max)
}

/// Checks the likeliest grid.
fn assert_found(scene: &Scene, what: &str) {
    let found = grid::find(&draw(scene));
    let first = found.first().unwrap_or_else(|| panic!("{what}: no grid"));
    assert_eq!(first.size.get(), scene.size, "{what}");
    let off = off(first, scene);
    assert!(off <= scene.step * 0.1, "{what}: off by {off}");
}

#[test]
fn empty_boards_of_every_size_and_scale() {
    for size in [19, 13, 9] {
        for step in STEPS {
            for look in LOOKS {
                let scene = Scene {
                    look,
                    ..Scene::new(size, step)
                };
                assert_found(&scene, &format!("{size} at {step} {look:?}"));
            }
        }
    }
}

#[test]
fn a_game_under_way_with_noise() {
    for step in STEPS {
        for look in LOOKS {
            for noise in [0, 6] {
                let scene = Scene {
                    noise,
                    ..samsung(step, look)
                };
                assert_found(&scene, &format!("{step} {look:?} noise {noise}"));
            }
        }
    }
}

#[test]
fn a_crowded_board() {
    let mut random = Random(1);
    for round in 0..60 {
        let mut scene = Scene::new(19, 28.3);
        for y in 0..19 {
            for x in 0..19 {
                // About 250 stones, as at the end of a long game.
                if random.below(10) < 7 {
                    let color = if random.below(2) == 0 {
                        aji_core::Color::Black
                    } else {
                        aji_core::Color::White
                    };
                    scene.stones.push((color, Point { x, y }));
                }
            }
        }
        // Stones may hide an outer line, so the board may be a later answer.
        let found = grid::find(&draw(&scene));
        assert!(
            found
                .iter()
                .any(|g| g.size.get() == 19 && off(g, &scene) <= scene.step * 0.1),
            "round {round}: {found:?}"
        );
    }
}

#[test]
fn a_wide_frame_around_the_board() {
    let scene = Scene {
        margin: 90.0,
        ..samsung(28.3, Look::Flat)
    };
    assert_found(&scene, "wide margin");
}

#[test]
fn pictures_without_a_board() {
    let flat = Picture::new(300, 300, vec![90; 270_000]).unwrap();
    assert_eq!(grid::find(&flat), []);

    let mut random = Random(3);
    let noise = (0..270_000).map(|_| random.below(256) as u8).collect();
    assert_eq!(
        grid::find(&Picture::new(300, 300, noise).unwrap()),
        [],
        "noise"
    );

    // Uneven stripes both ways, like a table or a list.
    let mut c = canvas(&Scene {
        size: 9,
        margin: 200.0,
        ..Scene::new(9, 0.01)
    });
    let mut at = 12.0;
    let mut gap = 9.0;
    while at < 380.0 {
        c.fill(at, 0.0, 1.0, 400.0, [0.0; 3]);
        c.fill(0.0, at, 400.0, 1.0, [0.0; 3]);
        gap = if gap > 30.0 { 11.0 } else { gap * 1.37 };
        at += gap;
    }
    assert_eq!(grid::find(&c.picture()), [], "stripes");

    let tiny = Picture::new(1, 1, vec![0; 3]).unwrap();
    assert_eq!(grid::find(&tiny), []);
}

#[test]
fn ajis_own_boards() {
    for (name, size) in [
        ("empty-9.png", 9),
        ("empty-13.png", 13),
        ("empty-19.png", 19),
        ("samsung-58@1x.png", 19),
        ("samsung-58@2x.png", 19),
        ("set-kaya-yunzi.png", 19),
        ("set-walnut-slate.png", 19),
        ("set-graphite-flat.png", 19),
        ("set-ink-flat.png", 19),
        ("set-printed-flat.png", 19),
    ] {
        let found = grid::find(&screenshot(name));
        assert_eq!(found.first().map(|g| g.size.get()), Some(size), "{name}");
    }
}
