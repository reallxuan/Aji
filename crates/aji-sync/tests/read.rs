//! Stones are read right or not at all.

mod common;

use aji_core::{Color, Point};
use aji_sync::{Doubt, Picture, Reading, grid, read, read_board};
use common::{
    Canvas, Look, Random, SAMSUNG_58_LAST, Scene, canvas, draw, samsung, screenshot, stones,
    stretched,
};

const STEPS: [f32; 4] = [20.0, 23.7, 28.3, 46.7];
const LOOKS: [Look; 3] = [Look::Flat, Look::Shaded, Look::Raised];
const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];

fn reading(scene: &Scene, what: &str) -> Reading {
    match read_board(&draw(scene)) {
        Ok((_, reading)) => reading,
        Err(doubt) => panic!("{what}: {doubt:?}"),
    }
}

fn assert_reads(scene: &Scene, what: &str) -> Reading {
    let reading = reading(scene, what);
    assert_eq!(reading.size.get(), scene.size, "{what}");
    assert_eq!(reading.stones, scene.expected(), "{what}");
    reading
}

/// `count` stones on free points, colours at random.
fn scattered(random: &mut Random, count: usize) -> Vec<(Color, Point)> {
    let mut points: Vec<Point> = (0..19)
        .flat_map(|y| (0..19).map(move |x| Point { x, y }))
        .collect();
    (0..count)
        .map(|_| {
            let p = points.swap_remove(random.below(points.len() as u64) as usize);
            let color = match random.below(2) {
                0 => Color::Black,
                _ => Color::White,
            };
            (color, p)
        })
        .collect()
}

#[test]
fn a_game_at_every_scale() {
    for step in STEPS {
        for look in LOOKS {
            for noise in [0, 6] {
                let scene = Scene {
                    noise,
                    ..samsung(step, look)
                };
                let what = format!("{step} {look:?} noise {noise}");
                let reading = assert_reads(&scene, &what);
                assert_eq!((reading.marked, reading.last), (vec![], None), "{what}");
            }
        }
    }
}

#[test]
fn a_window_stretched_by_display_scaling() {
    for step in [23.0, 28.3, 37.0] {
        for factor in [1.1, 1.25, 1.5, 1.75, 2.0] {
            for look in LOOKS {
                let mut scene = samsung(step, look);
                scene.dots = vec![SAMSUNG_58_LAST];
                let what = format!("{step} by {factor} {look:?}");
                let (_, reading) = read_board(&stretched(&draw(&scene), factor))
                    .unwrap_or_else(|e| panic!("{what}: {e:?}"));
                assert_eq!(reading.stones, scene.expected(), "{what}");
                assert_eq!(reading.last, Some(SAMSUNG_58_LAST), "{what}");
            }
        }
    }
}

#[test]
fn empty_boards() {
    for size in [19, 13, 9] {
        for step in STEPS {
            for look in LOOKS {
                let scene = Scene {
                    look,
                    ..Scene::new(size, step)
                };
                assert_reads(&scene, &format!("{size} at {step} {look:?}"));
            }
        }
    }
}

#[test]
fn crowded_boards() {
    let mut random = Random(11);
    for round in 0..50 {
        for look in LOOKS {
            let scene = Scene {
                stones: scattered(&mut random, 200 + round),
                look,
                ..Scene::new(19, 28.3)
            };
            assert_reads(&scene, &format!("round {round} {look:?}"));
        }
    }
}

/// Every point holds each colour once, the edges and corners above all.
#[test]
fn a_stone_on_every_point() {
    for look in LOOKS {
        for step in STEPS {
            for turn in 0..4 {
                let mut scene = Scene {
                    look,
                    ..Scene::new(19, step)
                };
                for y in 0..19u8 {
                    for x in 0..19u8 {
                        match (x + y + turn) % 4 {
                            0 => scene.stones.push((Color::Black, Point { x, y })),
                            2 => scene.stones.push((Color::White, Point { x, y })),
                            _ => {}
                        }
                    }
                }
                assert_reads(&scene, &format!("{look:?} at {step}, turn {turn}"));
            }
        }
    }
}

#[test]
fn the_last_move_is_found_by_any_mark() {
    for step in STEPS {
        for look in LOOKS {
            // H18 is White, B18 Black.
            for p in [SAMSUNG_58_LAST, Point { x: 1, y: 1 }] {
                let what = format!("{step} {look:?} {p:?}");
                let dot = Scene {
                    dots: vec![p],
                    ..samsung(step, look)
                };
                let reading = assert_reads(&dot, &what);
                assert_eq!((reading.marked, reading.last), (vec![p], Some(p)), "{what}");
                for ink in [RED, BLUE] {
                    let number = Scene {
                        numbers: vec![(p, 58)],
                        inks: vec![(p, ink)],
                        ..samsung(step, look)
                    };
                    let reading = assert_reads(&number, &what);
                    assert_eq!((reading.marked, reading.last), (vec![p], Some(p)), "{what}");
                }
            }
        }
    }
}

/// Fox shows a variation as stones numbered from 1, the first in red. Which stone was played last
/// in the game, such a picture does not say.
#[test]
fn every_numbered_stone_is_marked() {
    for step in STEPS {
        let mut scene = samsung(step, Look::Flat);
        let mut numbered: Vec<Point> = scene.stones.iter().take(15).map(|s| s.1).collect();
        scene.numbers = numbered.iter().copied().zip(1..).collect();
        scene.inks = vec![(numbered[0], RED)];
        let reading = assert_reads(&scene, &format!("{step}"));
        numbered.sort_unstable_by_key(|p| (p.y, p.x));
        assert_eq!(reading.marked, numbered, "{step}");
        assert_eq!(reading.last, None, "{step}");
    }
}

/// Fox draws a small arrow and a number under the board while it shows a variation.
#[test]
fn signs_in_the_margin_do_not_matter() {
    for step in STEPS {
        let scene = samsung(step, Look::Flat);
        let mut c = canvas(&scene);
        let bottom = scene.line(18) + step * 0.12;
        for x in [2.0, 16.0, 17.0] {
            c.fill(scene.margin + step * x, bottom, 2.0, step * 0.5, [0.0; 3]);
            c.fill(
                scene.margin + step * x,
                bottom,
                step * 0.4,
                step * 0.4,
                [0.0; 3],
            );
        }
        let (_, reading) = read_board(&c.picture()).unwrap_or_else(|e| panic!("{step}: {e:?}"));
        assert_eq!(reading.stones, scene.expected(), "{step}");
    }
}

#[test]
fn numbers_on_every_stone() {
    let mut scene = samsung(28.3, Look::Flat);
    scene.numbers = scene.stones.iter().map(|s| s.1).zip(1..).collect();
    let reading = assert_reads(&scene, "all numbered");
    assert_eq!(reading.marked.len(), scene.stones.len());
    assert_eq!(reading.last, None);
}

/// Another window lies over part of the board, and the picture is steady. The grid is still
/// known from before.
#[test]
fn a_covered_board_is_refused() {
    for look in LOOKS {
        let scene = samsung(28.3, look);
        let grid = grid::find(&draw(&scene))[0];
        let side = scene.margin * 2.0 + scene.step * 18.0;
        for ink in [
            [255.0; 3],
            [0.0; 3],
            [128.0; 3],
            [222.0, 184.0, 122.0],
            [32.0, 96.0, 200.0],
        ] {
            let covers = [
                (0.0, 0.0, side / 3.0, side),
                (0.0, 0.0, side, side),
                // Four by four points in the empty lower half.
                (
                    side - 4.4 * scene.step,
                    side - 4.4 * scene.step,
                    200.0,
                    200.0,
                ),
                // A tooltip over two points.
                (
                    9.6 * scene.step,
                    9.6 * scene.step,
                    scene.step * 2.0,
                    scene.step,
                ),
            ];
            for (x, y, width, height) in covers {
                let mut c: Canvas = canvas(&scene);
                c.fill(x, y, width, height, ink);
                let picture = c.picture();
                let what = format!("{look:?} {ink:?} at {x},{y} {width}x{height}");
                assert!(read::read(&picture, &grid).is_err(), "{what}, grid known");
                assert!(read_board(&picture).is_err(), "{what}");
            }
        }
    }
}

#[test]
fn a_transparent_stone_is_never_a_stone() {
    for look in LOOKS {
        for (color, p) in [
            (Color::Black, Point { x: 9, y: 9 }),
            (Color::White, Point { x: 10, y: 12 }),
        ] {
            for (alone, faint) in [(false, 0.5), (true, 0.5), (false, 0.75), (true, 0.75)] {
                let mut scene = samsung(28.3, look);
                scene.faint = faint;
                if alone {
                    scene.stones.clear();
                }
                // The point is empty: no reading may show a stone there.
                let without = scene.expected();
                scene.stones.push((color, p));
                scene.ghosts = vec![p];
                let what = format!("{look:?} {color:?} alone {alone} at {faint}");
                match read_board(&draw(&scene)) {
                    Ok((_, reading)) => assert_eq!(reading.stones, without, "{what}"),
                    Err(doubt) => assert_eq!(doubt, Doubt::Point(p), "{what}"),
                }
            }
        }
    }
}

/// A picture taken while the window draws: the top is new and the bottom old.
#[test]
fn a_half_drawn_picture_reads_as_one_of_the_two_or_not_at_all() {
    let after = samsung(28.3, Look::Flat);
    let mut before = after.clone();
    before.stones.retain(|s| s.1 != SAMSUNG_58_LAST);
    let (new, old) = (canvas(&after), canvas(&before));
    for cut in (0..new.height).step_by(5) {
        let at = (cut * new.width) as usize;
        let mixed = Canvas {
            pixels: [&new.pixels[..at], &old.pixels[at..]].concat(),
            ..canvas(&before)
        };
        if let Ok((_, reading)) = read_board(&mixed.picture()) {
            assert!(
                [before.expected(), after.expected()].contains(&reading.stones),
                "cut at {cut}"
            );
        }
    }
}

#[test]
fn blank_and_empty_pictures_say_why() {
    let black = Picture::new(300, 300, vec![0; 270_000]).unwrap();
    assert_eq!(read_board(&black).unwrap_err(), Doubt::Blank);
    let mut half = canvas(&Scene::new(19, 20.0));
    half.pixels
        .iter_mut()
        .skip(1000)
        .for_each(|p| *p = [9.0; 3]);
    assert_eq!(read_board(&half.picture()).unwrap_err(), Doubt::NoGrid);

    // A grid from a larger window, before it shrank.
    let large = grid::find(&draw(&Scene::new(19, 28.3)))[0];
    let small = draw(&Scene::new(19, 20.0));
    assert!(read::read(&small, &large).is_err());
}

#[test]
fn ajis_own_boards() {
    let scene = Scene {
        stones: stones(&common::SAMSUNG_58),
        ..Scene::new(19, 28.0)
    };
    for (name, last) in [
        ("samsung-58@1x.png", Some(SAMSUNG_58_LAST)),
        ("samsung-58@2x.png", Some(SAMSUNG_58_LAST)),
    ] {
        let (_, reading) =
            read_board(&screenshot(name)).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(reading.stones, scene.expected(), "{name}");
        assert_eq!(reading.last, last, "{name}");
    }
    for size in [9, 13, 19] {
        let (_, reading) = read_board(&screenshot(&format!("empty-{size}.png"))).unwrap();
        assert!(reading.stones.iter().all(Option::is_none), "{size}");
    }
}
