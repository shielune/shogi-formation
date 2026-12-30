//! 前提の判定と、カタログをまたぐつながり、終局時の照らし方。

use super::super::*;
use super::scan_support::{Linked, encode, hits, one};
use super::{catalog, codes, grid};
use crate::board::{BLACK, Position, WHITE};

/// 自分の歩が 1 升に居るだけの盤面
fn pawn(file: u8, rank: u8) -> String {
    let x = 9 - usize::from(file);
    let row: Vec<&str> = (0..9).map(|i| if i == x { "P" } else { "." }).collect();
    grid(&[(usize::from(rank), &row.join(" "))])
}

fn def(name: &str, headers: &str, body: &str) -> String {
    format!("=== name: {name}\n{headers}\n\n{body}\n")
}

// ---- 前提の後追い ----

#[test]
fn the_shape_waits_for_its_prerequisite() {
    // 後手の形は 8 手目に揃い、前提は 10 手目に成立する
    let strategies = [
        def("late", "requires: gate", &pawn(7, 6)),
        def("gate", "", &pawn(6, 6)),
    ]
    .concat();
    let linked = Linked::parse("", &strategies);
    let moves = "1g1f 1c1d 9g9f 9c9d 2g2f 5a5b 3g3f 3c3d 4g4f 4c4d 5g5f";
    assert_eq!(
        linked.run(moves),
        hits(&[("gate", WHITE, 10), ("late", WHITE, 10)])
    );
}

#[test]
fn a_shape_that_is_gone_when_the_prerequisite_arrives() {
    // 6六歩 が 6五 へ進んだあとに前提が成立しても、もう形は無い
    let strategies = [
        def("late", "requires: gate", &pawn(6, 6)),
        def("gate", "", &pawn(1, 6)),
    ]
    .concat();
    let linked = Linked::parse("", &strategies);
    assert_eq!(
        linked.run("6g6f 3c3d 6f6e 8c8d 1g1f"),
        hits(&[("gate", BLACK, 5)])
    );
    // 残っていれば成立する
    assert_eq!(
        linked.run("6g6f 3c3d 9g9f 8c8d 1g1f"),
        hits(&[("gate", BLACK, 5), ("late", BLACK, 5)])
    );
}

#[test]
fn a_prerequisite_stays_established() {
    // 前提の形が崩れたあとでもよい
    let strategies = [
        def("gate", "", &pawn(6, 6)),
        def("late", "requires: gate", &pawn(1, 6)),
    ]
    .concat();
    let linked = Linked::parse("", &strategies);
    assert_eq!(
        linked.run("6g6f 3c3d 6f6e 8c8d 1g1f"),
        hits(&[("gate", BLACK, 1), ("late", BLACK, 5)])
    );
}

#[test]
fn chains_resolve_in_one_ply_whatever_the_order() {
    let parts = [
        def("a", "", &pawn(7, 6)),
        def("b", "requires: a", "where: K in board"),
        def("c", "requires: b", "where: R in board"),
        def("d", "requires: c, a", "where: B in board"),
    ];
    for order in [[0, 1, 2, 3], [3, 2, 1, 0], [2, 0, 3, 1]] {
        let strategies: String = order.iter().map(|&i| parts[i].as_str()).collect();
        let linked = Linked::parse("", &strategies);
        let mut found = linked.run("2g2f 3c3d 7g7f");
        found.retain(|hit| hit.1 == BLACK);
        assert_eq!(
            found,
            hits(&[
                ("a", BLACK, 3),
                ("b", BLACK, 3),
                ("c", BLACK, 3),
                ("d", BLACK, 3)
            ]),
            "{order:?}"
        );
    }
}

#[test]
fn every_requirement_is_needed() {
    let strategies = [
        def("a", "", &pawn(7, 6)),
        def("b", "", &pawn(2, 6)),
        def("both", "requires: a, b", "where: K in board"),
    ]
    .concat();
    let linked = Linked::parse("", &strategies);
    assert_eq!(linked.run("7g7f"), hits(&[("a", BLACK, 1)]));
    assert_eq!(
        linked.run("7g7f 9c9d 2g2f"),
        hits(&[("a", BLACK, 1), ("b", BLACK, 3), ("both", BLACK, 3)])
    );
}

#[test]
fn a_finish_does_not_wait() {
    // 決め手を指した手に前提が無ければ、後から前提が来ても成立しない
    let strategies = [
        def("gate", "", &pawn(1, 6)),
        def("late", "requires: gate\nfinish: 76", ""),
    ]
    .concat();
    let linked = Linked::parse("", &strategies);
    assert_eq!(linked.run("7g7f 5c5d 1g1f"), hits(&[("gate", BLACK, 3)]));
    assert_eq!(
        linked.run("1g1f 5c5d 7g7f"),
        hits(&[("gate", BLACK, 1), ("late", BLACK, 3)])
    );
}

// ---- 陣営 ----

#[test]
fn requirement_scopes() {
    for (scope, black, white) in [
        ("", false, true),
        ("self.", false, true),
        ("opponent.", true, false),
        ("any.", true, true),
    ] {
        let strategies = [
            def("gate", "", &pawn(7, 6)),
            def(
                "late",
                &format!("requires: {scope}gate"),
                "where: K in board",
            ),
        ]
        .concat();
        // 前提は後手だけに成立する
        let linked = Linked::parse("", &strategies);
        let found = linked.run("2g2f 3c3d 1g1f");
        let has = |side| found.iter().any(|hit| hit.0 == "late" && hit.1 == side);
        assert_eq!((has(BLACK), has(WHITE)), (black, white), "{scope}");
    }
}

#[test]
fn the_opponents_establishment_is_seen_on_the_next_turn() {
    let strategies = [
        def("gate", "", &pawn(7, 6)),
        def("late", "requires: opponent.gate", "where: K in board"),
    ]
    .concat();
    let linked = Linked::parse("", &strategies);
    let moves = "2g2f 3c3d 1g1f";
    assert_eq!(
        linked.run(moves),
        hits(&[("gate", WHITE, 2), ("late", BLACK, 3)])
    );
    // 毎手両方を照らすなら、その手のうちに見える
    assert_eq!(
        linked.run_both_sides(moves),
        hits(&[("gate", WHITE, 2), ("late", BLACK, 2)])
    );
}

#[test]
fn excludes_block_for_good() {
    let strategies = [
        def("stop", "", &pawn(7, 6)),
        def("x", "excludes: stop", &pawn(2, 6)),
    ]
    .concat();
    let linked = Linked::parse("", &strategies);
    assert_eq!(
        linked.run("2g2f 9c9d 7g7f"),
        hits(&[("x", BLACK, 1), ("stop", BLACK, 3)])
    );
    assert_eq!(
        linked.run("7g7f 9c9d 7f7e 9d9e 2g2f"),
        hits(&[("stop", BLACK, 1)])
    );
}

#[test]
fn excludes_see_the_same_ply() {
    // 同じ手で両方の形が揃えば、除外の相手が先に成立する
    for order in [[0, 1], [1, 0]] {
        let parts = [
            def("stop", "", &pawn(7, 6)),
            def("x", "excludes: stop", &pawn(7, 6)),
        ];
        let strategies: String = order.iter().map(|&i| parts[i].as_str()).collect();
        let linked = Linked::parse("", &strategies);
        assert_eq!(linked.run("7g7f"), hits(&[("stop", BLACK, 1)]));
    }
}

#[test]
fn excludes_scopes() {
    for (scope, black) in [("self.", true), ("opponent.", false), ("any.", false)] {
        let strategies = [
            def("stop", "", &pawn(7, 6)),
            def("x", &format!("excludes: {scope}stop"), &pawn(2, 6)),
        ]
        .concat();
        let linked = Linked::parse("", &strategies);
        let found = linked.run("9g9f 3c3d 2g2f");
        assert_eq!(
            found.contains(&hits(&[("x", BLACK, 3)])[0]),
            black,
            "{scope}"
        );
    }
}

// ---- カタログをまたぐ ----

#[test]
fn strategies_require_castles_and_back() {
    let castles = [
        def("囲い", "", &pawn(9, 6)),
        def("次の囲い", "requires: strategy:戦法", "where: K in board"),
    ]
    .concat();
    let strategies = [
        def("戦法", "requires: castle:囲い", &pawn(7, 6)),
        def("除く", "excludes: castle:囲い", &pawn(7, 6)),
    ]
    .concat();
    let linked = Linked::parse(&castles, &strategies);
    // 囲い → 戦法 → 次の囲い が 1 手のうちにつながる
    assert_eq!(
        linked.run("9g9f 3c3d 7g7f"),
        hits(&[
            ("囲い", BLACK, 1),
            ("次の囲い", BLACK, 3),
            ("除く", WHITE, 2),
            ("戦法", BLACK, 3)
        ])
    );
}

#[test]
fn the_same_name_in_both_catalogs() {
    let castles = def("同名", "", &pawn(9, 6));
    let strategies = [
        def("同名", "", &pawn(7, 6)),
        def("a", "requires: castle:同名", "where: K in board"),
        def("b", "requires: strategy:同名", "where: K in board"),
        def("c", "requires: 同名", "where: K in board"),
    ]
    .concat();
    let linked = Linked::parse(&castles, &strategies);
    let mut found = linked.run("9g9f 5c5d 7g7f");
    found.retain(|hit| hit.0.is_ascii());
    assert_eq!(
        found,
        hits(&[("a", BLACK, 1), ("b", BLACK, 3), ("c", BLACK, 3)])
    );
}

#[test]
fn references_resolve_through_aliases_and_ids() {
    for target in ["門", "もん", "mon"] {
        let strategies = [
            def("門", "id: mon\naliases: もん", &pawn(7, 6)),
            def("x", &format!("requires: {target}"), &pawn(2, 6)),
        ]
        .concat();
        let linked = Linked::parse("", &strategies);
        assert_eq!(
            linked.run("2g2f 9c9d 7g7f"),
            hits(&[("門", BLACK, 3), ("x", BLACK, 3)]),
            "{target}"
        );
    }
}

#[test]
fn def_ids_span_both_catalogs() {
    // 分類の節も番号を取る
    let castles = [def("A", "group: true", ""), def("B", "", &pawn(9, 6))].concat();
    let linked = Linked::parse(&castles, &def("C", "", &pawn(7, 6)));
    let names: Vec<&str> = linked
        .engine
        .definitions()
        .iter()
        .map(|d| d.name.as_str())
        .collect();
    assert_eq!(names, ["A", "B", "C"]);
    assert_eq!(linked.engine.def_id(CatalogKind::Strategy, "C"), Some(2));
    assert_eq!(linked.engine.def_id(CatalogKind::Castle, "C"), None);
    let scan = linked.scan_from(&Position::hirate(), &encode("7g7f 5c5d 9g9f"), true);
    assert_eq!(scan.castles.events[0].def_id, 1);
    assert_eq!(scan.strategies.events[0].def_id, 2);
}

// ---- コンパイル ----

fn reject(castles: &str, strategies: &str) -> Vec<Code> {
    let found = LinkedEngine::compile(
        &catalog(CatalogKind::Castle, castles),
        &catalog(CatalogKind::Strategy, strategies),
    )
    .expect_err("must be rejected");
    codes(&found)
}

#[test]
fn compile_rejects_errors() {
    let castle = def("c", "", &pawn(9, 6));
    let dangling = def("x", "requires: castle:無い", &pawn(7, 6));
    assert_eq!(reject(&castle, &dangling), [Code::E006]);
    let cycle = def("c", "requires: strategy:x", &pawn(9, 6));
    let back = def("x", "excludes: castle:c", &pawn(7, 6));
    assert_eq!(reject(&cycle, &back), [Code::E007]);
    let group = def("g", "group: true", "");
    let gated = def("x", "requires: castle:g", &pawn(7, 6));
    assert_eq!(reject(&group, &gated), [Code::E008]);
    let late = def("c", "ply: min 20", &pawn(9, 6));
    let early = def("x", "requires: castle:c\nply: max 10", &pawn(7, 6));
    assert_eq!(reject(&late, &early), [Code::E016]);
}

#[test]
fn compile_rejects_swapped_catalogs() {
    let castle = catalog(CatalogKind::Castle, &def("c", "", &pawn(9, 6)));
    let strategy = catalog(CatalogKind::Strategy, &def("x", "", &pawn(7, 6)));
    assert!(LinkedEngine::compile(&strategy, &castle).is_err());
}

#[test]
fn compile_keeps_warnings() {
    let engine = one("unmoved: R 55\nwhere: K in board", "").engine;
    assert_eq!(codes(engine.warnings()), [Code::W002]);
}

#[test]
fn an_empty_engine_scans() {
    let linked = Linked::parse("", "");
    let scan = linked.scan_from(&Position::hirate(), &encode("7g7f 3c3d"), true);
    assert_eq!(scan.legal_plies, 2);
    assert!(scan.castles.events.is_empty() && scan.strategies.events.is_empty());
}

#[test]
fn more_than_one_queue_word() {
    // 待ち行列は 64 件ごとの語。鎖が語をまたいでも 1 手で流れる
    let count = 150;
    let strategies: String = (0..count)
        .map(|i| {
            let gate = match i {
                0 => String::new(),
                _ => format!("requires: d{}", i - 1),
            };
            def(&format!("d{i}"), &gate, &pawn(7, 6))
        })
        .collect();
    let linked = Linked::parse("", &strategies);
    let found = linked.run("7g7f");
    assert_eq!(found.len(), count);
    assert!(found.iter().all(|hit| hit.2 == 1));
}

// ---- 局の区切り ----

#[test]
fn games_without_a_legal_move_establish_nothing() {
    let linked = Linked::parse(
        &def("c", "evaluate: game_end\nigyoku: true", ""),
        &def("x", "where: K in board", ""),
    );
    for usis in ["", "5e5d", "7g7e 3c3d"] {
        let scan = linked.scan_from(&Position::hirate(), &encode(usis), true);
        assert_eq!(scan, GameScan::default(), "{usis}");
    }
}

#[test]
fn an_illegal_move_ends_the_game() {
    let linked = one("", &pawn(2, 6));
    let scan = linked.scan_from(&Position::hirate(), &encode("7g7f 3c3d 5e5d 2g2f"), true);
    assert_eq!(scan.legal_plies, 2);
    assert!(scan.strategies.events.is_empty());
}

#[test]
fn a_partial_last_move_is_ignored() {
    let linked = one("", &pawn(7, 6));
    let mut usis = encode("7g7f 3c3d");
    usis.truncate(8);
    let scan = linked.engine.scan_game(&usis, ScanOptions::default());
    assert_eq!(scan.legal_plies, 1);
}

#[test]
fn games_do_not_leak_into_each_other() {
    let strategies = [
        def("gate", "", &pawn(2, 6)),
        def("x", "requires: gate", &pawn(7, 6)),
    ]
    .concat();
    let linked = Linked::parse("", &strategies);
    assert_eq!(linked.run("2g2f"), hits(&[("gate", BLACK, 1)]));
    assert!(linked.run("7g7f").is_empty());
}

// ---- 終局時 ----

const IGYOKU: &str = "=== name: 居玉\nrole: fallback\nevaluate: game_end\nigyoku: true\n";

#[test]
fn game_end_records_the_last_ply_or_the_outbreak() {
    let linked = Linked::parse(IGYOKU, "");
    assert_eq!(
        linked.run("7g7f 3c3d 2g2f"),
        hits(&[("居玉", BLACK, 3), ("居玉", WHITE, 3)])
    );
    // 5 手目に銀が取られる
    let opened = "7g7f 3c3d 8h2b+ 8c8d 2b3a 4a3a 5i4h";
    assert_eq!(
        linked.run(opened),
        hits(&[("居玉", BLACK, 5), ("居玉", WHITE, 5)])
    );
    assert_eq!(linked.run("5i4h 3c3d"), hits(&[("居玉", WHITE, 2)]));
}

#[test]
fn fallback_castles_yield_to_any_other() {
    let castles = [IGYOKU.to_string(), def("囲い", "", &pawn(9, 6))].concat();
    let linked = Linked::parse(&castles, &def("戦法", "", &pawn(7, 6)));
    // 先手だけが囲った。戦法の成立は関わらない
    assert_eq!(
        linked.run("9g9f 3c3d 1g1f"),
        hits(&[("囲い", BLACK, 1), ("居玉", WHITE, 3), ("戦法", WHITE, 2)])
    );
}

#[test]
fn transitional_castles_also_suppress_the_fallback() {
    let castles = [
        IGYOKU.to_string(),
        def("経過", "role: transitional", &pawn(9, 6)),
    ]
    .concat();
    let linked = Linked::parse(&castles, "");
    assert_eq!(
        linked.run("9g9f"),
        hits(&[("経過", BLACK, 1), ("居玉", WHITE, 1)])
    );
}

#[test]
fn a_fallback_does_not_suppress_a_fallback() {
    let castles = [
        IGYOKU.to_string(),
        def(
            "代替",
            "role: fallback\nevaluate: game_end",
            "where: K in board",
        ),
    ]
    .concat();
    let linked = Linked::parse(&castles, "");
    assert_eq!(linked.run("7g7f").len(), 4);
}

#[test]
fn game_end_castles_suppress_the_fallback_wherever_they_are_written() {
    let ending = def("終局の囲い", "evaluate: game_end", &pawn(9, 6));
    for castles in [
        [IGYOKU.to_string(), ending.clone()].concat(),
        [ending, IGYOKU.to_string()].concat(),
    ] {
        let linked = Linked::parse(&castles, "");
        assert_eq!(
            linked.run("9g9f 3c3d"),
            hits(&[("終局の囲い", BLACK, 2), ("居玉", WHITE, 2)])
        );
    }
}

/// 終局時の囲いが代替の囲いを待つと、代替が先に成立して両方が出てしまう
#[test]
fn a_game_end_castle_cannot_wait_for_the_fallback() {
    let ending = |gate: &str| {
        let castle = def(
            "終局の囲い",
            &format!("{gate}\nevaluate: game_end"),
            &pawn(9, 6),
        );
        [IGYOKU.to_string(), castle].concat()
    };
    let other = def("戦法", "", &pawn(7, 6));
    for gate in [
        "requires: 居玉",
        "requires: opponent.居玉",
        "requires: any.居玉",
        "excludes: 居玉",
        "excludes: opponent.居玉",
    ] {
        assert_eq!(reject(&ending(gate), &other), [Code::E007], "{gate}");
    }
    // 間に戦法を挟んでも同じ
    for gate in ["requires", "excludes"] {
        let between = def(
            "間",
            &format!("{gate}: castle:居玉\nevaluate: game_end"),
            &pawn(9, 6),
        );
        let castles = ending("requires: strategy:間");
        assert_eq!(reject(&castles, &between), [Code::E007], "{gate}");
    }
    let found = LinkedEngine::compile(
        &catalog(CatalogKind::Castle, &ending("requires: 居玉")),
        &catalog(CatalogKind::Strategy, &other),
    )
    .unwrap_err();
    assert_eq!(found[0].definition.as_deref(), Some("終局の囲い"));
    assert!(found[0].message.contains("fallback castle \"居玉\""));
}

/// 囲いでない定義や、代替の囲いどうしなら待ってよい
#[test]
fn others_may_wait_for_the_fallback() {
    let castles = [
        def(
            "代替",
            "role: fallback\nevaluate: game_end\nrequires: 居玉",
            "where: K in board",
        ),
        IGYOKU.to_string(),
    ]
    .concat();
    let strategy = def(
        "戦法",
        "requires: castle:居玉\nevaluate: game_end",
        &pawn(7, 6),
    );
    let linked = Linked::parse(&castles, &strategy);
    assert_eq!(
        linked.run("7g7f"),
        hits(&[
            ("代替", BLACK, 1),
            ("代替", WHITE, 1),
            ("居玉", BLACK, 1),
            ("居玉", WHITE, 1),
            ("戦法", BLACK, 1),
        ])
    );
}

/// 毎手の代替の囲いは抑えられない普通の定義なので、待ってよい。居玉はそれでも最後に見る
#[test]
fn waiting_for_an_on_move_fallback_keeps_the_suppression() {
    let castles = [
        IGYOKU.to_string(),
        def("代替", "role: fallback", &pawn(7, 6)),
        def(
            "終局の囲い",
            "requires: 代替\nevaluate: game_end",
            &pawn(7, 6),
        ),
    ]
    .concat();
    let linked = Linked::parse(&castles, "");
    assert_eq!(
        linked.run("7g7f"),
        hits(&[
            ("終局の囲い", BLACK, 1),
            ("代替", BLACK, 1),
            ("居玉", WHITE, 1),
        ])
    );
}

#[test]
fn game_end_ignores_shapes_seen_on_the_way() {
    // 途中で崩れた形は、終局時には無い
    let linked = one("evaluate: game_end", &pawn(7, 6));
    assert!(linked.run("7g7f 9c9d 7f7e").is_empty());
    assert_eq!(linked.run("7g7f 9c9d 1g1f"), hits(&[("x", BLACK, 3)]));
}

#[test]
fn game_end_chains_and_gates() {
    let strategies = [
        def(
            "last",
            "requires: mid\nevaluate: game_end",
            "where: K in board",
        ),
        def(
            "mid",
            "requires: first\nevaluate: game_end",
            "where: K in board",
        ),
        def("first", "", &pawn(7, 6)),
        // 終局時の定義を前提にする毎手の定義は、照らす機会が無い
        def("never", "requires: mid", "where: K in board"),
    ]
    .concat();
    let linked = Linked::parse("", &strategies);
    assert_eq!(
        linked.run("7g7f 9c9d"),
        hits(&[("first", BLACK, 1), ("last", BLACK, 2), ("mid", BLACK, 2)])
    );
}

#[test]
fn game_end_uses_the_final_ply_for_its_window() {
    let rule = "evaluate: game_end\nwhere: K in board\nply: max 2";
    let linked = one(rule, "");
    assert_eq!(linked.run("7g7f 3c3d").len(), 2);
    assert!(linked.run("7g7f 3c3d 2g2f").is_empty());
}

#[test]
fn an_on_move_fallback_is_a_plain_definition() {
    let castles = [
        def("囲い", "", &pawn(9, 6)),
        def("代替", "role: fallback", &pawn(7, 6)),
    ]
    .concat();
    let linked = Linked::parse(&castles, "");
    assert_eq!(
        linked.run("9g9f 5c5d 7g7f"),
        hits(&[("囲い", BLACK, 1), ("代替", BLACK, 3)])
    );
}

// ---- 照らす陣営 ----

#[test]
fn mover_only_waits_for_the_turn() {
    // 先手の手で揃った「相手の歩が 3四 に居る」は、後手の番に見える
    let board = grid(&[(4, ". . . . . . p . .")]);
    let linked = one("", &board);
    assert_eq!(linked.run("7g7f 9c9d"), hits(&[("x", WHITE, 2)]));
    assert_eq!(linked.run_both_sides("7g7f 9c9d"), hits(&[("x", WHITE, 1)]));
}

#[test]
fn a_shape_that_only_lived_on_the_other_turn() {
    // ▲2四歩 で「自分の歩の頭に相手の歩」が後手にでき、△同歩 で消える
    let board = grid(&[(6, ". p . . . . . . ."), (7, ". P . . . . . . .")]);
    let linked = one("", &board);
    let moves = "2g2f 8c8d 2f2e 8d8e 2e2d 2c2d";
    assert!(linked.run(moves).is_empty());
    assert_eq!(linked.run_both_sides(moves), hits(&[("x", WHITE, 5)]));
}

#[test]
fn scan_options_default_to_the_mover() {
    assert!(ScanOptions::default().mover_only);
}
