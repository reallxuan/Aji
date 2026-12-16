//! Moves that come from a source the session follows (a live broadcast, or a board read from
//! another client's window): merging the source's line into the game without touching the undo
//! history (live-follow design, section 2).

use std::collections::{HashMap, HashSet};

use aji_core::game::{LineDiff, NodeId, Op, SourceLine, SourceStart, compare};
use aji_core::sgf::SgfProp;
use aji_core::{Color, Move};

use super::GameSession;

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
        let line = SourceLine::of_game(&self.game);
        let since = self.history.newest_id();
        let nodes: Vec<NodeId> = self.game.main_line()[1..]
            .iter()
            .copied()
            .filter(|&id| self.game.recorded_move(id).ok().flatten().is_some())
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
        let had: Vec<(Color, Move)> = self
            .source_moves
            .nodes
            .iter()
            .filter_map(|&id| self.game.recorded_move(id).ok().flatten())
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
        for &(color, mv) in &line.moves[keep..] {
            parent = self.place(parent, color, mv);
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
        self.refresh_line(false);
        self.tree_revision += 1;
        self.revision += 1;
        self.trim();
        Merged { diff, added }
    }

    /// Puts one source move first among `parent`'s children, taking over the owner's own node
    /// for the same move if there is one.
    fn place(&mut self, parent: NodeId, color: Color, mv: Move) -> NodeId {
        let existing = self.game.children(parent).iter().copied().find(|&c| {
            !self.game.is_tryout(c) && self.game.recorded_move(c) == Ok(Some((color, mv)))
        });
        let node = match existing {
            Some(node) => {
                self.source_moves.corrected.remove(&node);
                self.put_first(node);
                node
            }
            None => {
                let node = self.game.alloc_move(color, mv);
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
    use aji_core::game::{LineDiff, SourceLine};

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
}
