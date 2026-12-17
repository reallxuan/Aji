//! Moves that come from a source the session follows (a live broadcast, or a board read from
//! another client's window): merging the source's line into the game without touching the undo
//! history (live-follow design, section 2).

use std::collections::{HashMap, HashSet};

use aji_core::game::{LineDiff, NodeId, Op, SourceLine, SourceStart, Step, compare};
use aji_core::sgf::SgfProp;

use aji_core::game::Edit;

use super::{GameSession, Refusal};

/// The properties that hold a source step: its move, or the position it sets.
const PLAYED: &[&str] = &["B", "W", "AB", "AW", "AE", "PL"];

/// What the session knows of the moves a source gave it.
#[derive(Debug, Default)]
pub(super) struct SourceMoves {
    /// The source's line, root excluded, in order along first children.
    pub(super) nodes: Vec<NodeId>,
    /// For every node that was ever a source move: the newest history entry's id when it first
    /// became one. Never shrinks, so undo can tell entries that predate it (design section 3).
    pub(super) since: HashMap<NodeId, u64>,
    /// The first node of each branch the source corrected or took back.
    pub(super) corrected: HashSet<NodeId>,
    /// Where the source's game starts; `None` for a game that was never followed.
    pub(super) start: Option<SourceStart>,
    /// Whether the follow is running, so source moves resist edits.
    pub(super) following: bool,
    /// Source moves that arrived while the owner was away from the source tip.
    pub(super) unseen: u32,
    /// The result the source wrote on the root, with the newest history id at that time.
    pub(super) result: Option<(SgfProp, u64)>,
    /// A source whose game cannot be fetched again (Fox): its moves make the game unsaved.
    pub(super) unsaved_on_merge: bool,
    /// Source moves arrived since the last save, for such a source.
    pub(super) unsaved: bool,
}

/// What a merge did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Merged {
    pub diff: LineDiff,
    /// Source moves placed on the main line.
    pub added: u32,
}

impl GameSession {
    /// Makes the opened game's main line the source's line. Called right after a followed
    /// record is installed.
    pub fn begin_source(&mut self) {
        self.begin_source_with(false);
    }

    /// As `begin_source`; with `unsaved_on_merge`, every merge that adds a step makes the game
    /// unsaved (board sync design, section 5).
    pub fn begin_source_with(&mut self, unsaved_on_merge: bool) {
        self.source_moves.unsaved_on_merge = unsaved_on_merge;
        let line = SourceLine::of_game(&self.game);
        let since = self.history.newest_id();
        let nodes: Vec<NodeId> = self.game.main_line()[1..]
            .iter()
            .copied()
            .filter(|&id| self.game.step_at(id).is_some())
            .collect();
        let source = &mut self.source_moves;
        for &node in &nodes {
            source.since.entry(node).or_insert(since);
        }
        source.nodes = nodes;
        source.start = Some(line.start);
        source.following = true;
        source.unseen = 0;
        self.tree_revision += 1;
        self.revision += 1;
    }

    /// The follow stopped: source moves can be edited again. Their marks stay.
    pub fn end_source(&mut self) {
        if self.source_moves.following {
            self.source_moves.following = false;
            self.revision += 1;
        }
    }

    pub fn is_following(&self) -> bool {
        self.source_moves.following
    }

    /// The last source move, or the root while the source has none; `None` when not sourced.
    pub fn source_tip(&self) -> Option<NodeId> {
        let source = &self.source_moves;
        source.start.as_ref()?;
        Some(source.nodes.last().copied().unwrap_or(self.game.root()))
    }

    pub fn source_len(&self) -> u32 {
        self.source_moves.nodes.len() as u32
    }

    pub fn unseen(&self) -> u32 {
        self.source_moves.unseen
    }

    pub(super) fn is_corrected(&self, node: NodeId) -> bool {
        self.source_moves.corrected.contains(&node)
    }

    /// Merges a source's whole line into the game, outside the undo history.
    pub fn merge(&mut self, line: &SourceLine) -> Merged {
        let Some(start) = &self.source_moves.start else {
            return Merged {
                diff: LineDiff::Restart,
                added: 0,
            };
        };
        let had: Vec<Step> = self
            .source_moves
            .nodes
            .iter()
            .filter_map(|&id| self.game.step_at(id))
            .collect();
        let diff = compare(start, &had, line);
        let keep = match diff {
            LineDiff::Same | LineDiff::Restart => return Merged { diff, added: 0 },
            LineDiff::Append { from } => from,
            LineDiff::Correct { at } => at,
            LineDiff::TakeBack { to } => to,
        };
        let at_tip = self.tryout.is_none() && Some(self.current) == self.source_tip();
        if keep < self.source_moves.nodes.len() {
            let dropped = self.source_moves.nodes.split_off(keep);
            self.source_moves.corrected.insert(dropped[0]);
        }
        let mut parent = self.source_tip().expect("a sourced game");
        let mut added = 0;
        for step in &line.steps[keep..] {
            parent = self.place(parent, step);
            self.source_moves.nodes.push(parent);
            added += 1;
        }
        if at_tip {
            self.current = parent;
            self.tip = parent;
            self.source_moves.unseen = 0;
        } else {
            self.source_moves.unseen += added;
        }
        if added > 0 && self.source_moves.unsaved_on_merge {
            self.source_moves.unsaved = true;
        }
        self.keep_cursor_on_line();
        self.refresh_line(false);
        self.tree_revision += 1;
        self.revision += 1;
        self.trim();
        Merged { diff, added }
    }

    /// Puts one source step first among `parent`'s children, taking over the owner's own node
    /// for the same move if there is one. A position is always a node of its own.
    fn place(&mut self, parent: NodeId, step: &Step) -> NodeId {
        let existing = match *step {
            Step::Play(color, mv) => self.game.children(parent).iter().copied().find(|&c| {
                !self.game.is_tryout(c) && self.game.recorded_move(c) == Ok(Some((color, mv)))
            }),
            Step::Position { .. } => None,
        };
        let node = match existing {
            Some(node) => {
                self.source_moves.corrected.remove(&node);
                self.put_first(node);
                node
            }
            None => {
                let node = match step {
                    Step::Play(color, mv) => self.game.alloc_move(*color, *mv),
                    Step::Position { stones, to_play } => {
                        self.game.alloc_position(parent, stones, *to_play)
                    }
                };
                self.game.apply_op(&Op::Attach {
                    node,
                    parent,
                    index: 0,
                });
                node
            }
        };
        let since = self.history.newest_id();
        self.source_moves.since.entry(node).or_insert(since);
        node
    }

    /// Moves `node` to the first place among its siblings, outside the undo history.
    pub(super) fn put_first(&mut self, node: NodeId) {
        let Some(parent) = self.game.parent(node) else {
            return;
        };
        let mut children = self.game.children(parent).to_vec();
        if children.first() == Some(&node) {
            return;
        }
        children.retain(|&c| c != node);
        children.insert(0, node);
        self.game.apply_op(&Op::Reorder { parent, children });
    }

    /// Writes the source's result on the root, outside the undo history.
    pub fn write_result(&mut self, result: &str) {
        let root = self.game.root();
        let prop = SgfProp {
            id: "RE".into(),
            values: vec![result.to_owned()],
        };
        let mut props = self.game.sgf(root).props.clone();
        props.retain(|p| p.id != "RE");
        props.push(prop.clone());
        self.game.apply_op(&Op::SetProps { node: root, props });
        self.source_moves.result = Some((prop, self.history.newest_id()));
        self.revision += 1;
    }

    /// Replays one history entry's operations around the source's moves (design section 3):
    /// an entry recorded before a node became a source move neither detaches nor re-attaches
    /// it, the source moves it predates go back to first place, and a result the source wrote
    /// after it stays on the root. Returns whether the tree changed beyond the entry's own ops.
    pub(super) fn replay(&mut self, ops: &[Op], entry: u64) -> bool {
        let predates = |since: &HashMap<NodeId, u64>, node: NodeId| {
            since.get(&node).is_some_and(|&at| entry <= at)
        };
        let root = self.game.root();
        let mut root_props = false;
        let mut adapted = false;
        for op in ops {
            let mut op = op.clone();
            match op {
                Op::Attach { node, .. } | Op::Detach { node }
                    if predates(&self.source_moves.since, node) =>
                {
                    adapted = true;
                    continue;
                }
                // An op skipped before this one can leave fewer children than the entry saw.
                Op::Attach {
                    parent,
                    ref mut index,
                    ..
                } => *index = (*index).min(self.game.children(parent).len()),
                // A source move never turns back into a try-out move.
                Op::SetTryout { node, on: true }
                    if self.source_moves.nodes.contains(&node)
                        && predates(&self.source_moves.since, node) =>
                {
                    adapted = true;
                    continue;
                }
                // Nor does it lose the move the source played: its comment and marks may change.
                Op::SetProps {
                    node,
                    ref mut props,
                } if self.source_moves.nodes.contains(&node)
                    && predates(&self.source_moves.since, node) =>
                {
                    let played: Vec<SgfProp> = self
                        .game
                        .sgf(node)
                        .props
                        .iter()
                        .filter(|p| PLAYED.contains(&p.id.as_str()))
                        .cloned()
                        .collect();
                    props.retain(|p| !PLAYED.contains(&p.id.as_str()));
                    props.splice(0..0, played);
                    adapted = true;
                }
                Op::SetProps { node, .. } if node == root => root_props = true,
                _ => {}
            }
            self.game.apply_op(&op);
        }
        for node in self.source_moves.nodes.clone() {
            if predates(&self.source_moves.since, node) {
                let first = self
                    .game
                    .parent(node)
                    .and_then(|p| self.game.children(p).first().copied());
                if first != Some(node) {
                    self.put_first(node);
                    adapted = true;
                }
            }
        }
        if root_props
            && let Some((prop, at)) = self.source_moves.result.clone()
            && entry <= at
            && self.game.sgf(root).get("RE") != Some(&prop)
        {
            let mut props = self.game.sgf(root).props.clone();
            props.retain(|p| p.id != "RE");
            props.push(prop);
            self.game.apply_op(&Op::SetProps { node: root, props });
            adapted = true;
        }
        adapted
    }

    /// Refuses, while following, an edit that would change the source's line (L8).
    pub(super) fn check_source(&self, edit: &Edit) -> Result<(), Refusal> {
        let Some(tip) = self.source_tip().filter(|_| self.source_moves.following) else {
            return Ok(());
        };
        let line: HashSet<NodeId> = self.game.path_to(tip).into_iter().collect();
        let refused = match *edit {
            Edit::Delete { node } => line.contains(&node),
            Edit::InsertMove { at, .. }
            | Edit::SetupStone { at, .. }
            | Edit::MoveStone { at, .. }
            | Edit::SetToPlay { at, .. } => line.contains(&at),
            // Flattening makes a new root, wherever it is done.
            Edit::Flatten { .. } => true,
            Edit::MovePlay { node, .. } => line.contains(&node),
            Edit::Promote { node } => self.game.path_to(node).windows(2).any(|pair| {
                let first = self.game.children(pair[0]).first();
                first != Some(&pair[1]) && first.is_some_and(|f| line.contains(f))
            }),
            Edit::MoveUp { node } => self.game.parent(node).is_some_and(|parent| {
                let children = self.game.children(parent);
                children.get(1) == Some(&node) && line.contains(&children[0])
            }),
            _ => false,
        };
        if refused {
            Err(Refusal::SourceMove)
        } else {
            Ok(())
        }
    }

    /// A source move can take the first place past the tip, off the cursor's way: the tip
    /// moves to the cursor so the selected line still holds it.
    pub(super) fn keep_cursor_on_line(&mut self) {
        if !self.game.line_through(self.tip).contains(&self.current)
            && self.game.is_attached(self.current)
        {
            self.tip = self.current;
        }
    }

    /// The owner reached the source tip: nothing is unseen any more.
    pub(super) fn note_seen(&mut self) {
        if Some(self.current) == self.source_tip() {
            self.source_moves.unseen = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use aji_core::game::{LineDiff, SourceLine, Step};

    const L3: &str = "(;SZ[19];B[pd];W[dp];B[pp])";
    const L5: &str = "(;SZ[19];B[pd];W[dp];B[pp];W[dd];B[fc])";

    fn line(text: &str) -> SourceLine {
        let tree = parse_sgf(text).unwrap().games.into_iter().next().unwrap();
        SourceLine::from_sgf(&tree).unwrap()
    }

    /// A followed game, opened at its last move.
    fn followed(text: &str) -> GameSession {
        let mut s = GameSession::open("live.sgf", text.as_bytes(), AnalysisRules::Chinese).unwrap();
        s.open_at_end();
        s.begin_source();
        s
    }

    fn pt(s: &str) -> Point {
        let b = s.as_bytes();
        Point {
            x: b[0] - b'a',
            y: b[1] - b'a',
        }
    }

    fn play(s: &mut GameSession, at: &str) {
        assert!(
            s.edit(SessionEdit::Play {
                mv: Move::Play(pt(at))
            })
            .unwrap()
        );
    }

    fn go(s: &mut GameSession, node: NodeId) {
        s.navigate(NavTarget::Node(node as u32));
    }

    /// The node of move `n` on the main line.
    fn main(s: &GameSession, n: usize) -> NodeId {
        s.game.main_line()[n]
    }

    fn flags(s: &GameSession, node: NodeId) -> u8 {
        s.tree()
            .nodes
            .iter()
            .find(|t| t.id == node as u32)
            .unwrap()
            .flags
    }

    #[test]
    fn begin_source_takes_the_opened_main_line() {
        let s = followed("(;SZ[19];B[pd](;W[dp];B[pp])(;W[dd]))");
        assert_eq!(s.source_len(), 3);
        assert_eq!(s.source_tip(), Some(main(&s, 3)));
        let variation = s.game.children(main(&s, 1))[1];
        assert_eq!(flags(&s, variation) & TreeNode::SOURCE, 0);
        assert_ne!(flags(&s, main(&s, 2)) & TreeNode::SOURCE, 0);
    }

    #[test]
    fn appending_moves_the_cursor_that_stood_on_the_tip() {
        let mut s = followed(L3);
        let undo = s.history.can_undo();
        let merged = s.merge(&line(L5));
        assert_eq!(merged.diff, LineDiff::Append { from: 3 });
        assert_eq!(merged.added, 2);
        assert_eq!(s.current_node(), main(&s, 5));
        assert_eq!(s.source_tip(), Some(main(&s, 5)));
        assert_eq!(s.snapshot().unseen, 0);
        assert!(!s.changed());
        assert_eq!(s.history.can_undo(), undo);
    }

    #[test]
    fn appending_leaves_a_cursor_elsewhere_and_counts() {
        let mut s = followed("(;SZ[19];B[pd];W[dp])");
        let node = main(&s, 0);
        go(&mut s, node);
        s.merge(&line(L5));
        assert_eq!(s.current_node(), main(&s, 0));
        assert_eq!(s.snapshot().unseen, 3);
        assert_eq!(s.snapshot().source_tip, Some(main(&s, 5) as u32));
        let node = main(&s, 5);
        go(&mut s, node);
        assert_eq!(s.snapshot().unseen, 0);
    }

    #[test]
    fn a_source_move_goes_ahead_of_variations_and_try_out_nodes() {
        let mut s = followed(L3);
        let tip = main(&s, 3);
        play(&mut s, "qq");
        let variation = s.current_node();
        go(&mut s, tip);
        s.edit(SessionEdit::TryoutStart).unwrap();
        play(&mut s, "rr");
        let tryout = s.current_node();
        s.merge(&line("(;SZ[19];B[pd];W[dp];B[pp];W[dd])"));
        let children = s.game.children(tip).to_vec();
        assert_eq!(children.len(), 3);
        assert_eq!(children[1..], [variation, tryout]);
        assert_eq!(
            s.game.recorded_move(children[0]),
            Ok(Some((Color::White, Move::Play(pt("dd")))))
        );
        assert_eq!(s.tryout, Some(tip));
        assert_eq!(s.current_node(), tryout);
        assert_eq!(s.snapshot().unseen, 1);
    }

    #[test]
    fn an_owners_move_that_the_source_plays_is_adopted() {
        let mut s = followed(L3);
        let tip = main(&s, 3);
        play(&mut s, "qq");
        go(&mut s, tip);
        play(&mut s, "dd");
        let owners = s.current_node();
        go(&mut s, tip);
        assert_eq!(s.game.children(tip)[1], owners);
        let before = s.tree().nodes.len();
        s.merge(&line("(;SZ[19];B[pd];W[dp];B[pp];W[dd])"));
        assert_eq!(s.game.children(tip)[0], owners);
        assert_eq!(s.source_tip(), Some(owners));
        assert_eq!(s.tree().nodes.len(), before);
        assert_eq!(s.current_node(), owners);
    }

    #[test]
    fn a_correction_keeps_the_old_moves_as_a_marked_branch() {
        let mut s = followed(L5);
        let (third, fourth) = (main(&s, 3), main(&s, 4));
        go(&mut s, fourth);
        play(&mut s, "qq");
        let variation = s.current_node();
        let merged = s.merge(&line("(;SZ[19];B[pd];W[dp];B[pp];W[cc];B[ee])"));
        assert_eq!(merged.diff, LineDiff::Correct { at: 3 });
        assert_eq!(s.game.children(third)[1], fourth);
        assert_ne!(flags(&s, fourth) & TreeNode::CORRECTED, 0);
        assert_eq!(flags(&s, fourth) & TreeNode::SOURCE, 0);
        assert_eq!(s.game.parent(variation), Some(fourth));
        let moves: Vec<_> = s.game.main_line()[1..]
            .iter()
            .map(|&id| s.game.last_move(id).unwrap())
            .collect();
        let expected: Vec<_> = ["pd", "dp", "pp", "cc", "ee"]
            .into_iter()
            .map(|p| Move::Play(pt(p)))
            .collect();
        assert_eq!(moves, expected);
        assert_eq!(s.current_node(), variation);
        assert_eq!(s.snapshot().unseen, 2);
    }

    #[test]
    fn a_take_back_marks_the_moves_taken_back() {
        let mut s = followed(L5);
        let (third, fourth) = (main(&s, 3), main(&s, 4));
        let merged = s.merge(&line(L3));
        assert_eq!(merged.diff, LineDiff::TakeBack { to: 3 });
        assert_ne!(flags(&s, fourth) & TreeNode::CORRECTED, 0);
        assert_eq!(s.source_tip(), Some(third));
        assert_eq!(s.current_node(), third);
        s.merge(&line("(;SZ[19];B[pd];W[dp];B[pp];W[cc];B[ee])"));
        assert_eq!(s.current_node(), s.source_tip().unwrap());
        assert_eq!(s.snapshot().unseen, 0);
    }

    #[test]
    fn a_take_back_leaves_a_cursor_on_the_removed_moves() {
        let mut s = followed(L5);
        let fourth = main(&s, 4);
        go(&mut s, fourth);
        play(&mut s, "qq");
        let variation = s.current_node();
        s.merge(&line(L3));
        assert_eq!(s.current_node(), variation);
        assert!(s.game.is_attached(variation));
        s.merge(&line("(;SZ[19];B[pd];W[dp];B[pp];W[cc];B[ee])"));
        assert_eq!(s.current_node(), variation);
        assert_eq!(s.snapshot().unseen, 2);
    }

    #[test]
    fn a_correction_under_a_cursor_past_the_tip_keeps_the_cursor() {
        // Opening at the end leaves the tip at the root; stepping back keeps it there.
        let mut s = followed(L5);
        let fourth = main(&s, 4);
        s.navigate(NavTarget::Previous);
        assert_eq!(s.current_node(), fourth);
        assert_eq!(s.tip, s.game.root());
        s.merge(&line("(;SZ[19];B[pd];W[dp];B[pp];W[cc];B[ee])"));
        assert_eq!(s.current_node(), fourth);
        assert_eq!(s.snapshot().node, fourth as u32);
        assert!(s.current_line().contains(&fourth));
    }

    #[test]
    fn a_position_step_merges_as_one_node_after_the_tip() {
        let mut s = followed(L3);
        let tip = main(&s, 3);
        play(&mut s, "qq");
        let variation = s.current_node();
        let changed = s.changed();
        let merged = s.merge(&line("(;SZ[19];B[pd];W[dp];B[pp];AB[dd][qq]AW[ee]PL[W])"));
        assert_eq!(merged.diff, LineDiff::Append { from: 3 });
        let position = s.source_tip().unwrap();
        assert_eq!(s.game.children(tip), [position, variation]);
        assert_eq!(
            s.game.board_at(position).stones().iter().flatten().count(),
            6
        );
        assert_eq!(s.game.to_play(position), Color::White);
        assert_eq!(s.changed(), changed);
        let again = s.merge(&line(
            "(;SZ[19];B[pd];W[dp];B[pp];AB[dd][qq]AW[ee]PL[W];W[cc])",
        ));
        assert_eq!(again.diff, LineDiff::Append { from: 4 });
    }

    #[test]
    fn a_position_step_is_never_adopted() {
        let mut s = followed(L3);
        let tip = main(&s, 3);
        let incoming = line("(;SZ[19];B[pd];W[dp];B[pp];AB[dd][qq]PL[W])");
        let Some(Step::Position { stones, to_play }) = incoming.steps.last().cloned() else {
            panic!("a position");
        };
        let owners = s.game.alloc_position(tip, &stones, to_play);
        s.game.apply_op(&Op::Attach {
            node: owners,
            parent: tip,
            index: 0,
        });
        s.merge(&incoming);
        let tip_now = s.source_tip().unwrap();
        assert_ne!(tip_now, owners);
        assert_eq!(s.game.children(tip), [tip_now, owners]);
    }

    #[test]
    fn the_same_line_changes_no_revision() {
        let mut s = followed(L3);
        s.merge(&line(L5));
        let revisions = (s.revision(), s.tree_revision, s.line_revision);
        let merged = s.merge(&line(L5));
        assert_eq!(merged.diff, LineDiff::Same);
        assert_eq!((s.revision(), s.tree_revision, s.line_revision), revisions);
    }

    #[test]
    fn a_restart_leaves_the_game_alone() {
        let mut s = followed(L3);
        let revisions = (s.revision(), s.tree_revision, s.line_revision);
        assert_eq!(s.merge(&line("(;SZ[13];B[dd])")).diff, LineDiff::Restart);
        assert_eq!((s.revision(), s.tree_revision, s.line_revision), revisions);
        assert_eq!(s.source_len(), 3);
    }

    #[test]
    fn an_illegal_source_move_is_appended_as_given() {
        let mut s = followed(L3);
        s.merge(&line("(;SZ[19];B[pd];W[dp];B[pp];W[pd])"));
        let tip = s.source_tip().unwrap();
        assert!(s.game.illegal_nodes().contains(&tip));
        assert_ne!(flags(&s, tip) & TreeNode::ILLEGAL, 0);
        assert_ne!(flags(&s, tip) & TreeNode::SOURCE, 0);
    }

    #[test]
    fn the_result_goes_on_the_root_without_changing_changed() {
        let mut s = followed(L3);
        s.write_result("W+R");
        assert_eq!(s.game.sgf(s.game.root()).first("RE"), Some("W+R"));
        assert_eq!(s.snapshot().info.result.as_deref(), Some("W+R"));
        assert!(!s.changed());
    }

    fn undo_redo_undo(s: &mut GameSession) {
        assert!(s.undo());
        assert!(s.redo());
        assert!(s.undo());
    }

    #[test]
    fn undoing_an_owners_move_the_source_adopted_keeps_it() {
        let mut s = followed(L3);
        let tip = main(&s, 3);
        play(&mut s, "dd");
        let owners = s.current_node();
        s.merge(&line("(;SZ[19];B[pd];W[dp];B[pp];W[dd])"));
        assert_eq!(s.source_tip(), Some(owners));
        assert!(s.undo());
        assert!(s.game.is_attached(owners));
        assert_eq!(s.game.children(tip), [owners]);
        assert!(s.redo());
        assert_eq!(s.game.children(tip), [owners]);
        assert!(s.undo());
        assert_eq!(s.game.children(tip), [owners]);
    }

    #[test]
    fn undoing_an_owners_first_variation_keeps_the_source_move_first() {
        let mut s = followed(L3);
        let tip = main(&s, 3);
        play(&mut s, "qq");
        let variation = s.current_node();
        s.merge(&line("(;SZ[19];B[pd];W[dp];B[pp];W[dd])"));
        let source = s.source_tip().unwrap();
        assert_eq!(s.game.children(tip), [source, variation]);
        assert!(s.undo());
        assert_eq!(s.game.children(tip), [source]);
        assert!(s.redo());
        assert_eq!(s.game.children(tip), [source, variation]);
    }

    #[test]
    fn undoing_a_reorder_saved_before_a_source_move_joined_does_not_panic() {
        let mut s = followed(L3);
        let tip = main(&s, 3);
        play(&mut s, "qq");
        let a = s.current_node();
        go(&mut s, tip);
        play(&mut s, "rr");
        let b = s.current_node();
        go(&mut s, tip);
        assert!(s.edit(SessionEdit::MoveUp { node: b as u32 }).unwrap());
        assert_eq!(s.game.children(tip), [b, a]);
        s.merge(&line("(;SZ[19];B[pd];W[dp];B[pp];W[dd])"));
        let source = s.source_tip().unwrap();
        undo_redo_undo(&mut s);
        assert_eq!(s.game.children(tip), [source, a, b]);
    }

    #[test]
    fn undoing_a_deletion_of_the_first_child_keeps_the_source_move_first() {
        let mut s = followed(L3);
        let tip = main(&s, 3);
        play(&mut s, "qq");
        let variation = s.current_node();
        assert!(
            s.edit(SessionEdit::DeleteFrom {
                node: variation as u32
            })
            .unwrap()
        );
        s.merge(&line("(;SZ[19];B[pd];W[dp];B[pp];W[dd])"));
        let source = s.source_tip().unwrap();
        assert!(s.undo());
        assert_eq!(s.game.children(tip), [source, variation]);
        assert!(s.redo());
        assert_eq!(s.game.children(tip), [source]);
        assert!(s.undo());
        assert_eq!(s.game.children(tip), [source, variation]);
    }

    #[test]
    fn undoing_an_info_edit_keeps_the_sources_result() {
        let mut s = followed(L3);
        let edit = SessionEdit::SetInfo {
            field: InfoField::Black,
            value: Some("me".into()),
        };
        assert!(s.edit(edit).unwrap());
        s.write_result("W+R");
        assert!(s.undo());
        let root = s.game.root();
        assert_eq!(s.game.sgf(root).first("RE"), Some("W+R"));
        assert_eq!(s.game.sgf(root).first("PB"), None);
        assert!(s.redo());
        assert_eq!(s.game.sgf(root).first("RE"), Some("W+R"));
        assert_eq!(s.game.sgf(root).first("PB"), Some("me"));
    }

    #[test]
    fn edits_after_a_stop_undo_as_usual() {
        let mut s = followed(L5);
        s.end_source();
        let (fourth, fifth) = (main(&s, 4), main(&s, 5));
        assert!(
            s.edit(SessionEdit::DeleteFrom { node: fifth as u32 })
                .unwrap()
        );
        assert!(s.game.children(fourth).is_empty());
        assert!(s.undo());
        assert_eq!(s.game.children(fourth), [fifth]);
        assert!(s.redo());
        assert!(s.game.children(fourth).is_empty());
    }

    #[test]
    fn source_moves_resist_edits_while_following() {
        let mut s = followed(L5);
        let (second, third) = (main(&s, 2), main(&s, 3));
        let refused = |s: &mut GameSession, edit: SessionEdit| {
            assert_eq!(s.edit(edit.clone()), Err(Refusal::SourceMove), "{edit:?}");
        };
        refused(&mut s, SessionEdit::DeleteFrom { node: third as u32 });
        go(&mut s, second);
        refused(
            &mut s,
            SessionEdit::InsertMove {
                color: Color::White,
                mv: Move::Play(pt("qq")),
            },
        );
        refused(
            &mut s,
            SessionEdit::MoveLastMove {
                to: pt("qq"),
                allow_illegal: true,
            },
        );
        refused(
            &mut s,
            SessionEdit::SetupStone {
                point: pt("qq"),
                stone: Some(Color::Black),
            },
        );
        refused(
            &mut s,
            SessionEdit::MoveStone {
                from: pt("pd"),
                to: pt("qq"),
            },
        );
        refused(
            &mut s,
            SessionEdit::SetToPlay {
                color: Color::White,
            },
        );
        refused(&mut s, SessionEdit::Flatten);
        let root = s.game.root();
        go(&mut s, root);
        refused(
            &mut s,
            SessionEdit::SetupStone {
                point: pt("qq"),
                stone: Some(Color::Black),
            },
        );
        // A variation off move 2 may not move ahead of move 3.
        go(&mut s, second);
        play(&mut s, "qq");
        let variation = s.current_node();
        refused(
            &mut s,
            SessionEdit::Promote {
                node: variation as u32,
            },
        );
        refused(
            &mut s,
            SessionEdit::MoveUp {
                node: variation as u32,
            },
        );
        // Comments, marks, variations and try-out are the owner's.
        assert!(
            s.edit(SessionEdit::SetComment {
                node: third as u32,
                text: Some("x".into())
            })
            .unwrap()
        );
        assert!(
            s.edit(SessionEdit::SetMark {
                node: third as u32,
                point: pt("aa"),
                mark: Some(Mark::Circle)
            })
            .unwrap()
        );
        assert!(
            s.edit(SessionEdit::DeleteFrom {
                node: variation as u32
            })
            .unwrap()
        );
        go(&mut s, third);
        assert!(s.edit(SessionEdit::TryoutStart).unwrap());
        play(&mut s, "rr");
        assert!(s.edit(SessionEdit::TryoutEnd).unwrap());
        // After the follow, the same edits are the owner's too.
        s.end_source();
        assert!(
            s.edit(SessionEdit::DeleteFrom { node: third as u32 })
                .unwrap()
        );
    }

    #[test]
    fn redoing_an_insert_whose_moved_child_the_source_adopted_does_not_panic() {
        let mut s = followed(L3);
        let tip = main(&s, 3);
        play(&mut s, "dd");
        let a = s.current_node();
        play(&mut s, "qq");
        go(&mut s, a);
        play(&mut s, "rr");
        go(&mut s, a);
        let insert = SessionEdit::InsertMove {
            color: Color::Black,
            mv: Move::Play(pt("ss")),
        };
        assert!(s.edit(insert).unwrap());
        assert!(s.undo());
        s.merge(&line("(;SZ[19];B[pd];W[dp];B[pp];W[dd];B[qq])"));
        assert!(s.redo());
        assert!(source_line_is_whole(&s));
        assert_eq!(s.game.children(tip)[0], a);
    }

    #[test]
    fn undoing_a_kept_try_out_the_source_adopted_keeps_it_a_source_move() {
        let mut s = followed(L3);
        assert!(s.edit(SessionEdit::TryoutStart).unwrap());
        play(&mut s, "dd");
        let kept = s.current_node();
        assert!(
            s.edit(SessionEdit::TryoutKeep { node: kept as u32 })
                .unwrap()
        );
        s.merge(&line("(;SZ[19];B[pd];W[dp];B[pp];W[dd])"));
        assert_eq!(s.source_tip(), Some(kept));
        while s.undo() {}
        assert!(!s.game.is_tryout(kept));
        let _ = s.edit(SessionEdit::TryoutEnd);
        assert!(s.game.is_attached(kept));
        assert!(source_line_is_whole(&s));
    }

    #[test]
    fn flatten_anywhere_is_refused_while_following() {
        let mut s = followed(L3);
        play(&mut s, "dd");
        play(&mut s, "qq");
        assert_eq!(s.edit(SessionEdit::Flatten), Err(Refusal::SourceMove));
    }

    #[test]
    fn undoing_a_moved_move_the_source_adopted_keeps_the_sources_move() {
        let mut s = followed(L3);
        play(&mut s, "dd");
        let owners = s.current_node();
        let moved = SessionEdit::MoveLastMove {
            to: pt("ee"),
            allow_illegal: false,
        };
        assert!(s.edit(moved).unwrap());
        s.merge(&line("(;SZ[19];B[pd];W[dp];B[pp];W[ee])"));
        assert_eq!(s.source_tip(), Some(owners));
        assert!(s.undo());
        let played = Some((Color::White, Move::Play(pt("ee"))));
        assert_eq!(s.game.recorded_move(owners), Ok(played));
        let merged = s.merge(&line("(;SZ[19];B[pd];W[dp];B[pp];W[ee])"));
        assert_eq!(merged.diff, LineDiff::Same);
    }

    #[test]
    fn reaching_the_tip_by_playing_its_move_clears_the_unseen_count() {
        let mut s = followed(L3);
        let node = main(&s, 2);
        go(&mut s, node);
        s.merge(&line("(;SZ[19];B[pd];W[dp];B[pp];W[dd])"));
        assert_eq!(s.unseen(), 1);
        play(&mut s, "pp");
        play(&mut s, "dd");
        assert_eq!(s.current_node(), s.source_tip().unwrap());
        assert_eq!(s.unseen(), 0);
    }

    /// Every source move is in the game and on its main line, in order.
    fn source_line_is_whole(s: &GameSession) -> bool {
        let nodes = &s.source_moves.nodes;
        let on_main: Vec<NodeId> = s
            .game
            .main_line()
            .iter()
            .copied()
            .filter(|id| nodes.contains(id))
            .collect();
        nodes
            .iter()
            .all(|&id| s.game.is_attached(id) && !s.game.is_tryout(id))
            && on_main == *nodes
    }

    #[test]
    fn random_merges_edits_and_undos_keep_the_source_line_whole() {
        for seed in 1..=50u64 {
            let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let mut next = move |n: usize| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state % n as u64) as usize
            };
            let mut s = followed(L3);
            let mut moves: Vec<(Color, Move)> = line(L3)
                .steps
                .iter()
                .map(|step| match *step {
                    Step::Play(color, mv) => (color, mv),
                    Step::Position { .. } => unreachable!(),
                })
                .collect();
            for step in 0..200 {
                let point = Point {
                    x: next(19) as u8,
                    y: next(19) as u8,
                };
                let ids: Vec<NodeId> = s.tree().nodes.iter().map(|t| t.id as NodeId).collect();
                let node = ids[next(ids.len())];
                match next(17) {
                    11 => {
                        go(&mut s, node);
                        let mv = Move::Play(point);
                        let _ = s.edit(SessionEdit::InsertMove {
                            color: Color::Black,
                            mv,
                        });
                    }
                    12 => {
                        go(&mut s, node);
                        let _ = s.edit(SessionEdit::Flatten);
                    }
                    13 => {
                        let _ = s.edit(SessionEdit::TryoutKeep { node: node as u32 });
                    }
                    14 => {
                        go(&mut s, node);
                        let edit = SessionEdit::MoveLastMove {
                            to: point,
                            allow_illegal: true,
                        };
                        let _ = s.edit(edit);
                    }
                    15 => {
                        let _ = s.edit(SessionEdit::Promote { node: node as u32 });
                    }
                    16 => {
                        let _ = s.edit(SessionEdit::DeleteBranch { node: node as u32 });
                    }
                    0 | 1 => {
                        let color = if moves.len().is_multiple_of(2) {
                            Color::Black
                        } else {
                            Color::White
                        };
                        moves.push((color, Move::Play(point)));
                    }
                    2 if !moves.is_empty() => {
                        let k = next(moves.len());
                        moves.truncate(k);
                        let color = if k.is_multiple_of(2) {
                            Color::Black
                        } else {
                            Color::White
                        };
                        moves.push((color, Move::Play(point)));
                    }
                    3 => moves.truncate(next(moves.len() + 1)),
                    4 => {
                        go(&mut s, node);
                        let _ = s.edit(SessionEdit::Play {
                            mv: Move::Play(point),
                        });
                    }
                    5 => {
                        let _ = s.edit(SessionEdit::DeleteFrom { node: node as u32 });
                    }
                    6 => {
                        let _ = s.edit(SessionEdit::MoveUp { node: node as u32 });
                    }
                    7 => {
                        let edit = match s.tryout {
                            None => SessionEdit::TryoutStart,
                            Some(_) => SessionEdit::TryoutEnd,
                        };
                        let _ = s.edit(edit);
                    }
                    8 => {
                        s.undo();
                    }
                    9 => {
                        s.redo();
                    }
                    10 => {
                        let text = Some(format!("{step}"));
                        let _ = s.edit(SessionEdit::SetComment {
                            node: node as u32,
                            text,
                        });
                    }
                    _ => {}
                }
                let start = line(L3).start;
                s.merge(&SourceLine {
                    start,
                    steps: moves.iter().map(|&(c, m)| Step::Play(c, m)).collect(),
                });
                assert!(source_line_is_whole(&s), "seed {seed}, step {step}");
            }
        }
    }
}
