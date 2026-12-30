//! 条件を 1 種類ずつ、手で数えた答えと比べる。走査は全部 `scan_support` を通るので、
//! 素朴な照らし方とも合っている。

use super::grid;
use super::scan_support::{black_ply, hits, one, position, side_ply};
use crate::board::{BLACK, Position, WHITE};

/// 両方の玉だけの盤に `rows` を足した局面で、先手が ▲5八玉 と指した手に成立するか
fn holds(headers: &str, board: &str, rows: &[(usize, &str)], hands: &str) -> bool {
    let mut all = vec![(1, ". . . . k . . . ."), (9, ". . . . K . . . .")];
    all.retain(|(rank, _)| rows.iter().all(|row| row.0 != *rank));
    all.extend_from_slice(rows);
    let found = one(headers, board).run_from(&position(&all, hands, BLACK), "5i5h");
    side_ply(&found, BLACK) == Some(1)
}

/// 升 5五 に `token` を求める定義が、`content` の居る盤で成立するか
fn cell_holds(token: &str, content: &str) -> bool {
    let row = |token: &str| format!(". . . . {token} . . . .");
    holds("", &grid(&[(5, &row(token))]), &[(5, &row(content))], "")
}

// ---- where: 飛車の筋 ----

#[test]
fn own_static_rook() {
    let rule = "where: R in files 1..4";
    assert_eq!(black_ply(rule, "", "7g7f"), Some(1));
    // 5筋へ振ってから戻る。最初の手で成り立つので 2 手目以降に始まる窓を付ける
    let late = "where: R in files 1..4\nply: min 2";
    assert_eq!(black_ply(late, "", "2h5h 3c3d 7g7f"), None);
    assert_eq!(black_ply(late, "", "2h5h 3c3d 5h4h"), Some(3));
}

#[test]
fn own_ranging_rook() {
    let rule = "where: R in files 5..9";
    assert_eq!(black_ply(rule, "", "7g7f 3c3d 2h4h"), None);
    assert_eq!(black_ply(rule, "", "7g7f 3c3d 2h5h"), Some(3));
    assert_eq!(black_ply(rule, "", "7g7f 3c3d 2h6h"), Some(3));
}

#[test]
fn opponent_static_rook() {
    let rule = "where: r in files 6..9\nply: min 3";
    assert_eq!(black_ply(rule, "", "7g7f 8b6b 1g1f"), Some(3));
    assert_eq!(black_ply(rule, "", "7g7f 8b5b 1g1f"), None);
}

#[test]
fn opponent_ranging_rook() {
    let rule = "where: r in files 1..5";
    assert_eq!(black_ply(rule, "", "7g7f 8b6b 1g1f"), None);
    assert_eq!(black_ply(rule, "", "7g7f 8b4b 1g1f"), Some(3));
}

#[test]
fn rook_sides_turn_with_the_viewer() {
    // 後手の居飛車は盤の 8筋。後手から見れば 2筋
    let found = one("where: R in files 1..4", "").run("7g7f 3c3d");
    assert_eq!(found, hits(&[("x", BLACK, 1), ("x", WHITE, 2)]));
    let found = one("where: R in files 5..9", "").run("7g7f 8b4b");
    assert_eq!(found, hits(&[("x", WHITE, 2)]));
    let found = one("where: r in files 1..5", "").run("2h5h 3c3d");
    assert_eq!(found, hits(&[("x", WHITE, 2)]));
}

// ---- where: 領域 ----

#[test]
fn boxes_bound_both_axes() {
    let rule = "where: S in files 5..7, ranks 5..6";
    for (row, expected) in [
        ((5, ". . S . . . . . ."), true),
        ((6, ". . . . S . . . ."), true),
        ((4, ". . . S . . . . ."), false),
        ((7, ". . . S . . . . ."), false),
        ((5, ". S . . . . . . ."), false),
        ((5, ". . . . . S . . ."), false),
    ] {
        assert_eq!(holds(rule, "", &[row], ""), expected, "{row:?}");
    }
}

#[test]
fn single_file_and_rank() {
    let on = |rank, row| [(rank, row)];
    assert!(holds(
        "where: S in file 9",
        "",
        &on(3, "S . . . . . . . ."),
        ""
    ));
    assert!(!holds(
        "where: S in file 9",
        "",
        &on(3, ". S . . . . . . ."),
        ""
    ));
    assert!(holds(
        "where: S in rank 3",
        "",
        &on(3, ". . . . . . . . S"),
        ""
    ));
    assert!(!holds(
        "where: S in rank 3",
        "",
        &on(4, ". . . . . . . . S"),
        ""
    ));
    assert!(holds(
        "where: S in file 1, ranks 2..3",
        "",
        &on(2, ". . . . . . . . S"),
        ""
    ));
    assert!(!holds(
        "where: S in file 1, ranks 2..3",
        "",
        &on(4, ". . . . . . . . S"),
        ""
    ));
}

#[test]
fn board_wide_regions() {
    let rule = "where: B in board\nply: min 5";
    assert_eq!(black_ply(rule, "", "7g7f 3c3d 2g2f 8c8d 1g1f"), Some(5));
    assert_eq!(black_ply(rule, "", "7g7f 3c3d 8h2b+ 3a2b 1g1f"), None);
    // 打ち直せば盤に戻る
    assert_eq!(
        black_ply(rule, "", "7g7f 3c3d 8h2b+ 3a2b 1g1f 1c1d B*5e"),
        Some(7)
    );
}

#[test]
fn regions_do_not_confuse_promotion() {
    let dragon = [(3, ". . . . . . . +R .")];
    assert!(!holds("where: R in files 1..4", "", &dragon, ""));
    assert!(holds("where: +R in files 1..4", "", &dragon, ""));
    assert!(holds("where: [R +R] in files 1..4", "", &dragon, ""));
    let rook = [(3, ". . . . . . . R .")];
    assert!(!holds("where: +R in files 1..4", "", &rook, ""));
    assert!(holds("where: [R +R] in files 1..4", "", &rook, ""));
}

#[test]
fn regions_do_not_confuse_owners() {
    let theirs = [(5, ". . . r . . . . .")];
    assert!(!holds("where: R in board", "", &theirs, ""));
    assert!(holds("where: r in board", "", &theirs, ""));
}

#[test]
fn every_region_must_hold() {
    let rule = "where: S in files 6..9\nwhere: G in files 1..4";
    assert!(holds(rule, "", &[(5, ". . S . . . G . .")], ""));
    assert!(!holds(rule, "", &[(5, ". . S . G . . . .")], ""));
    assert!(!holds(rule, "", &[(5, ". . . . S . G . .")], ""));
}

// ---- 盤の升 ----

#[test]
fn exact_pieces() {
    for (token, content, expected) in [
        ("S", "S", true),
        ("S", "s", false),
        ("S", "+S", false),
        ("S", "G", false),
        ("S", ".", false),
        ("+S", "+S", true),
        ("+S", "S", false),
        ("s", "s", true),
        ("s", "S", false),
        ("+p", "+p", true),
        ("+p", "p", false),
    ] {
        assert_eq!(cell_holds(token, content), expected, "{token} on {content}");
    }
}

#[test]
fn empty_and_any_piece() {
    for (token, content, expected) in [
        ("_", ".", true),
        ("_", "P", false),
        ("_", "p", false),
        ("*", "P", true),
        ("*", "+R", true),
        ("*", "p", false),
        ("*", ".", false),
        ("~", "p", true),
        ("~", "+b", true),
        ("~", "P", false),
        ("~", ".", false),
    ] {
        assert_eq!(cell_holds(token, content), expected, "{token} on {content}");
    }
}

#[test]
fn alternations() {
    for (token, content, expected) in [
        ("[GS]", "G", true),
        ("[GS]", "S", true),
        ("[GS]", "+S", false),
        ("[GS]", "g", false),
        ("[GS]", ".", false),
        ("[G+P]", "+P", true),
        ("[G+P]", "P", false),
        ("[gs]", "g", true),
        ("[gs]", "s", true),
        ("[gs]", "G", false),
        ("[gs]", ".", false),
        ("[g+p]", "+p", true),
    ] {
        assert_eq!(cell_holds(token, content), expected, "{token} on {content}");
    }
}

#[test]
fn negations_accept_empty_and_the_other_side() {
    for (token, content, expected) in [
        ("[!GS]", "G", false),
        ("[!GS]", "S", false),
        ("[!GS]", "N", true),
        ("[!GS]", "+S", true),
        ("[!GS]", "g", true),
        ("[!GS]", ".", true),
        ("[!gs]", "g", false),
        ("[!gs]", "s", false),
        ("[!gs]", "n", true),
        ("[!gs]", "G", true),
        ("[!gs]", ".", true),
    ] {
        assert_eq!(cell_holds(token, content), expected, "{token} on {content}");
    }
}

#[test]
fn opponent_tokens_turn_with_the_viewer() {
    // 先手から見た 3四 の相手の歩は、後手から見れば 7六 の相手の歩
    let board = grid(&[(4, ". . . . . . p . ."), (6, ". . P . . . . . .")]);
    let found = one("", &board).run("7g7f 3c3d 2g2f");
    assert_eq!(found, hits(&[("x", WHITE, 2), ("x", BLACK, 3)]));
}

#[test]
fn a_negated_cell_opens_when_the_piece_leaves() {
    let board = grid(&[(9, ". . . . . . [!S] . .")]);
    assert_eq!(black_ply("", &board, "7g7f 3c3d 3i4h"), Some(3));
}

#[test]
fn a_shape_that_breaks_and_returns() {
    // 4八銀と 7六歩。銀が一度離れても、揃った手で成立する
    let board = grid(&[(6, ". . P . . . . . ."), (8, ". . . . . S . . .")]);
    assert_eq!(black_ply("", &board, "3i4h 3c3d 4h3i 8c8d 7g7f"), None);
    assert_eq!(
        black_ply("", &board, "4i5h 3c3d 3i4h 8c8d 4h3i 1c1d 7g7f 8d8e 3i4h"),
        Some(9)
    );
}

// ---- OR 群 ----

#[test]
fn or_groups_need_one_square() {
    let board = grid(&[(5, "?1:G . . . . . . . ?1:G")]);
    assert!(holds("", &board, &[(5, "G . . . . . . . .")], ""));
    assert!(holds("", &board, &[(5, ". . . . . . . . G")], ""));
    assert!(holds("", &board, &[(5, "G . . . . . . . G")], ""));
    assert!(!holds("", &board, &[(5, ". G . . . . . . .")], ""));
    assert!(!holds("", &board, &[(5, "g . . . . . . . S")], ""));
}

#[test]
fn or_groups_are_independent() {
    let board = grid(&[
        (4, "?1:G ?1:G . . . . . . ."),
        (5, ". . . . . . . ?2:S ?2:S"),
    ]);
    let both = [(4, ". G . . . . . . ."), (5, ". . . . . . . S .")];
    assert!(holds("", &board, &both, ""));
    assert!(!holds("", &board, &both[..1], ""));
    assert!(!holds("", &board, &both[1..], ""));
}

#[test]
fn all_nine_or_groups() {
    let row = |tokens: [String; 9]| tokens.join(" ");
    let of = |rank: &str| std::array::from_fn(|i| format!("?{}:{rank}", i + 1));
    let board = grid(&[(4, &row(of("[GS]"))), (6, &row(of("[GS]")))]);
    // 9 群を 2 段に分けて埋める。飛び飛びでも、全部の群に 1 枚ずつ居ればよい
    let (top, bottom) = ("G . S . G . S . .", ". S . G . S . G .");
    let full = [(4, "G . S . G . S . S"), (6, bottom)];
    assert!(holds("", &board, &full, ""));
    assert!(!holds("", &board, &[(4, top), (6, bottom)], ""));
}

#[test]
fn or_groups_of_the_opponent_and_any() {
    let theirs = grid(&[(5, "?1:[gs] ?1:[gs] . . . . . . .")]);
    assert!(holds("", &theirs, &[(5, ". s . . . . . . .")], ""));
    assert!(!holds("", &theirs, &[(5, ". S . . . . . . .")], ""));
    let any_own = grid(&[(5, "?3:* ?3:* . . . . . . .")]);
    assert!(holds("", &any_own, &[(5, "+P . . . . . . . .")], ""));
    assert!(!holds("", &any_own, &[(5, "+p . . . . . . . .")], ""));
    let any_theirs = grid(&[(5, "?9:~ ?9:~ . . . . . . .")]);
    assert!(holds("", &any_theirs, &[(5, "+p . . . . . . . .")], ""));
    assert!(!holds("", &any_theirs, &[(5, "+P . . . . . . . .")], ""));
}

#[test]
fn an_or_group_equals_the_same_region() {
    let group = one("", &grid(&[(8, ". ?1:R ?1:R ?1:R ?1:R . . . .")]));
    let region = one("where: R in files 5..8, rank 8", "");
    for usis in [
        "2h5h",
        "2h6h",
        "2h7h 3c3d 7h6h",
        "2h4h 3c3d 4h5h",
        "2h3h",
        "7g7f",
    ] {
        assert_eq!(group.run(usis), region.run(usis), "{usis}");
    }
}

// ---- hand: ----

#[test]
fn own_hand_counts() {
    assert!(holds("hand: P", "", &[], "P"));
    assert!(!holds("hand: P", "", &[], ""));
    assert!(!holds("hand: P*3", "", &[], "P*2"));
    assert!(holds("hand: P*3", "", &[], "P*3"));
    assert!(holds("hand: P*3", "", &[], "P*4"));
    assert!(!holds("hand: P", "", &[], "p*5"));
}

#[test]
fn opponent_hand_counts() {
    assert!(holds("hand: b", "", &[], "b"));
    assert!(!holds("hand: b", "", &[], "B"));
    assert!(!holds("hand: g*2", "", &[], "g"));
    assert!(holds("hand: g*2", "", &[], "g*2"));
    assert!(holds("hand: B g*2", "", &[], "B g*2"));
    assert!(!holds("hand: B g*2", "", &[], "g*2"));
}

#[test]
fn hands_fill_by_capture() {
    let moves = "7g7f 3c3d 8h2b+ 3a2b 1g1f";
    let found = one("hand: B", "").run(moves);
    assert_eq!(found, hits(&[("x", BLACK, 3), ("x", WHITE, 4)]));
    // 先手から見て相手の角は、先手が次に指す手で見える
    assert_eq!(black_ply("hand: b", "", moves), Some(5));
    // 毎手両方を照らすなら、取ったその手で見える
    let found = one("hand: b", "").run_both_sides(moves);
    assert_eq!(found, hits(&[("x", WHITE, 3), ("x", BLACK, 4)]));
}

// ---- ply: ----

#[test]
fn ply_windows() {
    let moves = "7g7f 3c3d 2g2f 8c8d 2f2e 8d8e 6i7h";
    for (window, expected) in [
        ("1", Some(1)),
        ("2", None),
        ("3", Some(3)),
        ("min 4", Some(5)),
        ("min 7", Some(7)),
        ("min 8", None),
        ("max 1", Some(1)),
        ("min 2, max 2", None),
        ("min 2, max 3", Some(3)),
    ] {
        let rule = format!("where: K in board\nply: {window}");
        assert_eq!(black_ply(&rule, "", moves), expected, "{window}");
    }
}

#[test]
fn a_window_closes_before_the_shape() {
    let board = grid(&[(6, ". . P . . . . . .")]);
    assert_eq!(black_ply("ply: max 2", &board, "2g2f 3c3d 7g7f"), None);
    assert_eq!(black_ply("ply: max 3", &board, "2g2f 3c3d 7g7f"), Some(3));
}

// ---- finish: ----

#[test]
fn finish_with_and_without_an_origin() {
    assert_eq!(black_ply("finish: 68", "", "7g7f 3c3d 2h6h"), Some(3));
    assert_eq!(black_ply("finish: 28 > 68", "", "7g7f 3c3d 2h6h"), Some(3));
    assert_eq!(black_ply("finish: 79 > 68", "", "7g7f 3c3d 2h6h"), None);
    assert_eq!(black_ply("finish: 79 > 68", "", "7g7f 3c3d 7i6h"), Some(3));
}

#[test]
fn finish_belongs_to_the_mover() {
    // ▲7六歩 は、後手から見ると 3四 への相手の手
    let found = one("finish: 34", "").run_both_sides("7g7f 8c8d");
    assert!(found.is_empty());
    let found = one("finish: 76", "").run_both_sides("7g7f 3c3d");
    assert_eq!(found, hits(&[("x", BLACK, 1), ("x", WHITE, 2)]));
}

#[test]
fn finish_captures_and_promotion() {
    let moves = "7g7f 3c3d 8h2b+";
    for (finish, expected) in [
        ("88 > 22", Some(3)),
        ("88 > 22 +", Some(3)),
        ("88 > 22 + x B", Some(3)),
        ("88 > 22 x *", Some(3)),
        ("88 > 22 x _", None),
        ("88 > 22 x R", None),
        ("88 > 22 x [BR]", Some(3)),
        ("88 > 22 x [!B]", None),
        ("88 > 22 x [!P]", Some(3)),
    ] {
        let rule = format!("finish: {finish}");
        assert_eq!(black_ply(&rule, "", moves), expected, "{finish}");
    }
    let quiet = "7g7f 3c3d 8h3c 2a3c";
    assert_eq!(black_ply("finish: 88 > 33 +", "", quiet), None);
    assert_eq!(black_ply("finish: 88 > 33 x P", "", quiet), None);
    assert_eq!(black_ply("finish: 88 > 33 x _", "", quiet), Some(3));
}

#[test]
fn finish_by_a_drop() {
    let dropped = "7g7f 3c3d 8h2b+ 3a2b B*5e";
    assert_eq!(black_ply("finish: 55 drop", "", dropped), Some(5));
    assert_eq!(black_ply("finish: 55", "", dropped), Some(5));
    assert_eq!(black_ply("finish: 88 > 55", "", dropped), None);
    let moved = "7g7f 3c3d 8h5e";
    assert_eq!(black_ply("finish: 55 drop", "", moved), None);
    assert_eq!(black_ply("finish: 55", "", moved), Some(3));
}

#[test]
fn finish_is_a_disjunction_and_needs_the_shape() {
    let rule = "finish: 28 > 58, 28 > 68";
    assert_eq!(black_ply(rule, "", "2h6h"), Some(1));
    assert_eq!(black_ply(rule, "", "2h5h"), Some(1));
    assert_eq!(black_ply(rule, "", "2h7h"), None);
    // 決め手を指した手で形が揃っていなければ、後から揃っても成立しない
    let board = grid(&[(6, ". . P . . . . . .")]);
    assert_eq!(black_ply("finish: 68", &board, "2h6h 3c3d 7g7f"), None);
    assert_eq!(black_ply("finish: 68", &board, "7g7f 3c3d 2h6h"), Some(3));
}

// ---- unmoved: ----

#[test]
fn unmoved_holds_until_the_piece_leaves() {
    let rule = "unmoved: G 69\nply: min 3";
    assert_eq!(black_ply(rule, "", "7g7f 3c3d 2g2f"), Some(3));
    assert_eq!(black_ply(rule, "", "6i7h 3c3d 2g2f"), None);
}

#[test]
fn unmoved_is_not_fooled_by_a_return() {
    // v1 の近似の履歴が通していた誤り
    let rule = "unmoved: G 69\nply: min 5";
    assert_eq!(black_ply(rule, "", "6i6h 3c3d 6h6i 8c8d 7g7f"), None);
    assert_eq!(black_ply(rule, "", "4i4h 3c3d 4h4i 8c8d 7g7f"), Some(5));
}

#[test]
fn unmoved_of_the_opponent() {
    let rule = "unmoved: r 82\nply: min 3";
    assert_eq!(black_ply(rule, "", "7g7f 3c3d 2g2f"), Some(3));
    assert_eq!(black_ply(rule, "", "7g7f 8b4b 2g2f"), None);
    let returned = "unmoved: r 82\nply: min 5";
    assert_eq!(black_ply(returned, "", "7g7f 8b4b 2g2f 4b8b 2f2e"), None);
}

#[test]
fn unmoved_fails_once_the_piece_is_taken() {
    let rule = "unmoved: b 22\nply: min 3";
    assert_eq!(black_ply(rule, "", "7g7f 3c3d 8h2b+ 3a2b 1g1f"), None);
    assert_eq!(black_ply(rule, "", "7g7f 3c3d 1g1f"), Some(3));
}

#[test]
fn unmoved_checks_the_piece_itself() {
    // 飛車落ち。2八 は触られていないが、飛車は居ない
    let mut handicap = Position::hirate();
    handicap.cells[usize::from(crate::board::square(2, 8))] = 0;
    handicap.refresh();
    let linked = one("unmoved: R 28", "");
    assert!(linked.run_from(&handicap, "7g7f").is_empty());
    assert_eq!(linked.run("7g7f"), hits(&[("x", BLACK, 1)]));
}

// ---- igyoku: ----

#[test]
fn igyoku_does_not_imply_game_end() {
    // 毎手照らすので、最初の手で成立する
    assert_eq!(black_ply("igyoku: true", "", "7g7f 3c3d 5i4h"), Some(1));
    let late = "igyoku: true\nply: min 3";
    assert_eq!(black_ply(late, "", "7g7f 3c3d 5i4h"), None);
    assert_eq!(black_ply(late, "", "7g7f 3c3d 2g2f"), Some(3));
}

#[test]
fn igyoku_false_starts_with_the_king_move() {
    assert_eq!(black_ply("igyoku: false", "", "7g7f 3c3d 5i4h"), Some(3));
    assert_eq!(black_ply("igyoku: false", "", "7g7f 5a4b 2g2f"), None);
}

#[test]
fn igyoku_is_settled_by_the_outbreak() {
    // 5手目の ▲4一馬 が金を取って戦端が開く。その後の玉の動きは居玉を崩さない
    let opened = "7g7f 3c3d 8h2b+ 8c8d 2b3a 4a3a 5i4h";
    assert_eq!(black_ply("igyoku: false", "", opened), None);
    assert_eq!(black_ply("igyoku: true\nply: min 7", "", opened), Some(7));
    // 歩と角のやり取りでは開かない
    let bishops = "7g7f 3c3d 8h2b+ 3a2b 5i4h";
    assert_eq!(black_ply("igyoku: false", "", bishops), Some(5));
}

// ---- no_drop: ----

const SILVER_66: [(usize, &str); 1] = [(6, ". . . S . . . . .")];

#[test]
fn no_drop_rejects_a_dropped_piece() {
    let board = grid(&SILVER_66);
    let start = position(
        &[(1, ". . . . k . . . ."), (9, ". . . . K . . . .")],
        "S",
        BLACK,
    );
    let linked = one("no_drop: true", &board);
    assert!(linked.run_from(&start, "S*6f 5a5b 5i5h").is_empty());
    // 打っただけの形も、no_drop が無ければよい
    let loose = one("", &board);
    assert_eq!(loose.run_from(&start, "S*6f"), hits(&[("x", BLACK, 1)]));
    // 打った駒も、1 度動けば打ったままではない
    assert_eq!(
        linked.run_from(&start, "S*7g 5a5b 7g6f"),
        hits(&[("x", BLACK, 3)])
    );
}

#[test]
fn no_drop_covers_any_own_piece_and_alternations() {
    let start = position(
        &[(1, ". . . . k . . . ."), (9, ". . . . K . . . .")],
        "S",
        BLACK,
    );
    for token in ["*", "[GS]", "S"] {
        let board = grid(&[(6, &format!(". . . {token} . . . . ."))]);
        let linked = one("no_drop: true", &board);
        assert!(
            linked.run_from(&start, "S*6f 5a5b 5i5h").is_empty(),
            "{token}"
        );
    }
    // 自分の駒を求めない升は、打った駒に縛られない
    let board = grid(&[(6, ". . . [!G] . . . . .")]);
    let linked = one("no_drop: true\nfinish: 66", &board);
    assert_eq!(linked.run_from(&start, "S*6f"), hits(&[("x", BLACK, 1)]));
}

#[test]
fn no_drop_ignores_the_opponents_drops() {
    let start = position(
        &[(1, ". . . . k . . . ."), (9, ". . . . K . . . .")],
        "s",
        WHITE,
    );
    let linked = one("no_drop: true", &grid(&[(4, ". . . s . . . . .")]));
    assert_eq!(
        linked.run_from(&start, "S*6d 5i5h"),
        hits(&[("x", BLACK, 2)])
    );
}

/// 領域に打っていない銀が居れば、同じ領域の打った銀は邪魔をしない
#[test]
fn no_drop_needs_one_undropped_witness() {
    let rule = "no_drop: true\nwhere: S in files 5..9";
    let with_own = position(
        &[
            (1, ". . . . k . . . ."),
            (8, ". S . . . . . . ."),
            (9, ". . . . K . . . ."),
        ],
        "S",
        BLACK,
    );
    // 打つ手で初めて照らしても、8八 の銀が証人になる
    assert_eq!(
        one(rule, "").run_from(&with_own, "S*6f"),
        hits(&[("x", BLACK, 1)])
    );
    let without = position(
        &[(1, ". . . . k . . . ."), (9, ". . . . K . . . .")],
        "S*2",
        BLACK,
    );
    let linked = one(rule, "");
    assert!(linked.run_from(&without, "S*6f 5a5b S*7f").is_empty());
    // どちらかが動けば、それが証人になる
    assert_eq!(
        linked.run_from(&without, "S*6f 5a5b S*7f 5b5a 6f6e"),
        hits(&[("x", BLACK, 5)])
    );
}

#[test]
fn no_drop_witness_in_an_or_group() {
    let board = grid(&[(6, ". . ?1:S ?1:S . . . . .")]);
    let start = position(
        &[
            (1, ". . . . k . . . ."),
            (7, ". . S . . . . . ."),
            (9, ". . . . K . . . ."),
        ],
        "S",
        BLACK,
    );
    let linked = one("no_drop: true", &board);
    assert_eq!(
        linked.run_from(&start, "S*6f 5a5b 7g7f"),
        hits(&[("x", BLACK, 3)])
    );
    assert!(linked.run_from(&start, "S*6f 5a5b 5i5h").is_empty());
}

#[test]
fn a_captured_and_retaken_square_is_not_dropped() {
    // 5五 に打った歩が取られ、取り返した銀は打った駒ではない
    let start = position(
        &[
            (1, ". . . . k . . . ."),
            (4, ". . . . p . . . ."),
            (6, ". . . S . . . . ."),
            (9, ". . . . K . . . ."),
        ],
        "P",
        BLACK,
    );
    let linked = one("no_drop: true", &grid(&[(5, ". . . . [PS] . . . .")]));
    let found = linked.run_from(&start, "P*5e 5d5e 6f5e");
    // 後手の歩は歩いて着いたので、後手にも成立する
    assert_eq!(found, hits(&[("x", WHITE, 2), ("x", BLACK, 3)]));
}

// ---- bishop_exchange: ----

/// 先手が仕掛けて次の手で取り返される
const EXCHANGE: &str = "7g7f 3c3d 8h2b+ 3a2b 1g1f 1c1d 2g2f";
/// 先手が仕掛け、1 手挟んでから取り返される (Δ = 3)
const DELAYED: &str = "7g7f 3c3d 8h2b+ 1c1d 1g1f 3a2b 2g2f 9c9d 2f2e";

#[test]
fn bishop_exchange_initiators() {
    for (rule, black, white) in [
        ("self", Some(5), None),
        ("opponent", None, Some(4)),
        ("any", Some(5), Some(4)),
    ] {
        let found = one(&format!("bishop_exchange: {rule}"), "").run(EXCHANGE);
        assert_eq!(side_ply(&found, BLACK), black, "{rule}");
        assert_eq!(side_ply(&found, WHITE), white, "{rule}");
    }
    // 1 枚取っただけでは交換ではない
    assert_eq!(
        black_ply("bishop_exchange: any", "", "7g7f 3c3d 8h2b+ 9c9d 1g1f"),
        None
    );
}

#[test]
fn bishop_exchange_recapture_window() {
    // DELAYED の Δ は 3
    for (within, expected) in [("1", None), ("2", None), ("3", Some(7)), ("any", Some(7))] {
        let rule = format!("bishop_exchange: self, recapture_within {within}");
        assert_eq!(black_ply(&rule, "", DELAYED), expected, "{within}");
    }
    // 書かなければ 3
    assert_eq!(black_ply("bishop_exchange: self", "", DELAYED), Some(7));
}

#[test]
fn bishop_exchange_max_ply() {
    for (max, expected) in [(3, None), (4, Some(5)), (5, Some(5))] {
        let rule = format!("bishop_exchange: self, max_ply {max}");
        assert_eq!(black_ply(&rule, "", EXCHANGE), expected, "{max}");
    }
}

#[test]
fn bishop_exchange_never() {
    let at = |rule: &str, usis: &str| black_ply(&format!("{rule}\nply: min 5"), "", usis);
    assert_eq!(
        at("bishop_exchange: never", "7g7f 3c3d 2g2f 8c8d 1g1f"),
        Some(5)
    );
    assert_eq!(at("bishop_exchange: never", EXCHANGE), None);
    // never の既定は手数の限り無し
    let late = "bishop_exchange: never\nply: min 7";
    assert_eq!(black_ply(late, "", DELAYED), None);
    let near = "bishop_exchange: never, recapture_within 1\nply: min 7";
    assert_eq!(black_ply(near, "", DELAYED), Some(7));
    let early = "bishop_exchange: never, max_ply 3";
    assert_eq!(at(early, EXCHANGE), Some(5));
}

// ---- variant: ----

#[test]
fn variants_are_alternatives_of_one_definition() {
    let linked = one(
        "",
        "--- variant: 四間\nwhere: R in file 6\n--- variant: 三間\nwhere: R in file 7",
    );
    for (usis, index) in [("2h6h", 0), ("2h7h", 1)] {
        let scan = linked.scan_from(
            &Position::hirate(),
            &super::scan_support::encode(usis),
            true,
        );
        let [event] = scan.strategies.events.as_slice() else {
            panic!("{scan:?}");
        };
        assert_eq!((event.ply, event.variant_index), (1, index), "{usis}");
    }
    // 一度成立したら、別の変化に移っても重ねて出さない
    assert_eq!(linked.run("2h6h 3c3d 6h7h"), hits(&[("x", BLACK, 1)]));
}

#[test]
fn the_first_matching_variant_is_reported() {
    let linked = one(
        "",
        "--- variant: a\nwhere: R in files 5..6\n--- variant: b\nwhere: R in files 6..7",
    );
    let scan = linked.scan_from(
        &Position::hirate(),
        &super::scan_support::encode("2h6h"),
        true,
    );
    assert_eq!(scan.strategies.events[0].variant_index, 0);
}

#[test]
fn variants_do_not_mix_their_conditions() {
    // 1 つめの片方と 2 つめの片方だけでは成立しない
    let linked = one(
        "",
        &format!(
            "--- variant: a\n{}\n--- variant: b\n{}",
            grid(&[(6, ". . P P . . . . .")]),
            grid(&[(6, ". . . . . . . P P")])
        ),
    );
    assert!(linked.run("7g7f 3c3d 2g2f").is_empty());
    assert_eq!(linked.run("7g7f 3c3d 6g6f"), hits(&[("x", BLACK, 3)]));
    assert_eq!(linked.run("1g1f 3c3d 2g2f"), hits(&[("x", BLACK, 3)]));
}

#[test]
fn shared_conditions_apply_to_every_variant() {
    let linked = one(
        "where: K in file 5\nply: max 5",
        "--- variant: a\nwhere: R in file 6\nply: min 3\n--- variant: b\nwhere: R in file 7",
    );
    assert_eq!(linked.run("2h6h"), hits(&[]));
    assert_eq!(linked.run("2h6h 3c3d 7g7f"), hits(&[("x", BLACK, 3)]));
    assert_eq!(linked.run("2h7h"), hits(&[("x", BLACK, 1)]));
    assert!(linked.run("6i7h 3c3d 5i6i 8c8d 2h6h").is_empty());
}

#[test]
fn shared_finish_joins_the_variants_own() {
    let linked = one(
        "finish: 28 > 68",
        "--- variant: a\nfinish: 28 > 58\n--- variant: b\nfinish: 28 > 78",
    );
    for (usis, expected) in [("2h6h", 0), ("2h5h", 0), ("2h7h", 1)] {
        let bytes = super::scan_support::encode(usis);
        let scan = linked.scan_from(&Position::hirate(), &bytes, true);
        assert_eq!(scan.strategies.events[0].variant_index, expected, "{usis}");
    }
    assert!(linked.run("2h4h").is_empty());
}
