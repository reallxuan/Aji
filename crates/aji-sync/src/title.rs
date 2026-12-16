//! What Fox writes in the title of a game window: the room, whether the game is being watched or
//! played, and the move number (board sync design, "How LizzieYzy does it").

/// Whether a game goes on, and who is in the room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameState {
    /// 观战中: other people play.
    Watching,
    /// 对弈中: the owner plays. Synced like a watched game.
    Playing,
    /// 对局结束.
    Over,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FoxTitle {
    /// A room with a live or just finished game.
    Room {
        /// Fox's room number, such as `43581号`. Opaque here.
        room: String,
        state: GameState,
        /// The move on the board.
        number: Option<u32>,
        /// The game's own length, `[总N手]`, while the user looks back at an earlier move;
        /// `None` at the live move.
        total: Option<u32>,
        /// As Fox writes it, such as `白 中盘胜`, once the game is over.
        result: Option<String>,
    },
    /// A saved record being reviewed.
    Record {
        number: Option<u32>,
        total: Option<u32>,
    },
}

/// Reads a title; `None` for one that belongs to no game.
pub fn parse(title: &str) -> Option<FoxTitle> {
    let number = counted(title, '第');
    let total = counted(title, '总');
    if let Some((_, rest)) = title.rsplit_once('>')
        && let Some((room, rest)) = rest.trim_start().split_once('号')
        && !room.is_empty()
        && !room.contains([' ', '[', ']'])
    {
        let state = if rest.contains("对弈中") {
            GameState::Playing
        } else if rest.contains("观战中") {
            GameState::Watching
        } else if rest.contains("对局结束") {
            GameState::Over
        } else {
            GameState::Unknown
        };
        let result = (state == GameState::Over)
            .then(|| rest.split_once('(')?.1.split_once(')'))
            .flatten()
            .map(|(result, _)| result.trim().to_owned());
        return Some(FoxTitle::Room {
            room: format!("{room}号"),
            state,
            number,
            total,
            result,
        });
    }
    (number.is_some() || total.is_some()).then_some(FoxTitle::Record { number, total })
}

/// The number in `<prefix>N手`, with or without spaces.
fn counted(title: &str, prefix: char) -> Option<u32> {
    title.split(prefix).skip(1).find_map(|rest| {
        let rest = rest.trim_start();
        let end = rest.find(|c: char| !c.is_ascii_digit())?;
        let (digits, rest) = rest.split_at(end);
        rest.trim_start()
            .starts_with('手')
            .then(|| digits.parse().ok())
            .flatten()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(room: &str, state: GameState, number: Option<u32>, result: Option<&str>) -> FoxTitle {
        FoxTitle::Room {
            room: room.into(),
            state,
            number,
            total: None,
            result: result.map(Into::into),
        }
    }

    #[test]
    fn looking_back_gives_the_move_shown_and_the_game_length() {
        assert_eq!(
            parse("> [高级房1] > 45851号对弈房 观战中[第209手] - 升降级 - [总210手]"),
            Some(FoxTitle::Room {
                room: "45851号".into(),
                state: GameState::Watching,
                number: Some(209),
                total: Some(210),
                result: None,
            })
        );
    }

    #[test]
    fn a_room_gives_its_number_state_and_move() {
        assert_eq!(
            parse("> [高级房1] > 43581号对弈房 观战中[第89手] - 升降级"),
            Some(room("43581号", GameState::Watching, Some(89), None))
        );
        // The room type, 对弈房, must not be taken for the state, 对弈中.
        assert_eq!(
            parse("> [高级房1] > 23|890号房间 对弈中[第03手] - 友谊赛 - 数子规则"),
            Some(room("23|890号", GameState::Playing, Some(3), None))
        );
        assert_eq!(
            parse("> [高级房1] > 43581号对弈房 观战中第89手 - 升降级"),
            Some(room("43581号", GameState::Watching, Some(89), None))
        );
    }

    #[test]
    fn a_finished_game_gives_its_result() {
        assert_eq!(
            parse(
                "> [高级房1] > 43838号对弈房 对局结束 (白 中盘胜) - 升降级 - 数子规则 - [第308手]"
            ),
            Some(room(
                "43838号",
                GameState::Over,
                Some(308),
                Some("白 中盘胜")
            ))
        );
        assert_eq!(
            parse("> [高级房1] > 43838号对弈房 对局结束 - [第308手]"),
            Some(room("43838号", GameState::Over, Some(308), None))
        );
    }

    #[test]
    fn a_room_without_a_move_or_state_is_still_a_room() {
        assert_eq!(
            parse("> [高级房1] > 5号对弈房"),
            Some(room("5号", GameState::Unknown, None, None))
        );
    }

    #[test]
    fn a_record_gives_its_place_and_length() {
        assert_eq!(
            parse(
                "棋谱欣赏 - 黑 甲 [8段] 对 白 乙 [9段] - 数子规则 - 分先 - 黑 超时负 - [第6手] - [总44手]"
            ),
            Some(FoxTitle::Record {
                number: Some(6),
                total: Some(44)
            })
        );
    }

    #[test]
    fn other_titles_belong_to_no_game() {
        for title in [
            "",
            "CChessboardPanel",
            "野狐围棋",
            "第手",
            "第一手",
            "> > 号",
            "第99999999999手",
        ] {
            assert_eq!(parse(title), None, "{title}");
        }
    }
}
