//! 何が足りないかと、あと 1 手か。`check` を通るものは全部、素朴な照らし方で合法手を
//! 1 つずつ指した答えとも合っている。

use super::super::*;
use super::differential::{Game, check_progress};
use super::grid;
use super::scan_support::{Linked, encode, one, position};
use crate::board::{BLACK, GOLD, PAWN, Position, WHITE, square};

fn inspect(linked: &Linked, initial: &Position, usis: &str, side: u8) -> Vec<ProgressReport> {
    let game = Game {
        initial: initial.clone(),
        usis: encode(usis),
    };
    let ply = usis.split_whitespace().count();
    for mover_only in [true, false] {
        check_progress(linked, &game, ply, side, mover_only);
    }
    linked
        .engine
        .inspect_progress_from(
            initial,
            &game.usis,
            ply as u16,
            side,
            &[],
            ScanOptions::default(),
        )
        .unwrap()
}

/// 定義 `x` 1 つ、変化 1 つの先手の進み具合
fn report(headers: &str, board: &str, initial: &Position, usis: &str) -> ProgressReport {
    let mut reports = inspect(&one(headers, board), initial, usis, BLACK);
    assert_eq!(reports.len(), 1);
    reports.remove(0)
}

fn hirate(headers: &str, board: &str, usis: &str) -> ProgressReport {
    report(headers, board, &Position::hirate(), usis)
}

fn kings(rows: &[(usize, &str)], hands: &str) -> Position {
    let mut all = vec![(1, ". . . . k . . . ."), (9, ". . . . K . . . .")];
    all.retain(|(rank, _)| rows.iter().all(|row| row.0 != *rank));
    all.extend_from_slice(rows);
    position(&all, hands, BLACK)
}

fn history(kind: HistoryMissingKind) -> MissingCondition {
    MissingCondition::History { kind }
}

const PAWNS: [(usize, &str); 1] = [(6, ". . P P . . . . .")];

#[test]
fn counts_and_missing_cells() {
    let found = hirate("", &grid(&PAWNS), "2g2f 3c3d");
    assert_eq!((found.matched_count, found.total_count), (0, 2));
    let expected = |square| MissingCondition::Cell {
        square,
        expected: CellExpectation {
            matcher: CellMatcher::Pieces {
                owner: PieceOwner::Own,
                pieces: PieceSet::only(PieceCode::Pawn),
                negated: false,
            },
            not_dropped: false,
        },
    };
    assert_eq!(
        found.missing,
        [expected(square(7, 6)), expected(square(6, 6))]
    );
    assert!(!found.one_away);
}

#[test]
fn one_pawn_push_away() {
    let found = hirate("", &grid(&PAWNS), "7g7f 3c3d");
    assert_eq!((found.matched_count, found.total_count), (1, 2));
    assert!(found.one_away);
}

#[test]
fn a_complete_shape_is_not_one_away() {
    let found = hirate("", &grid(&PAWNS), "7g7f 3c3d 6g6f 8c8d");
    assert!(found.missing.is_empty());
    assert!(!found.one_away);
}

#[test]
fn squares_are_on_the_board_for_white() {
    let linked = one("", &grid(&PAWNS));
    let found = inspect(&linked, &Position::hirate(), "7g7f 3c3d 2g2f", WHITE);
    let [
        MissingCondition::Cell {
            square: missing, ..
        },
    ] = found[0].missing[..]
    else {
        panic!("{found:?}");
    };
    assert_eq!(missing, square(4, 4));
    assert!(found[0].one_away);
}

#[test]
fn the_opponents_turn_counts_as_a_pass() {
    // 先手の番でなくても、先手が続けて指せば揃う
    let found = hirate("", &grid(&PAWNS), "7g7f");
    assert!(found.one_away);
    // 手数は相手の 1 手を挟んで進む
    let found = hirate("ply: max 2", &grid(&PAWNS), "7g7f");
    assert!(!found.one_away);
    let found = hirate("ply: max 3", &grid(&PAWNS), "7g7f");
    assert!(found.one_away);
}

#[test]
fn a_frozen_piece_does_not_fill_the_gap() {
    // 5八 の金を 5七 へ上げると、5八 が崩れる
    let board = grid(&[(7, ". . . . G . . . ."), (8, ". . . . G . . . .")]);
    let single = kings(&[(8, ". . . . G . . . .")], "");
    assert!(!report("", &board, &single, "").one_away);
    let double = kings(&[(7, ". . . G . . . . ."), (8, ". . . . G . . . .")], "");
    assert!(report("", &board, &double, "").one_away);
}

#[test]
fn one_move_can_fix_two_squares() {
    // 空ける升と埋める升が、同じ 1 枚の移動で揃う
    let board = grid(&[(7, ". . . . G . . . ."), (8, ". . . . _ . . . .")]);
    let found = report("", &board, &kings(&[(8, ". . . . G . . . .")], ""), "");
    assert_eq!(found.missing.len(), 2);
    assert!(found.one_away);
}

#[test]
fn pinned_pieces_cannot_help() {
    // 5筋の飛車に玉を狙われた金は動けない
    let board = grid(&[(8, ". . . G . . . . .")]);
    let pinned = kings(&[(1, "k . . . r . . . ."), (8, ". . . . G . . . .")], "");
    assert!(!report("", &board, &pinned, "").one_away);
    let free = kings(&[(1, "k . . . . r . . ."), (8, ". . . . G . . . .")], "");
    assert!(report("", &board, &free, "").one_away);
}

#[test]
fn drops_fill_a_gap() {
    let board = grid(&[(5, ". . . . G . . . .")]);
    assert!(report("", &board, &kings(&[], "G"), "").one_away);
    assert!(!report("", &board, &kings(&[], "S"), "").one_away);
    assert!(!report("", &board, &kings(&[], "g"), "").one_away);
}

#[test]
fn two_pawns_block_a_drop() {
    let board = grid(&[(5, ". . . . P . . . .")]);
    assert!(report("", &board, &kings(&[], "P"), "").one_away);
    let nifu = kings(&[(7, ". . . . P . . . .")], "P");
    assert!(!report("", &board, &nifu, "").one_away);
}

#[test]
fn no_drop_forbids_the_drop_but_not_the_move() {
    let board = grid(&[(5, ". . . . G . . . .")]);
    let dropping = report("no_drop: true", &board, &kings(&[], "G"), "");
    assert!(!dropping.one_away);
    let [MissingCondition::Cell { expected, .. }] = dropping.missing[..] else {
        panic!("{dropping:?}");
    };
    assert!(expected.not_dropped);
    let walking = kings(&[(6, ". . . . G . . . .")], "G");
    assert!(report("no_drop: true", &board, &walking, "").one_away);
}

#[test]
fn no_drop_reports_a_dropped_piece_as_missing() {
    let board = grid(&[(5, ". . . . G . . . .")]);
    let found = report("no_drop: true", &board, &kings(&[], "G"), "G*5e");
    assert_eq!(found.missing.len(), 1);
    // 打った金を 1 手で「打っていない金」にはできない
    assert!(!found.one_away);
    let found = report("", &board, &kings(&[], "G"), "G*5e");
    assert!(found.missing.is_empty());
}

#[test]
fn no_drop_region_with_a_witness() {
    // 領域に歩いて来た銀が居れば、打って埋めた残りの条件だけが問われる
    let rule = "no_drop: true\nwhere: S in files 5..9";
    let found = report(rule, "", &kings(&[(8, ". . . . . S . . .")], "S"), "");
    assert_eq!(
        found.missing,
        [MissingCondition::Region { region_index: 0 }]
    );
    assert!(found.one_away, "the silver can walk in");
    let found = report(rule, "", &kings(&[], "S"), "");
    assert!(!found.one_away, "a drop is no witness");
}

#[test]
fn the_rook_must_stay_on_its_side() {
    // 6八 に要る駒は飛車か銀。飛車が行けば居飛車の筋が崩れる
    let board = grid(&[(8, ". . . [RS] . . . . .")]);
    let rook = kings(&[(8, ". . . . . . . R .")], "");
    assert!(report("", &board, &rook, "").one_away);
    assert!(!report("where: R in files 1..4", &board, &rook, "").one_away);
    let silver = kings(&[(8, ". . S . . . . R ."), (9, ". . S . K . . . .")], "");
    assert!(
        report("where: R in files 1..4", &board, &silver, "")
            .missing
            .len()
            == 1
    );
    let near = kings(&[(8, ". . . . . . . R ."), (9, ". . S . K . . . .")], "");
    assert!(report("where: R in files 1..4", &board, &near, "").one_away);
}

#[test]
fn a_rook_swing_completes_a_region() {
    let rule = "where: R in files 5..9";
    let found = hirate(rule, "", "7g7f 3c3d");
    assert_eq!(
        found.missing,
        [MissingCondition::Region { region_index: 0 }]
    );
    assert!(found.one_away);
}

#[test]
fn regions_are_numbered_before_or_groups() {
    let board = grid(&[
        (5, "?2:G ?2:G . . . . . . ."),
        (4, "?1:S ?1:S . . . . . . ."),
    ]);
    let linked = one(
        "where: K in board\nwhere: R in file 5",
        &format!("--- variant: a\nwhere: B in file 5\n{board}--- variant: b\nwhere: L in file 5"),
    );
    let found = inspect(&linked, &Position::hirate(), "", BLACK);
    let missing = |i: usize| -> Vec<u16> {
        found[i]
            .missing
            .iter()
            .map(|m| match m {
                MissingCondition::Region { region_index } => *region_index,
                other => panic!("{other:?}"),
            })
            .collect()
    };
    // 0, 1 が共通、2 が変化の where:、3 と 4 が OR 群
    assert_eq!(missing(0), [1, 2, 3, 4]);
    assert_eq!(missing(1), [1, 2]);
    assert_eq!((found[0].variant_index, found[1].variant_index), (0, 1));
}

#[test]
fn hands_report_need_and_have() {
    let found = report("hand: P*3 g", "", &kings(&[], "P"), "");
    assert_eq!(
        found.missing,
        [
            MissingCondition::Hand {
                owner: 0,
                piece: PAWN,
                need: 3,
                have: 1
            },
            MissingCondition::Hand {
                owner: 1,
                piece: GOLD,
                need: 1,
                have: 0
            },
        ]
    );
    assert!(!found.one_away);
}

#[test]
fn a_capture_completes_a_hand() {
    let found = hirate("hand: B", "", "7g7f 3c3d");
    assert_eq!(found.missing.len(), 1);
    assert!(found.one_away);
    assert!(!hirate("hand: B", "", "7g7f").one_away);
}

#[test]
fn prerequisites_name_their_target_and_side() {
    for (scope, side) in [("self.", BLACK), ("opponent.", WHITE), ("any.", ANY_SIDE)] {
        let linked = Linked::parse(
            "=== name: 門\nwhere: R in file 9\n",
            &format!("=== name: x\nrequires: {scope}castle:門\nwhere: K in board\n"),
        );
        let found = inspect(&linked, &Position::hirate(), "", BLACK);
        assert_eq!(
            found[1].missing,
            [MissingCondition::Prerequisite {
                target_def_id: 0,
                side
            }]
        );
        assert!(!found[1].one_away);
    }
}

fn gated(gate: &str) -> Linked {
    Linked::parse(
        "",
        &format!(
            "=== name: gate\n\n{gate}\n=== name: x\nrequires: gate\n\n{}",
            grid(&PAWNS)
        ),
    )
}

#[test]
fn an_open_prerequisite_blocks_one_away() {
    // 形はあと 1 手だが、前提の 1六歩 が無い
    let linked = gated(&grid(&[(6, ". . . . . . . . P")]));
    let found = inspect(&linked, &Position::hirate(), "7g7f 3c3d", BLACK);
    assert_eq!(found[1].missing.len(), 2);
    assert!(!found[1].one_away);
    let found = inspect(&linked, &Position::hirate(), "7g7f 3c3d 1g1f 8c8d", BLACK);
    assert_eq!(found[1].missing.len(), 1);
    assert!(found[1].one_away);
}

#[test]
fn a_prerequisite_met_by_the_same_move() {
    // 6六歩 で前提と形が同時に揃う。走査ならその手で両方成立する
    let linked = gated(&grid(&[(6, ". . . P . . . . .")]));
    let found = inspect(&linked, &Position::hirate(), "7g7f 3c3d", BLACK);
    assert_eq!(found[1].missing.len(), 2);
    assert!(found[1].one_away);
}

#[test]
fn an_established_prerequisite_may_be_broken_by_now() {
    let linked = gated(&grid(&[(6, ". . . . . . . . P")]));
    let found = inspect(
        &linked,
        &Position::hirate(),
        "1g1f 3c3d 1f1e 8c8d 7g7f 8d8e",
        BLACK,
    );
    assert!(!found[0].missing.is_empty());
    assert_eq!(found[1].missing.len(), 1);
    assert!(found[1].one_away);
}

#[test]
fn excluded_targets_are_permanent() {
    let strategies = format!(
        "=== name: stop\n\n{}\n=== name: x\nexcludes: stop\n\n{}",
        grid(&[(6, ". . . . . . . . P")]),
        grid(&PAWNS)
    );
    let linked = Linked::parse("", &strategies);
    let found = inspect(&linked, &Position::hirate(), "7g7f 3c3d 1g1f 8c8d", BLACK);
    assert!(
        found[1]
            .missing
            .contains(&history(HistoryMissingKind::Excluded {
                target_def_id: 0,
                side: BLACK
            }))
    );
    assert!(!found[1].one_away);
    let found = inspect(&linked, &Position::hirate(), "7g7f 3c3d", BLACK);
    assert!(found[1].one_away);
}

#[test]
fn a_move_that_also_establishes_the_excluded_target() {
    // 6六歩 は形を揃えるが、除外の相手も同時に成立させてしまう
    let strategies = format!(
        "=== name: stop\n\n{}\n=== name: x\nexcludes: stop\n\n{}",
        grid(&[(6, ". . . P . . . . .")]),
        grid(&PAWNS)
    );
    let linked = Linked::parse("", &strategies);
    let found = inspect(&linked, &Position::hirate(), "7g7f 3c3d", BLACK);
    assert_eq!(found[1].missing.len(), 1);
    assert!(!found[1].one_away);
}

#[test]
fn history_conditions_are_reported() {
    let cases = [
        (
            "ply: min 10, max 20",
            HistoryMissingKind::Ply {
                min: Some(10),
                max: Some(20),
            },
            false,
        ),
        ("finish: 28 > 68", HistoryMissingKind::Finish, true),
        (
            "unmoved: G 69",
            HistoryMissingKind::Unmoved { index: 0 },
            false,
        ),
        (
            "path: R 28 -> 78",
            HistoryMissingKind::Path { index: 0 },
            true,
        ),
        (
            "igyoku: false",
            HistoryMissingKind::Igyoku { expected: false },
            true,
        ),
        (
            "bishop_exchange: any",
            HistoryMissingKind::BishopExchange,
            false,
        ),
    ];
    for (rule, kind, away) in cases {
        // 左の金を動かして戻してある
        let found = hirate(rule, "", "6i6h 3c3d 6h6i 8c8d");
        assert_eq!(found.missing, [history(kind)], "{rule}");
        assert_eq!(found.one_away, away, "{rule}");
    }
}

#[test]
fn a_recapture_completes_an_exchange() {
    let linked = one("bishop_exchange: opponent", "");
    let found = inspect(&linked, &Position::hirate(), "7g7f 3c3d 8h2b+", WHITE);
    assert!(found[0].one_away);
    let mine = one("bishop_exchange: self", "");
    let found = inspect(&mine, &Position::hirate(), "7g7f 3c3d 8h2b+", WHITE);
    assert!(!found[0].one_away);
}

#[test]
fn a_broken_unmoved_stays_broken() {
    let found = hirate("unmoved: G 69", "", "6i6h 3c3d");
    assert_eq!(found.missing.len(), 1);
    // 戻しても、触った升は触った升のまま
    assert!(!found.one_away);
}

#[test]
fn game_end_definitions_are_never_one_away() {
    let found = hirate("evaluate: game_end", &grid(&PAWNS), "7g7f 3c3d");
    assert_eq!(found.missing.len(), 1);
    assert!(!found.one_away);
}

#[test]
fn excluded_ids_are_skipped() {
    let linked = Linked::parse(
        "",
        "=== name: a\nwhere: K in board\n\n=== name: b\nwhere: R in board\n",
    );
    let inspect = |exclude: &[u32]| -> Vec<u32> {
        linked
            .engine
            .inspect_progress(&[], 0, BLACK, exclude, ScanOptions::default())
            .unwrap()
            .iter()
            .map(|report| report.def_id)
            .collect()
    };
    assert_eq!(inspect(&[]), [0, 1]);
    assert_eq!(inspect(&[0]), [1]);
    assert!(inspect(&[0, 1]).is_empty());
}

#[test]
fn reports_stop_at_the_asked_ply() {
    let linked = one("", &grid(&PAWNS));
    let usis = encode("7g7f 3c3d 6g6f");
    let at = |ply| {
        linked
            .engine
            .inspect_progress(&usis, ply, BLACK, &[], ScanOptions::default())
            .map(|reports| reports[0].matched_count)
    };
    assert_eq!(at(0), Ok(0));
    assert_eq!(at(1), Ok(1));
    assert_eq!(at(2), Ok(1));
    assert_eq!(at(3), Ok(2));
    assert_eq!(at(4), Err(PlyOutOfRange { legal_plies: 3 }));
}

#[test]
fn reports_follow_def_ids() {
    // 依存の順はカタログの順と逆
    let linked = Linked::parse(
        "",
        "=== name: a\nrequires: b\nwhere: K in board\n\n=== name: b\nwhere: K in board\n",
    );
    let found = inspect(&linked, &Position::hirate(), "7g7f", BLACK);
    let ids: Vec<u32> = found.iter().map(|report| report.def_id).collect();
    assert_eq!(ids, [0, 1]);
}
