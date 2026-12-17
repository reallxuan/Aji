//! Turns what Aji sees of a Fox game window, sample after sample, into the game's moves (board
//! sync design, section 4). The move number in the title decides *whether* something new
//! happened; the stones decide *what*. A move is added only when it can be proven; a change
//! that cannot be ordered becomes one position, never invented moves.

use aji_core::game::{Board, SourceLine, SourceStart, Step};
use aji_core::{BoardSize, Color, Move, Point};

use crate::read::Reading;
use crate::recording::WindowState;
use crate::title::{self, FoxTitle, GameState};

/// What one look at the window gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    pub at_ms: u64,
    pub window: WindowState,
    pub title: String,
    /// The board, or why it could not be read.
    pub reading: Result<Reading, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrackState {
    /// Nothing accepted yet.
    Starting,
    /// A position is seen, but not yet whose turn it is: the line starts with the next move.
    Holding,
    Following,
    /// The window is minimised; `waiting` is how many moves the title counts past the line.
    Minimised {
        waiting: u32,
    },
    /// The board cannot be read; the line keeps its last good move.
    Unreadable,
    /// Another room, or the move number restarted on a nearly empty board. The line is still
    /// the old game's.
    NewGame {
        room: String,
    },
    Over {
        result: Option<String>,
    },
    Gone,
}

/// The tracker's view of the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tracked {
    /// The game so far; `None` until its start and whose turn it is are known.
    pub line: Option<SourceLine>,
    pub state: TrackState,
    pub room: Option<String>,
    /// The move number of the line's last step, as the title counted it.
    pub number: Option<u32>,
    /// The window's title, as Fox wrote it.
    pub title: String,
}

/// The game being followed.
#[derive(Debug, Clone)]
struct Followed {
    room: String,
    start: SourceStart,
    steps: Vec<Step>,
    board: Board,
    to_play: Color,
    number: u32,
    /// The boards the line has passed through, the start's first: a board among them is the
    /// owner taking a move back, not another game.
    history: Vec<Vec<Option<Color>>>,
}

/// A first position whose turn is not known yet.
#[derive(Debug, Clone)]
struct Held {
    room: String,
    number: u32,
    reading: Reading,
}

/// How long after a restore an unreadable picture is taken for the window still opening.
const RESTORE_MS: u64 = 2_000;

pub struct Tracker {
    /// The previous sample: a sample is accepted only when it equals the one before.
    seen: Option<(String, Reading)>,
    /// When the window came back from minimised, while the line still says minimised.
    restored_at: Option<u64>,
    held: Option<Held>,
    game: Option<Followed>,
    out: Tracked,
}

impl Default for Tracker {
    fn default() -> Self {
        Self::new()
    }
}

fn point(size: BoardSize, i: usize) -> Point {
    let n = usize::from(size.get());
    Point {
        x: (i % n) as u8,
        y: (i / n) as u8,
    }
}

fn board_of(size: BoardSize, stones: &[Option<Color>]) -> Board {
    let mut board = Board::new(size);
    for (i, &stone) in stones.iter().enumerate() {
        board.set(point(size, i), stone);
    }
    board
}

/// Points where `target` has a `color` stone that `board` lacks: where that colour may have
/// played.
fn candidates(board: &Board, color: Color, target: &[Option<Color>]) -> Vec<Point> {
    let size = board.size();
    target
        .iter()
        .enumerate()
        .filter(|&(_, &stone)| stone == Some(color))
        .map(|(i, _)| point(size, i))
        .filter(|&p| board.get(p).is_none())
        .collect()
}

/// `moves` played from `board`, if all are legal.
fn played(board: &Board, moves: &[(Color, Move)]) -> Option<Board> {
    let mut board = board.clone();
    for &(color, mv) in moves {
        if board.play(color, mv, false).illegal.is_some() {
            return None;
        }
    }
    Some(board)
}

/// The one way `count` moves, starting with `color`, turn `board` into `target`; `None` when
/// there is no way or more than one.
fn explain(
    board: &Board,
    color: Color,
    target: &[Option<Color>],
    count: u32,
) -> Option<Vec<(Color, Move)>> {
    let other = color.opponent();
    let mut ways: Vec<Vec<(Color, Move)>> = Vec::new();
    // Passes are never inferred: a pass and a move look like a throw-in taken at once.
    let first: Vec<Move> = candidates(board, color, target)
        .into_iter()
        .map(Move::Play)
        .collect();
    for a in first {
        let one = [(color, a)];
        if count == 1 {
            if played(board, &one).is_some_and(|b| b.stones() == target) {
                ways.push(one.to_vec());
            }
            continue;
        }
        let Some(after) = played(board, &one) else {
            continue;
        };
        let second: Vec<Move> = candidates(&after, other, target)
            .into_iter()
            .map(Move::Play)
            .collect();
        for b in second {
            let two = [(color, a), (other, b)];
            if played(board, &two).is_some_and(|b| b.stones() == target) {
                ways.push(two.to_vec());
            }
        }
    }
    (ways.len() == 1).then(|| ways.remove(0))
}

/// Whose turn it is after a reading: the other colour than the marked last move.
fn turn_after(reading: &Reading) -> Option<Color> {
    let last = reading.last?;
    let n = usize::from(reading.size.get());
    let stone = reading.stones[usize::from(last.y) * n + usize::from(last.x)]?;
    Some(stone.opponent())
}

impl Tracker {
    pub fn new() -> Tracker {
        Tracker {
            seen: None,
            restored_at: None,
            held: None,
            game: None,
            out: Tracked {
                line: None,
                state: TrackState::Starting,
                room: None,
                number: None,
                title: String::new(),
            },
        }
    }

    /// The tracker's view now.
    pub fn tracked(&self) -> Tracked {
        self.out.clone()
    }

    /// Feeds one sample; returns the new view when it changed.
    pub fn push(&mut self, sample: Sample) -> Option<Tracked> {
        let before = self.out.clone();
        let parsed = title::parse(&sample.title);
        let number = match &parsed {
            Some(FoxTitle::Room { number, .. }) => *number,
            _ => None,
        };
        match (sample.window, sample.reading) {
            (WindowState::Gone, _) => {
                self.seen = None;
                self.out.state = TrackState::Gone;
            }
            (WindowState::Minimised, _) => {
                self.seen = None;
                self.restored_at = None;
                if !matches!(self.out.state, TrackState::NewGame { .. }) {
                    self.out.state = TrackState::Minimised {
                        waiting: self.waiting(number),
                    };
                }
            }
            (WindowState::Normal, Err(_)) => {
                self.seen = None;
                let restored = *self.restored_at.get_or_insert(sample.at_ms);
                let restoring = matches!(self.out.state, TrackState::Minimised { .. })
                    && sample.at_ms.saturating_sub(restored) < RESTORE_MS;
                if restoring {
                    self.out.state = TrackState::Minimised {
                        waiting: self.waiting(number),
                    };
                } else if self.game.is_some() {
                    self.out.state = TrackState::Unreadable;
                }
            }
            (WindowState::Normal, Ok(reading)) => {
                self.restored_at.get_or_insert(sample.at_ms);
                let agreed = self
                    .seen
                    .as_ref()
                    .is_some_and(|(t, r)| *t == sample.title && *r == reading);
                if agreed {
                    self.accept(parsed, &reading);
                } else {
                    self.seen = Some((sample.title.clone(), reading));
                }
            }
        }
        self.out.title = sample.title;
        self.publish();
        (self.out != before).then(|| self.out.clone())
    }

    /// How many moves the title counts past the line.
    fn waiting(&self, number: Option<u32>) -> u32 {
        match &self.game {
            Some(game) => number.map_or(0, |m| m.saturating_sub(game.number)),
            None => 0,
        }
    }

    fn publish(&mut self) {
        match &self.game {
            Some(game) => {
                self.out.line = Some(SourceLine {
                    start: game.start.clone(),
                    steps: game.steps.clone(),
                });
                self.out.room = Some(game.room.clone());
                self.out.number = Some(game.number);
            }
            None => {
                self.out.line = None;
                self.out.room = self.held.as_ref().map(|h| h.room.clone());
                self.out.number = self.held.as_ref().map(|h| h.number);
            }
        }
    }

    /// Acts on a sample that agreed with the one before (section 4's table).
    fn accept(&mut self, parsed: Option<FoxTitle>, reading: &Reading) {
        let Some(FoxTitle::Room {
            room,
            state,
            number,
            total,
            result,
        }) = parsed
        else {
            // A reviewed record or an unknown title is not a live game.
            return;
        };
        // The owner looks back at an earlier move, or Fox shows a variation.
        if total.is_some() || reading.marked.len() > 1 {
            return;
        }
        // Another game stays another game until the owner opens it or stops.
        if matches!(self.out.state, TrackState::NewGame { .. }) {
            return;
        }
        let Some(game) = &mut self.game else {
            self.begin(room, number, reading);
            return;
        };
        let stones = reading.stones.iter().flatten().count();
        let restarted = number.is_some_and(|m| m < 3) && stones <= 2 && game.number > 3;
        // A lower number on a board the line never passed through: the game restarted.
        let earlier = number.is_some_and(|m| m < game.number)
            && reading.stones != game.board.stones()
            && !game.history.contains(&reading.stones);
        if room != game.room || reading.size != game.start.size || restarted || earlier {
            self.out.state = TrackState::NewGame { room };
            return;
        }
        if !Self::advance(game, number, reading) {
            self.out.state = TrackState::NewGame { room };
            return;
        }
        self.out.state = match state {
            GameState::Over => TrackState::Over { result },
            _ => TrackState::Following,
        };
    }

    /// Starts the line, or holds the position until its turn is known.
    fn begin(&mut self, room: String, number: Option<u32>, reading: &Reading) {
        let Some(number) = number else {
            return;
        };
        if let Some(held) = self.held.take() {
            // The held position's turn: the colour of the one stone that came next.
            if held.room == room && number == held.number + 1 {
                let board = board_of(held.reading.size, &held.reading.stones);
                for color in [Color::Black, Color::White] {
                    if explain(&board, color, &reading.stones, 1).is_some() {
                        let mut game = Self::followed(held, color);
                        let _ = Self::advance(&mut game, Some(number), reading);
                        self.game = Some(game);
                        self.out.state = TrackState::Following;
                        return;
                    }
                }
            }
        }
        let all_black = reading.stones.iter().flatten().all(|&c| c == Color::Black);
        let turn = turn_after(reading).or(match (number, all_black) {
            (0, true) if reading.stones.iter().any(Option::is_some) => Some(Color::White),
            (0, _) => Some(Color::Black),
            _ => None,
        });
        let held = Held {
            room,
            number,
            reading: reading.clone(),
        };
        match turn {
            Some(turn) => {
                self.game = Some(Self::followed(held, turn));
                self.out.state = TrackState::Following;
            }
            None => {
                self.held = Some(held);
                self.out.state = TrackState::Holding;
            }
        }
    }

    fn followed(held: Held, to_play: Color) -> Followed {
        let size = held.reading.size;
        let setup = held
            .reading
            .stones
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.map(|c| (c, point(size, i))))
            .collect();
        Followed {
            room: held.room,
            start: SourceStart {
                size,
                setup,
                to_play: Some(to_play),
            },
            steps: Vec::new(),
            board: board_of(size, &held.reading.stones),
            to_play,
            number: held.number,
            history: vec![held.reading.stones.clone()],
        }
    }

    /// Adds what an accepted reading proves past the line. Returns false when the board cannot
    /// continue the line at all: another game.
    fn advance(game: &mut Followed, number: Option<u32>, reading: &Reading) -> bool {
        if reading.stones == game.board.stones() {
            // Nothing new on the board: a title ahead of its stone waits.
            return true;
        }
        let Some(m) = number else {
            // No number: only a single move that fits.
            if let Some(moves) = explain(&game.board, game.to_play, &reading.stones, 1) {
                Self::play(game, &moves);
                game.number += 1;
            }
            return true;
        };
        if m <= game.number {
            // An earlier move, or a stone ahead of its title.
            return true;
        }
        let gap = m - game.number;
        if gap <= 2 {
            if let Some(moves) = explain(&game.board, game.to_play, &reading.stones, gap) {
                Self::play(game, &moves);
                game.number = m;
                return true;
            }
            // One move of the colour to play: the title may lead its stone, or the count may lag
            // the board by one. Take the move; the rest comes with the next sample.
            if gap == 2
                && let Some(moves) = explain(&game.board, game.to_play, &reading.stones, 1)
            {
                Self::play(game, &moves);
                game.number = m - 1;
                return true;
            }
        }
        // A position: but not one that loses most of the stones, which no stretch of play does.
        let before: Vec<Option<Color>> = game.board.stones();
        let had = before.iter().flatten().count();
        let lost = before
            .iter()
            .zip(&reading.stones)
            .filter(|(old, new)| old.is_some() && old != new)
            .count();
        if had >= 6 && lost * 2 > had {
            return false;
        }
        let to_play = turn_after(reading).unwrap_or(if gap.is_multiple_of(2) {
            game.to_play
        } else {
            game.to_play.opponent()
        });
        game.board = board_of(reading.size, &reading.stones);
        game.steps.push(Step::Position {
            stones: reading.stones.clone(),
            to_play,
        });
        game.history.push(reading.stones.clone());
        game.to_play = to_play;
        game.number = m;
        true
    }

    fn play(game: &mut Followed, moves: &[(Color, Move)]) {
        for &(color, mv) in moves {
            game.board.play(color, mv, false);
            game.steps.push(Step::Play(color, mv));
            game.history.push(game.board.stones());
            game.to_play = color.opponent();
        }
    }
}

#[cfg(test)]
mod tests {
    use aji_core::game::{Board, SourceLine, Step};
    use aji_core::{BoardSize, Color, Move, Point};

    use super::*;
    use crate::read::Reading;
    use crate::recording::WindowState;

    const N: BoardSize = BoardSize::NINETEEN;

    fn pt(s: &str) -> Point {
        let b = s.as_bytes();
        Point {
            x: b[0] - b'a',
            y: b[1] - b'a',
        }
    }

    fn title(n: u32) -> String {
        format!("> [高级房1] > 45851号对弈房 观战中[第{n}手] - 升降级")
    }

    fn reading(board: &Board, last: Option<Point>) -> Reading {
        Reading {
            size: N,
            stones: board.stones(),
            marked: last.into_iter().collect(),
            last,
        }
    }

    fn sample(title: &str, board: &Board, last: Option<Point>) -> Sample {
        Sample {
            at_ms: 0,
            window: WindowState::Normal,
            title: title.to_owned(),
            reading: Ok(reading(board, last)),
        }
    }

    /// A game played on a board, shown to a tracker.
    struct Game {
        board: Board,
        number: u32,
        last: Option<Point>,
        to_play: Color,
    }

    impl Game {
        /// The position after `moves`, played from the empty board.
        fn new(moves: &[&str]) -> Game {
            let mut game = Game {
                board: Board::new(N),
                number: 0,
                last: None,
                to_play: Color::Black,
            };
            for &m in moves {
                game.play(m);
            }
            game
        }

        fn play(&mut self, at: &str) {
            let mv = if at.is_empty() {
                Move::Pass
            } else {
                Move::Play(pt(at))
            };
            let result = self.board.play(self.to_play, mv, false);
            assert!(result.illegal.is_none(), "{at} is legal");
            self.number += 1;
            self.last = match mv {
                Move::Play(p) => Some(p),
                Move::Pass => None,
            };
            self.to_play = self.to_play.opponent();
        }

        /// Shows the game twice, so the tracker accepts it.
        fn show(&self, tracker: &mut Tracker) -> Option<Tracked> {
            let s = sample(&title(self.number), &self.board, self.last);
            let first = tracker.push(s);
            let s = sample(&title(self.number), &self.board, self.last);
            tracker.push(s).or(first)
        }
    }

    fn plays(line: &SourceLine) -> Vec<Move> {
        line.steps
            .iter()
            .map(|step| match step {
                Step::Play(_, mv) => *mv,
                Step::Position { .. } => panic!("a move, not a position"),
            })
            .collect()
    }

    fn line(tracker: &Tracker) -> SourceLine {
        tracker.tracked().line.clone().expect("a line")
    }

    const OPENING: [&str; 4] = ["pd", "dp", "pp", "dd"];

    #[test]
    fn one_new_move_is_added_after_two_equal_samples() {
        let mut tracker = Tracker::new();
        let mut game = Game::new(&OPENING);
        game.show(&mut tracker);
        assert_eq!(tracker.tracked().state, TrackState::Following);
        assert!(plays(&line(&tracker)).is_empty());
        game.play("fc");
        let once = sample(&title(5), &game.board, game.last);
        tracker.push(once);
        assert!(
            plays(&line(&tracker)).is_empty(),
            "one sample is not enough"
        );
        game.show(&mut tracker);
        assert_eq!(plays(&line(&tracker)), [Move::Play(pt("fc"))]);
        assert_eq!(
            line(&tracker).steps[0],
            Step::Play(Color::Black, Move::Play(pt("fc")))
        );
    }

    #[test]
    fn a_title_ahead_of_its_stone_waits() {
        let mut tracker = Tracker::new();
        let mut game = Game::new(&OPENING);
        game.show(&mut tracker);
        let before = game.board.clone();
        game.play("fc");
        // The title says 5 while the board still shows move 4, twice.
        for _ in 0..2 {
            tracker.push(sample(&title(5), &before, Some(pt("dd"))));
        }
        assert!(plays(&line(&tracker)).is_empty());
        game.show(&mut tracker);
        assert_eq!(plays(&line(&tracker)), [Move::Play(pt("fc"))]);
    }

    #[test]
    fn a_stone_ahead_of_its_title_waits() {
        let mut tracker = Tracker::new();
        let mut game = Game::new(&OPENING);
        game.show(&mut tracker);
        game.play("fc");
        for _ in 0..2 {
            tracker.push(sample(&title(4), &game.board, game.last));
        }
        assert!(plays(&line(&tracker)).is_empty());
        game.show(&mut tracker);
        assert_eq!(plays(&line(&tracker)), [Move::Play(pt("fc"))]);
    }

    #[test]
    fn two_moves_between_samples_are_added_in_turn_order() {
        let mut tracker = Tracker::new();
        let mut game = Game::new(&OPENING);
        game.show(&mut tracker);
        game.play("fc");
        game.play("cf");
        game.show(&mut tracker);
        assert_eq!(
            line(&tracker).steps,
            [
                Step::Play(Color::Black, Move::Play(pt("fc"))),
                Step::Play(Color::White, Move::Play(pt("cf")))
            ]
        );
    }

    #[test]
    fn a_pass_is_never_inferred() {
        // A pass then a move shows one stone of the colour not to move: Aji cannot tell it from
        // a throw-in taken at once, so it is a position.
        let mut tracker = Tracker::new();
        let mut game = Game::new(&OPENING);
        game.show(&mut tracker);
        game.play("");
        game.play("cf");
        game.show(&mut tracker);
        let line = line(&tracker);
        assert_eq!(line.steps.len(), 1);
        assert!(matches!(line.steps[0], Step::Position { .. }));
    }

    #[test]
    fn a_stone_leading_its_title_at_the_start_invents_no_pass() {
        let mut tracker = Tracker::new();
        let mut game = Game::new(&OPENING);
        // Move 4's stone shows under move 3's title when the sync starts.
        for _ in 0..2 {
            tracker.push(sample(&title(3), &game.board, game.last));
        }
        game.play("fc");
        game.show(&mut tracker);
        game.play("cf");
        game.show(&mut tracker);
        assert_eq!(
            line(&tracker).steps,
            [
                Step::Play(Color::Black, Move::Play(pt("fc"))),
                Step::Play(Color::White, Move::Play(pt("cf")))
            ]
        );
    }

    #[test]
    fn a_stone_leading_its_title_after_a_missed_move_invents_no_pass() {
        let mut tracker = Tracker::new();
        let mut game = Game::new(&OPENING);
        game.show(&mut tracker);
        game.play("fc");
        // Move 5 is never seen steadily; move 6's title then leads its stone.
        let after_five = game.board.clone();
        for _ in 0..2 {
            tracker.push(sample(&title(6), &after_five, Some(pt("fc"))));
        }
        game.play("cf");
        game.show(&mut tracker);
        let line = line(&tracker);
        assert!(
            line.steps
                .iter()
                .all(|s| !matches!(s, Step::Play(_, Move::Pass))),
            "{:?}",
            line.steps
        );
        assert!(
            line.steps
                .contains(&Step::Play(Color::Black, Move::Play(pt("fc"))))
        );
    }

    const OTHER: [&str; 7] = ["qd", "dc", "pq", "cp", "oc", "eq", "qj"];

    #[test]
    fn a_new_game_in_the_same_room_stays_a_new_game() {
        let mut tracker = Tracker::new();
        let mut game = Game::new(&OPENING);
        game.play("fc");
        game.play("cf");
        game.show(&mut tracker);
        let mut other = Game::new(&[]);
        for m in OTHER {
            other.play(m);
            other.show(&mut tracker);
            assert!(
                matches!(tracker.tracked().state, TrackState::NewGame { .. }),
                "after {} moves: {:?}",
                other.number,
                tracker.tracked().state
            );
        }
        assert!(line(&tracker).steps.is_empty());
    }

    #[test]
    fn a_game_restarted_while_hidden_is_a_new_game() {
        let mut tracker = Tracker::new();
        let mut game = Game::new(&OPENING);
        game.play("fc");
        game.play("cf");
        game.show(&mut tracker);
        let other = Game::new(&OTHER[..5]);
        other.show(&mut tracker);
        assert!(matches!(
            tracker.tracked().state,
            TrackState::NewGame { .. }
        ));
        assert!(line(&tracker).steps.is_empty());
    }

    #[test]
    fn a_take_back_in_the_owners_game_is_not_a_new_game() {
        let mut tracker = Tracker::new();
        let mut game = Game::new(&OPENING);
        game.show(&mut tracker);
        game.play("fc");
        game.show(&mut tracker);
        Game::new(&OPENING).show(&mut tracker);
        assert_eq!(tracker.tracked().state, TrackState::Following);
        assert_eq!(line(&tracker).steps.len(), 1);
    }

    #[test]
    fn a_capture_is_explained() {
        let mut tracker = Tracker::new();
        // White's stone at bb is in atari; Black takes it at cb.
        let mut game = Game::new(&["ab", "bb", "ba", "pp", "bc", "pq"]);
        game.show(&mut tracker);
        game.play("cb");
        assert_eq!(game.board.get(pt("bb")), None);
        game.show(&mut tracker);
        assert_eq!(plays(&line(&tracker)), [Move::Play(pt("cb"))]);
    }

    #[test]
    fn ko_is_explained() {
        let mut tracker = Tracker::new();
        // Black takes the ko at cb; White retakes at bb after an exchange elsewhere.
        let mut game = Game::new(&["ba", "ca", "ab", "bb", "bc", "db", "pp", "cc"]);
        game.show(&mut tracker);
        game.play("cb");
        assert_eq!(game.board.get(pt("bb")), None);
        game.show(&mut tracker);
        game.play("qq");
        game.play("qp");
        game.show(&mut tracker);
        game.play("bb");
        assert_eq!(game.board.get(pt("cb")), None);
        game.show(&mut tracker);
        let moves = plays(&line(&tracker));
        assert_eq!(moves.len(), 4);
        assert_eq!(moves[3], Move::Play(pt("bb")));
    }

    #[test]
    fn an_unexplained_jump_is_one_position() {
        let mut tracker = Tracker::new();
        let mut game = Game::new(&OPENING);
        game.show(&mut tracker);
        for m in ["fc", "cf", "qj", "jq", "jd"] {
            game.play(m);
        }
        game.show(&mut tracker);
        let line = line(&tracker);
        assert_eq!(line.steps.len(), 1);
        let Step::Position { stones, to_play } = &line.steps[0] else {
            panic!("a position");
        };
        assert_eq!(*stones, game.board.stones());
        assert_eq!(*to_play, Color::White);
        game.play("dj");
        game.show(&mut tracker);
        assert_eq!(tracker.tracked().line.unwrap().steps.len(), 2);
    }

    #[test]
    fn looking_back_adds_nothing() {
        let mut tracker = Tracker::new();
        let early = Game::new(&OPENING[..2]);
        let mut game = Game::new(&OPENING);
        game.show(&mut tracker);
        // Fox shows move 2 with the game's length.
        for _ in 0..2 {
            let back = "> [高级房1] > 45851号对弈房 观战中[第2手] - 升降级 - [总4手]";
            tracker.push(sample(back, &early.board, early.last));
        }
        assert!(plays(&line(&tracker)).is_empty());
        game.play("fc");
        game.show(&mut tracker);
        assert_eq!(plays(&line(&tracker)), [Move::Play(pt("fc"))]);
    }

    #[test]
    fn a_variation_in_fox_adds_nothing() {
        let mut tracker = Tracker::new();
        let game = Game::new(&OPENING);
        game.show(&mut tracker);
        let mut shown = game.board.clone();
        shown.play(Color::Black, Move::Play(pt("qq")), false);
        shown.play(Color::White, Move::Play(pt("qp")), false);
        let mut s = sample(&title(5), &shown, None);
        if let Ok(r) = &mut s.reading {
            r.marked = vec![pt("qq"), pt("qp")];
        }
        tracker.push(s.clone());
        tracker.push(s);
        assert!(plays(&line(&tracker)).is_empty());
    }

    #[test]
    fn a_hidden_board_with_a_rising_number_adds_nothing() {
        let mut tracker = Tracker::new();
        let mut game = Game::new(&OPENING);
        game.show(&mut tracker);
        for n in 5..8 {
            for _ in 0..2 {
                tracker.push(Sample {
                    at_ms: 0,
                    window: WindowState::Normal,
                    title: title(n),
                    reading: Err("a doubtful point".into()),
                });
            }
        }
        assert_eq!(tracker.tracked().state, TrackState::Unreadable);
        assert!(plays(&line(&tracker)).is_empty());
        game.play("fc");
        game.show(&mut tracker);
        assert_eq!(tracker.tracked().state, TrackState::Following);
        assert_eq!(plays(&line(&tracker)), [Move::Play(pt("fc"))]);
    }

    #[test]
    fn minimised_counts_waiting_moves() {
        let mut tracker = Tracker::new();
        let game = Game::new(&OPENING);
        game.show(&mut tracker);
        tracker.push(Sample {
            at_ms: 0,
            window: WindowState::Minimised,
            title: title(7),
            reading: Err("no picture".into()),
        });
        assert_eq!(
            tracker.tracked().state,
            TrackState::Minimised { waiting: 3 }
        );
    }

    #[test]
    fn a_window_still_restoring_stays_minimised() {
        let mut tracker = Tracker::new();
        let game = Game::new(&OPENING);
        game.show(&mut tracker);
        let at = |at_ms, window, reading: Result<Reading, String>| Sample {
            at_ms,
            window,
            title: title(7),
            reading,
        };
        tracker.push(at(10_000, WindowState::Minimised, Err("no picture".into())));
        // The first pictures after a restore can catch the window still opening.
        tracker.push(at(
            10_200,
            WindowState::Normal,
            Err("a doubtful point".into()),
        ));
        tracker.push(at(
            11_000,
            WindowState::Normal,
            Err("a doubtful point".into()),
        ));
        assert_eq!(
            tracker.tracked().state,
            TrackState::Minimised { waiting: 3 }
        );
        // A board still unreadable once the window has had time to open is unreadable.
        tracker.push(at(
            12_400,
            WindowState::Normal,
            Err("a doubtful point".into()),
        ));
        assert_eq!(tracker.tracked().state, TrackState::Unreadable);
    }

    #[test]
    fn a_window_minimised_before_any_line_says_so() {
        let mut tracker = Tracker::new();
        let changed = tracker.push(Sample {
            at_ms: 0,
            window: WindowState::Minimised,
            title: title(7),
            reading: Err("no picture".into()),
        });
        assert_eq!(changed.unwrap().state, TrackState::Minimised { waiting: 0 });
    }

    #[test]
    fn another_room_is_a_new_game() {
        let mut tracker = Tracker::new();
        let game = Game::new(&OPENING);
        game.show(&mut tracker);
        let other = Game::new(&["qd"]);
        for _ in 0..2 {
            let t = "> [高级房1] > 99999号对弈房 观战中[第1手] - 升降级";
            tracker.push(sample(t, &other.board, other.last));
        }
        assert_eq!(
            tracker.tracked().state,
            TrackState::NewGame {
                room: "99999号".into()
            }
        );
        assert!(plays(&line(&tracker)).is_empty());
    }

    #[test]
    fn the_end_writes_the_result() {
        let mut tracker = Tracker::new();
        let mut game = Game::new(&OPENING);
        game.show(&mut tracker);
        game.play("fc");
        for _ in 0..2 {
            let t = "> [高级房1] > 45851号对弈房 对局结束 (白 中盘胜) - 升降级 - [第5手]";
            tracker.push(sample(t, &game.board, game.last));
        }
        assert_eq!(plays(&line(&tracker)), [Move::Play(pt("fc"))]);
        assert_eq!(
            tracker.tracked().state,
            TrackState::Over {
                result: Some("白 中盘胜".into())
            }
        );
    }

    #[test]
    fn the_turn_comes_from_the_mark() {
        let mut tracker = Tracker::new();
        Game::new(&OPENING[..3]).show(&mut tracker);
        assert_eq!(line(&tracker).start.to_play, Some(Color::White));
    }

    #[test]
    fn from_a_handicap_start() {
        let mut tracker = Tracker::new();
        let mut board = Board::new(N);
        board.set(pt("dp"), Some(Color::Black));
        board.set(pt("pd"), Some(Color::Black));
        for _ in 0..2 {
            tracker.push(sample(&title(0), &board, None));
        }
        assert_eq!(line(&tracker).start.to_play, Some(Color::White));
        assert_eq!(line(&tracker).start.setup.len(), 2);
    }

    #[test]
    fn waits_for_the_first_move_without_a_mark() {
        let mut tracker = Tracker::new();
        let mut game = Game::new(&OPENING);
        for _ in 0..2 {
            tracker.push(sample(&title(4), &game.board, None));
        }
        assert_eq!(tracker.tracked().state, TrackState::Holding);
        assert!(tracker.tracked().line.is_none());
        game.play("fc");
        game.show(&mut tracker);
        let line = line(&tracker);
        assert_eq!(line.start.to_play, Some(Color::Black));
        assert_eq!(line.start.setup.len(), 4);
        assert_eq!(plays(&line), [Move::Play(pt("fc"))]);
    }

    /// A small random generator, so the test needs no dependency.
    struct Random(u64);

    impl Random {
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % n
        }
    }

    #[test]
    fn a_random_game_with_dropped_samples_tracks_every_move() {
        for seed in 1..=50u64 {
            let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            // A random legal game of 120 moves, every position kept.
            let mut game = Game::new(&[]);
            let mut positions = vec![(game.board.clone(), game.last, 0)];
            let mut moves = Vec::new();
            while moves.len() < 120 {
                let p = Point {
                    x: random.below(19) as u8,
                    y: random.below(19) as u8,
                };
                let mut next = game.board.clone();
                if next
                    .play(game.to_play, Move::Play(p), false)
                    .illegal
                    .is_some()
                {
                    continue;
                }
                moves.push((game.to_play, Move::Play(p)));
                game.board = next;
                game.number += 1;
                game.last = Some(p);
                game.to_play = game.to_play.opponent();
                positions.push((game.board.clone(), game.last, game.number));
            }
            let mut tracker = Tracker::new();
            // The first position is shown steadily so the sync starts at move 0.
            for _ in 0..2 {
                tracker.push(sample(&title(0), &positions[0].0, None));
            }
            for (board, last, number) in &positions[1..] {
                // Now and then the stone leads its title for two samples, as in the recordings.
                if random.below(4) == 0 {
                    for _ in 0..2 {
                        tracker.push(sample(&title(number - 1), board, *last));
                    }
                }
                let shown = 1 + random.below(4);
                for i in 0..shown {
                    if random.below(5) == 0 {
                        continue;
                    }
                    // Now and then the title leads the stone by one sample.
                    let title = if i == 0 && random.below(3) == 0 {
                        title(number + 1)
                    } else {
                        title(*number)
                    };
                    tracker.push(sample(&title, board, *last));
                }
            }
            let (board, last, number) = positions.last().unwrap();
            for _ in 0..2 {
                tracker.push(sample(&title(*number), board, *last));
            }
            // Walk the line: every move is the game's, every position one of the game's later
            // positions, and the end is the game's end.
            let line = line(&tracker);
            let mut at = 0usize;
            for step in &line.steps {
                match step {
                    Step::Play(color, mv) => {
                        assert_eq!(moves[at], (*color, *mv), "seed {seed}, move {}", at + 1);
                        at += 1;
                    }
                    Step::Position { stones, .. } => {
                        let k = (at + 1..positions.len())
                            .find(|&k| positions[k].0.stones() == *stones)
                            .unwrap_or_else(|| panic!("seed {seed}: a position not in the game"));
                        at = k;
                    }
                }
            }
            assert_eq!(at, moves.len(), "seed {seed}");
        }
    }
}
