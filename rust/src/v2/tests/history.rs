//! 履歴と `path:` の追跡を、走査を通さず直に確かめる。後ろ半分は走査を通す。

use super::super::*;
use super::scan_support::{black_ply, encode, hits, one, position, side_ply};
use crate::board::{BISHOP, BLACK, GOLD, NO_SQUARE, PAWN, Position, ROOK, WHITE, square};

/// 平手から指して、盤と履歴を返す
fn play(usis: &str) -> (Position, GameHistory) {
    let mut pos = Position::hirate();
    let mut history = GameHistory::new(&pos.cells);
    for (ply, usi) in (1..).zip(encode(usis).as_chunks::<5>().0) {
        let m = pos.move_from_usi(usi).unwrap();
        assert!(pos.is_valid_move(&m), "{}", String::from_utf8_lossy(usi));
        history.record_move(&m, ply);
        pos.do_move(&m);
    }
    (pos, history)
}

#[test]
fn hirate_numbers_forty_pieces() {
    let pos = Position::hirate();
    let history = GameHistory::new(&pos.cells);
    let mut ids: Vec<u16> = (0..81).map(|sq| history.piece_id(sq)).collect();
    for (sq, id) in ids.iter().enumerate() {
        assert_eq!(*id == 0, pos.cells[sq] == 0);
    }
    ids.retain(|id| *id != 0);
    ids.sort_unstable();
    assert_eq!(ids, (1..=40).collect::<Vec<_>>());
}

#[test]
fn piece_ids_follow_moves_and_promotions() {
    let start = GameHistory::new(&Position::hirate().cells);
    let bishop = start.piece_id(square(8, 8));
    let (_, history) = play("7g7f 3c3d 8h2b+");
    assert_eq!(history.piece_id(square(2, 2)), bishop);
    assert_eq!(history.piece_id(square(8, 8)), 0);
}

#[test]
fn drops_get_fresh_ids() {
    let (_, history) = play("7g7f 3c3d 8h2b+ 3a2b B*5e B*8h");
    assert_eq!(history.piece_id(square(5, 5)), 41);
    assert_eq!(history.piece_id(square(8, 8)), 42);
}

#[test]
fn unmoved_needs_both_the_square_and_the_piece() {
    let (pos, history) = play("6i6h 3c3d 6h6i");
    let unmoved = |sq, color, piece| history.is_unmoved(&pos.cells, sq, color, piece);
    assert!(!unmoved(square(6, 9), BLACK, GOLD));
    assert!(unmoved(square(4, 9), BLACK, GOLD));
    assert!(!unmoved(square(4, 9), WHITE, GOLD));
    assert!(!unmoved(square(4, 9), BLACK, ROOK));
    assert!(!unmoved(square(6, 8), BLACK, GOLD));
    // 触られていない空の升には何も居ない
    assert!(!unmoved(square(5, 5), BLACK, PAWN));
}

#[test]
fn dropped_squares_clear_on_move_and_capture() {
    let bit = |file, rank| 1u128 << square(file, rank);
    let (_, history) = play("7g7f 3c3d 8h2b+ 3a2b B*5e B*4d");
    assert_eq!(history.dropped(BLACK), bit(5, 5));
    assert_eq!(history.dropped(WHITE), bit(4, 4));
    // 5五 の角が 4四 の角を取る。どちらの印も消える
    let (_, history) = play("7g7f 3c3d 8h2b+ 3a2b B*5e B*4d 5e4d");
    assert_eq!(history.dropped(BLACK), 0);
    assert_eq!(history.dropped(WHITE), 0);
}

#[test]
fn outbreak_ignores_pawns_and_bishops() {
    assert_eq!(play("7g7f 3c3d 8h2b+ 3a2b").1.outbreak_turn(), None);
    let pawns = "2g2f 8c8d 2f2e 8d8e 2e2d 2c2d 2h2d";
    assert_eq!(play(pawns).1.outbreak_turn(), None);
    let silver = "7g7f 3c3d 8h2b+ 8c8d 2b3a 4a3a";
    assert_eq!(play(silver).1.outbreak_turn(), Some(5));
}

#[test]
fn igyoku_by_side() {
    let (_, history) = play("5i4h 3c3d");
    assert!(!history.igyoku(BLACK));
    assert!(history.igyoku(WHITE));
}

#[test]
fn a_king_that_opens_the_battle_is_igyoku() {
    // 玉が銀を取る手が戦端そのもの。動いたのは戦端と同じ手
    let mut history = GameHistory::new(&[0; 81]);
    history.record_move(
        &crate::board::Move {
            from: square(5, 9),
            to: square(4, 8),
            piece_type: crate::board::KING,
            color: BLACK,
            promote: false,
            captured: GOLD,
        },
        9,
    );
    assert_eq!(history.outbreak_turn(), Some(9));
    assert!(history.igyoku(BLACK));
}

/// 角を取った手 `(手数, 側)` だけの履歴
fn captures(list: &[(u16, u8)]) -> GameHistory {
    let mut history = GameHistory::new(&[0; 81]);
    for &(ply, color) in list {
        let m = crate::board::Move {
            from: NO_SQUARE,
            to: square(5, 5),
            piece_type: PAWN,
            color,
            promote: false,
            captured: if ply % 2 == 0 {
                BISHOP
            } else {
                crate::board::HORSE
            },
        };
        history.record_move(&m, ply);
    }
    history
}

#[test]
fn exchange_pairs() {
    let first =
        |list: &[(u16, u8)], within, max| captures(list).bishop_exchange_initiator(within, max);
    assert_eq!(first(&[], None, None), None);
    assert_eq!(first(&[(5, BLACK)], None, None), None);
    // 同じ側が 2 度取っても交換ではない
    assert_eq!(first(&[(5, BLACK), (7, BLACK)], None, None), None);
    assert_eq!(first(&[(5, BLACK), (6, WHITE)], Some(3), None), Some(BLACK));
    assert_eq!(first(&[(5, WHITE), (9, BLACK)], Some(3), None), None);
    assert_eq!(first(&[(5, WHITE), (8, BLACK)], Some(3), None), Some(WHITE));
    assert_eq!(first(&[(5, BLACK), (6, WHITE)], None, Some(5)), None);
    assert_eq!(first(&[(5, BLACK), (6, WHITE)], None, Some(6)), Some(BLACK));
}

#[test]
fn a_distant_first_capture_does_not_hide_a_later_exchange() {
    // 5 手目の角は取り返されないまま。80 手目からの交換は後手が仕掛けている
    let list = [(5, BLACK), (80, WHITE), (81, BLACK)];
    let history = captures(&list);
    assert_eq!(
        history.bishop_exchange_initiator(Some(3), None),
        Some(WHITE)
    );
    assert_eq!(history.bishop_exchange_initiator(None, None), Some(BLACK));
    assert_eq!(history.bishop_exchange_initiator(Some(3), Some(80)), None);
}

#[test]
fn exchange_rules_by_viewer() {
    let history = captures(&[(5, BLACK), (6, WHITE)]);
    let holds = |initiator, side| {
        let rule = BishopExchangeIR {
            initiator,
            recapture_within: Some(3),
            max_ply: None,
        };
        history.bishop_exchange_holds(&rule, side)
    };
    assert!(holds(BishopInitiator::Own, BLACK) && !holds(BishopInitiator::Own, WHITE));
    assert!(holds(BishopInitiator::Opponent, WHITE) && !holds(BishopInitiator::Opponent, BLACK));
    assert!(holds(BishopInitiator::Any, BLACK) && holds(BishopInitiator::Any, WHITE));
    assert!(!holds(BishopInitiator::Never, BLACK) && !holds(BishopInitiator::Never, WHITE));
}

#[test]
fn paths_are_interned_once() {
    let path = |text: &str| {
        let formation = super::formation(&format!("version: 2\n=== name: x\npath: {text}"));
        formation.shared.paths[0].clone()
    };
    let mut table = PathTable::default();
    assert!(table.is_empty());
    let a = table.intern(&path("R 28 -> 68"));
    assert_eq!(table.intern(&path("R 28 -> 68")), a);
    assert_ne!(table.intern(&path("R 28 -> 78")), a);
    assert_ne!(table.intern(&path("r 28 -> 68")), a);
    assert_eq!(table.len(), 3);
}

// ---- path: を走査で ----

#[test]
fn single_step_paths_replace_visited() {
    // 5七 に寄った銀が離れたあとも成り立つ
    let rule = "path: S 57\nply: min 7";
    let moves = "3i4h 3c3d 5g5f 8c8d 4h5g 8d8e 5g4f";
    assert_eq!(black_ply(rule, "", moves), Some(7));
    assert_eq!(black_ply("path: S 57", "", moves), Some(5));
    assert_eq!(black_ply("path: G 57", "", moves), None);
}

#[test]
fn multi_step_paths_keep_their_order() {
    let rule = "path: R 28 -> 68 -> 78";
    assert_eq!(black_ply(rule, "", "2h6h 3c3d 6h7h"), Some(3));
    assert_eq!(black_ply(rule, "", "2h7h 3c3d 7h6h"), None);
    // 逆に回っても、6八 のあとで 7八 に着けばよい
    assert_eq!(black_ply(rule, "", "2h7h 3c3d 7h6h 8c8d 6h7h"), Some(5));
    assert_eq!(black_ply(rule, "", "2h7h"), None);
}

#[test]
fn paths_allow_squares_in_between() {
    let rule = "path: R 28 -> 78";
    assert_eq!(black_ply(rule, "", "2h5h 3c3d 5h6h 8c8d 6h7h"), Some(5));
}

#[test]
fn one_arrival_advances_one_step() {
    // 6八 を 2 度踏む道。着いたまま待っていても進まない
    let rule = "path: R 68 -> 68";
    assert_eq!(black_ply(rule, "", "2h6h 3c3d 7g7f 8c8d 1g1f"), None);
    assert_eq!(black_ply(rule, "", "2h6h 3c3d 6h5h 8c8d 5h6h"), Some(5));
}

#[test]
fn different_pieces_do_not_share_a_path() {
    // 左の銀が 6八 を、右の銀が 5七 を踏んでも、1 枚の道ではない
    let rule = "path: S 68 -> 57";
    let split = "7i6h 3c3d 3i4h 8c8d 5g5f 8d8e 4h5g";
    assert_eq!(black_ply(rule, "", split), None);
    let same = "7i6h 3c3d 5g5f 8c8d 6h5g";
    assert_eq!(black_ply(rule, "", same), Some(5));
}

#[test]
fn promoted_steps_need_the_promoted_piece() {
    let moves = "7g7f 3c3d 8h2b+";
    assert_eq!(black_ply("path: B 88 -> 22+", "", moves), Some(3));
    // 成りながら着いた手は、成る前の駒が着いたとも数える (v1 の visited と同じ)
    assert_eq!(black_ply("path: B 88 -> 22", "", moves), Some(3));
    assert_eq!(black_ply("path: +B 22", "", moves), Some(3));
    let quiet = "7g7f 3c3d 8h2b";
    assert_eq!(black_ply("path: B 88 -> 22+", "", quiet), None);
    assert_eq!(black_ply("path: B 88 -> 22", "", quiet), Some(3));
}

#[test]
fn a_promoted_piece_keeps_walking() {
    let moves = "7g7f 3c3d 8h2b+ 8c8d 2b3a 4a3a";
    assert_eq!(black_ply("path: B 88 -> 22+ -> 31+", "", moves), Some(5));
    // 馬が動いて着いた升は、角の升ではない
    assert_eq!(black_ply("path: B 88 -> 31", "", moves), None);
    assert_eq!(black_ply("path: [B +B] 88 -> 31", "", moves), Some(5));
}

#[test]
fn capture_and_drop_reset_identity() {
    // 先手の角が 8八 を出て 2二 で取られる。先手が打った角は別の駒
    let moves = "7g7f 3c3d 8h2b+ 3a2b B*5e 1c1d 5e4f";
    assert_eq!(black_ply("path: B 88 -> 46", "", moves), None);
    assert_eq!(black_ply("path: B 55 -> 46", "", moves), Some(7));
    // 打って着いた升も踏んだうちに入る
    assert_eq!(black_ply("path: B 55", "", moves), Some(5));
}

#[test]
fn a_finished_path_outlives_its_piece() {
    let rule = "path: B 88 -> 22+\nply: min 5";
    assert_eq!(black_ply(rule, "", "7g7f 3c3d 8h2b+ 3a2b 1g1f"), Some(5));
}

#[test]
fn opponent_paths() {
    let moves = "7g7f 8b4b 2g2f 4b3b 2f2e";
    assert_eq!(black_ply("path: r 82 -> 42", "", moves), Some(3));
    assert_eq!(black_ply("path: r 82 -> 42 -> 32", "", moves), Some(5));
    assert_eq!(black_ply("path: R 82 -> 42", "", moves), None);
}

#[test]
fn paths_turn_with_the_viewer() {
    let found = one("path: R 28 -> 68", "").run("7g7f 8b4b");
    assert_eq!(found, hits(&[("x", WHITE, 2)]));
}

#[test]
fn either_piece_of_a_spec_can_walk() {
    let rule = "path: [SG] 58 -> 67";
    let gold = "4i5h 3c3d 6g6f 8c8d 5h6g";
    assert_eq!(black_ply(rule, "", gold), Some(5));
}

#[test]
fn two_pieces_race_along_one_path() {
    // 右の金が先に 1 段めを踏み、左の金が踏み終える
    let start = position(
        &[(1, ". . . . k . . . ."), (9, ". . . G K G . . .")],
        "",
        BLACK,
    );
    let linked = one("path: G 58 -> 57 -> 56", "");
    let found = linked.run_from(&start, "4i5h 5a5b 5h4h 5b5a 6i5h 5a5b 5h5g 5b5a 5g5f");
    assert_eq!(side_ply(&found, BLACK), Some(9));
}
