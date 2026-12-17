//! A game as a source reports it (a live broadcast, or a board read from another client's
//! window), and how a new report compares with the moves a game already has from that source.

use super::record::{Game, GameError, NodeId};
use super::rules::AnalysisRules;
use crate::coords::{BoardSize, Color, Move, Point};
use crate::sgf::SgfTree;

/// Where a source's game starts: the board and the setup on the root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceStart {
    pub size: BoardSize,
    /// Setup stones on the root, row by row.
    pub setup: Vec<(Color, Point)>,
    /// The root's `PL`, if any.
    pub to_play: Option<Color>,
}

/// One node of a source's main line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// A move; a pass is a move.
    Play(Color, Move),
    /// A position the source reached in an order it cannot prove (a board read after a long
    /// pause): every point, row by row, and whose turn it is.
    Position {
        stones: Vec<Option<Color>>,
        to_play: Color,
    },
}

/// A source's whole game so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceLine {
    pub start: SourceStart,
    /// The main line in order.
    pub steps: Vec<Step>,
}

/// How an incoming line relates to the source moves a game already has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineDiff {
    Same,
    /// The first `from` moves agree and the line has more.
    Append {
        from: usize,
    },
    /// The first `at` moves agree and move `at` differs.
    Correct {
        at: usize,
    },
    /// The line is the first `to` moves of what the game has.
    TakeBack {
        to: usize,
    },
    /// Another size or another start: not this game.
    Restart,
}

impl SourceLine {
    /// The root's `SZ`, `AB`, `AW` and `PL`, then the first-child chain's steps: moves, and
    /// nodes that set stones or the turn. Other nodes are skipped; variations are ignored.
    pub fn from_sgf(tree: &SgfTree) -> Result<SourceLine, GameError> {
        let (game, _) = Game::from_sgf(tree.clone(), AnalysisRules::Chinese)?;
        Ok(Self::of_game(&game))
    }

    /// The same reading of a game already open, so a game and its source never disagree on
    /// where it starts.
    pub fn of_game(game: &Game) -> SourceLine {
        let root = game.root();
        let size = game.size();
        let board = game.board_at(root);
        let n = size.get();
        let setup = (0..n)
            .flat_map(|y| (0..n).map(move |x| Point { x, y }))
            .filter_map(|p| board.get(p).map(|color| (color, p)))
            .collect();
        let to_play = game.sgf(root).first("PL").and_then(|v| match v.trim() {
            "B" | "b" => Some(Color::Black),
            "W" | "w" => Some(Color::White),
            _ => None,
        });
        let steps = game.main_line()[1..]
            .iter()
            .filter_map(|&id| game.step_at(id))
            .collect();
        SourceLine {
            start: SourceStart {
                size,
                setup,
                to_play,
            },
            steps,
        }
    }
}

impl Game {
    /// The step a node stands for in a source's line: its move, else the position it sets with
    /// setup stones or `PL`; `None` for a node that does neither, or an unreadable move.
    pub fn step_at(&self, node: NodeId) -> Option<Step> {
        if let Ok(Some((color, mv))) = self.recorded_move(node) {
            return Some(Step::Play(color, mv));
        }
        let sgf = self.sgf(node);
        let sets = ["AB", "AW", "AE", "PL"]
            .iter()
            .any(|id| sgf.get(id).is_some());
        (sets && self.recorded_move(node).is_ok()).then(|| Step::Position {
            stones: self.board_at(node).stones(),
            to_play: self.to_play(node),
        })
    }
}

/// Compares an incoming line with the source moves the game already has.
pub fn compare(had: &SourceStart, had_steps: &[Step], incoming: &SourceLine) -> LineDiff {
    if *had != incoming.start {
        return LineDiff::Restart;
    }
    let shared = had_steps
        .iter()
        .zip(&incoming.steps)
        .take_while(|(a, b)| a == b)
        .count();
    let (had_len, new_len) = (had_steps.len(), incoming.steps.len());
    match () {
        _ if shared == had_len && shared == new_len => LineDiff::Same,
        _ if shared == had_len => LineDiff::Append { from: shared },
        _ if shared == new_len => LineDiff::TakeBack { to: shared },
        _ => LineDiff::Correct { at: shared },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sgf::parse_sgf;

    fn line(text: &str) -> SourceLine {
        let tree = parse_sgf(text).unwrap().games.into_iter().next().unwrap();
        SourceLine::from_sgf(&tree).unwrap()
    }

    fn diff(had: &str, incoming: &str) -> LineDiff {
        let had = line(had);
        compare(&had.start, &had.steps, &line(incoming))
    }

    fn pt(s: &str) -> Point {
        let b = s.as_bytes();
        Point {
            x: b[0] - b'a',
            y: b[1] - b'a',
        }
    }

    const FIVE: &str = "(;SZ[19];B[pd];W[dp];B[pp];W[dd];B[fc])";

    #[test]
    fn the_same_line_is_same() {
        assert_eq!(diff(FIVE, FIVE), LineDiff::Same);
        assert_eq!(diff("(;SZ[19])", "(;SZ[19])"), LineDiff::Same);
    }

    #[test]
    fn more_moves_append_after_the_shared_ones() {
        let more = "(;SZ[19];B[pd];W[dp];B[pp];W[dd];B[fc];W[cf];B[qj])";
        assert_eq!(
            diff(
                "(;SZ[19];B[pd];W[dp];B[pp])",
                "(;SZ[19];B[pd];W[dp];B[pp];W[dd];B[fc])"
            ),
            LineDiff::Append { from: 3 }
        );
        assert_eq!(diff(FIVE, more), LineDiff::Append { from: 5 });
        assert_eq!(diff("(;SZ[19])", FIVE), LineDiff::Append { from: 0 });
    }

    #[test]
    fn a_different_first_move_is_a_correction_at_zero() {
        assert_eq!(
            diff(FIVE, "(;SZ[19];B[qd];W[dp])"),
            LineDiff::Correct { at: 0 }
        );
    }

    #[test]
    fn a_different_later_move_is_a_correction_there() {
        let had = "(;SZ[19];B[pd];W[dp];B[pp];W[dd];B[fc];W[cf];B[qj])";
        let incoming = "(;SZ[19];B[pd];W[dp];B[pp];W[dd];B[fd];W[cf];B[qj])";
        assert_eq!(diff(had, incoming), LineDiff::Correct { at: 4 });
    }

    #[test]
    fn fewer_moves_are_a_take_back() {
        assert_eq!(
            diff("(;SZ[19];B[pd];W[dp];B[pp];W[dd])", "(;SZ[19];B[pd];W[dp])"),
            LineDiff::TakeBack { to: 2 }
        );
        assert_eq!(diff(FIVE, "(;SZ[19])"), LineDiff::TakeBack { to: 0 });
    }

    #[test]
    fn fewer_moves_with_a_different_last_one_is_a_correction() {
        assert_eq!(
            diff("(;SZ[19];B[pd];W[dp];B[pp];W[dd])", "(;SZ[19];B[pd];W[dq])"),
            LineDiff::Correct { at: 1 }
        );
    }

    #[test]
    fn another_size_or_setup_is_a_restart() {
        assert_eq!(diff(FIVE, "(;SZ[13];B[dd])"), LineDiff::Restart);
        assert_eq!(
            diff("(;SZ[19]AB[dd])", "(;SZ[19]AB[dd][pp])"),
            LineDiff::Restart
        );
        assert_eq!(
            diff("(;SZ[19]AB[dd])", "(;SZ[19]AB[dd]PL[W])"),
            LineDiff::Restart
        );
    }

    #[test]
    fn passes_compare_as_moves() {
        let a = line("(;SZ[19];B[];W[pd])");
        let b = line("(;SZ[19];B[tt];W[pd])");
        assert_eq!(a.steps[0], Step::Play(Color::Black, Move::Pass));
        assert_eq!(compare(&a.start, &a.steps, &b), LineDiff::Same);
    }

    #[test]
    fn an_illegal_move_is_kept_in_the_line() {
        let l = line("(;SZ[19];B[dd];W[dd])");
        assert_eq!(
            l.steps,
            [
                Step::Play(Color::Black, Move::Play(pt("dd"))),
                Step::Play(Color::White, Move::Play(pt("dd")))
            ]
        );
    }

    #[test]
    fn variations_and_moveless_nodes_are_ignored() {
        let l = line("(;SZ[19];B[pd](;W[dp];C[x];B[pp])(;W[dd]))");
        let moves: Vec<_> = l
            .steps
            .iter()
            .map(|step| match step {
                Step::Play(_, mv) => *mv,
                Step::Position { .. } => panic!("a move"),
            })
            .collect();
        assert_eq!(
            moves,
            [
                Move::Play(pt("pd")),
                Move::Play(pt("dp")),
                Move::Play(pt("pp"))
            ]
        );
    }

    #[test]
    fn an_empty_record_reads_as_19_with_no_moves() {
        let l = line("(;)");
        assert_eq!(l.start.size, BoardSize::NINETEEN);
        assert!(l.start.setup.is_empty());
        assert_eq!(l.start.to_play, None);
        assert!(l.steps.is_empty());
    }

    #[test]
    fn a_setup_node_in_the_main_line_reads_as_a_position_step() {
        let l = line("(;SZ[9];B[cc];AB[ee][gg]PL[W];W[dd])");
        assert_eq!(l.steps.len(), 3);
        assert_eq!(l.steps[0], Step::Play(Color::Black, Move::Play(pt("cc"))));
        let Step::Position { stones, to_play } = &l.steps[1] else {
            panic!("a position");
        };
        assert_eq!(*to_play, Color::White);
        assert_eq!(stones.iter().filter(|s| s.is_some()).count(), 3);
        assert_eq!(l.steps[2], Step::Play(Color::White, Move::Play(pt("dd"))));
    }

    #[test]
    fn a_comment_node_is_no_step() {
        let l = line("(;SZ[9];B[cc];C[nice];W[dd])");
        assert_eq!(l.steps.len(), 2);
    }

    #[test]
    fn positions_compare_by_board_and_turn() {
        let had = line("(;SZ[9];B[cc];AB[ee]PL[W])");
        let same = line("(;SZ[9];B[cc];AB[ee]PL[W])");
        let other_turn = line("(;SZ[9];B[cc];AB[ee]PL[B])");
        let other_board = line("(;SZ[9];B[cc];AB[ff]PL[W])");
        let diff = |l: &SourceLine| compare(&had.start, &had.steps, l);
        assert_eq!(diff(&same), LineDiff::Same);
        assert_eq!(diff(&other_turn), LineDiff::Correct { at: 1 });
        assert_eq!(diff(&other_board), LineDiff::Correct { at: 1 });
    }

    #[test]
    fn alloc_position_turns_the_parent_board_into_the_stones() {
        let tree = parse_sgf("(;SZ[9];B[cc];W[dd])")
            .unwrap()
            .games
            .into_iter()
            .next()
            .unwrap();
        let (mut game, _) = Game::from_sgf(tree, AnalysisRules::Chinese).unwrap();
        let tip = *game.main_line().last().unwrap();
        let mut stones = game.board_at(tip).stones();
        let at = |p: Point| usize::from(p.y) * 9 + usize::from(p.x);
        stones[at(pt("dd"))] = None;
        stones[at(pt("ee"))] = Some(Color::Black);
        stones[at(pt("ff"))] = Some(Color::White);
        let node = game.alloc_position(tip, &stones, Color::Black);
        game.apply_op(&crate::game::Op::Attach {
            node,
            parent: tip,
            index: 0,
        });
        assert_eq!(game.board_at(node).stones(), stones);
        assert_eq!(game.to_play(node), Color::Black);
        assert_eq!(game.sgf(node).first("AE"), Some("dd"));
        assert_eq!(
            game.step_at(node),
            Some(Step::Position {
                stones,
                to_play: Color::Black
            })
        );
    }

    #[test]
    fn setup_and_to_play_come_from_the_root() {
        let l = line("(;SZ[9]AB[cc][gg]AW[ee]PL[W])");
        assert_eq!(l.start.size.get(), 9);
        assert_eq!(
            l.start.setup,
            [
                (Color::Black, pt("cc")),
                (Color::White, pt("ee")),
                (Color::Black, pt("gg"))
            ]
        );
        assert_eq!(l.start.to_play, Some(Color::White));
    }
}
