//! 検出の並びと、代表の札。

use super::super::*;
use super::grid;
use super::scan_support::{Linked, encode, position};
use crate::board::{BLACK, Position, WHITE};

/// `(名前, ヘッダ)` の列を、どれも `where: K in board` だけの定義にする
fn defs(list: &[(&str, &str)]) -> String {
    list.iter()
        .map(|(name, headers)| format!("=== name: {name}\n{headers}\nwhere: K in board\n\n"))
        .collect()
}

fn names(linked: &Linked, events: &[DetectionEvent]) -> Vec<String> {
    events.iter().map(|event| linked.hit(event).0).collect()
}

/// 先手が 1 手指した局の、`kind` のカタログの検出の順と、代表の順
fn orders(kind: CatalogKind, list: &[(&str, &str)]) -> (Vec<String>, Vec<String>) {
    let linked = match kind {
        CatalogKind::Castle => Linked::parse(&defs(list), ""),
        CatalogKind::Strategy => Linked::parse("", &defs(list)),
    };
    let scan = linked.scan_from(&Position::hirate(), &encode("7g7f 3c3d 2g2f"), true);
    let scan = match kind {
        CatalogKind::Castle => scan.castles,
        CatalogKind::Strategy => scan.strategies,
    };
    let ranking = linked.engine.ranking(kind);
    let ranked = ranking.rank_main_tags(&scan.events, BLACK);
    assert_eq!(scan.main_tags[0], ranked.first().copied());
    assert_eq!(
        scan.main_tags[0],
        ranking.select_main_tag(&scan.events, BLACK)
    );
    let black: Vec<DetectionEvent> = scan
        .events
        .iter()
        .filter(|event| event.side == BLACK)
        .copied()
        .collect();
    (names(&linked, &black), names(&linked, &ranked))
}

fn ranked(kind: CatalogKind, list: &[(&str, &str)]) -> Vec<String> {
    orders(kind, list).1
}

#[test]
fn refinement_supersedes() {
    let list = [("四間飛車", ""), ("藤井システム", "refines: 四間飛車")];
    assert_eq!(ranked(CatalogKind::Strategy, &list), ["藤井システム"]);
}

#[test]
fn refinement_supersedes_transitively() {
    let list = [
        ("a", ""),
        ("b", "refines: a"),
        ("c", "refines: b"),
        ("z", ""),
    ];
    assert_eq!(ranked(CatalogKind::Strategy, &list), ["c", "z"]);
}

#[test]
fn refinement_skips_a_missing_middle() {
    // b は成立しないが、c は a に取って代わる
    let list = [
        ("a", ""),
        ("b", "refines: a\nply: min 50"),
        ("c", "refines: b"),
    ];
    assert_eq!(ranked(CatalogKind::Strategy, &list), ["c"]);
}

#[test]
fn refinement_beats_role() {
    // 取って代わるかは、役割より先に決まる
    let list = [("a", ""), ("b", "role: motif\nrefines: a")];
    assert_eq!(ranked(CatalogKind::Strategy, &list), ["b"]);
}

#[test]
fn refinement_with_many_parents() {
    let list = [("a", ""), ("b", ""), ("c", "refines: a, b"), ("d", "")];
    assert_eq!(ranked(CatalogKind::Strategy, &list), ["c", "d"]);
}

#[test]
fn belongs_to_and_requires_do_not_supersede() {
    let list = [("a", ""), ("b", "belongs_to: a\nrequires: a")];
    assert_eq!(ranked(CatalogKind::Strategy, &list), ["a", "b"]);
}

#[test]
fn strategy_roles() {
    let list = [("a", "role: motif"), ("b", "")];
    assert_eq!(ranked(CatalogKind::Strategy, &list), ["b", "a"]);
}

#[test]
fn castle_roles() {
    let list = [
        ("a", "role: fallback"),
        ("b", "role: transitional"),
        ("c", "role: complete"),
    ];
    assert_eq!(ranked(CatalogKind::Castle, &list), ["c", "b", "a"]);
}

#[test]
fn role_beats_depth() {
    let list = [
        ("a", ""),
        ("m", "role: motif"),
        ("n", "role: motif\nrefines: m"),
    ];
    assert_eq!(ranked(CatalogKind::Strategy, &list), ["a", "n"]);
}

#[test]
fn depth_beats_ply() {
    // d は深さ 2 で 3 手目、a は深さ 0 で 1 手目
    let list = [
        ("a", ""),
        ("b", "ply: min 50"),
        ("c", "refines: b\nply: min 50"),
        ("d", "refines: c\nply: min 3"),
    ];
    assert_eq!(ranked(CatalogKind::Strategy, &list), ["d", "a"]);
}

#[test]
fn depth_is_the_longest_way_down() {
    // x は根へ直に着く道と、2 段の道を持つ。y は 1 段だけ
    let list = [
        ("r", "ply: min 50"),
        ("s", "refines: r\nply: min 50"),
        ("x", "refines: r, s"),
        ("a", "refines: r"),
    ];
    assert_eq!(ranked(CatalogKind::Strategy, &list), ["x", "a"]);
}

#[test]
fn ply_beats_id() {
    let list = [("a", "ply: min 3"), ("z", "")];
    assert_eq!(ranked(CatalogKind::Strategy, &list), ["z", "a"]);
}

#[test]
fn ids_break_ties_by_bytes() {
    let list = [
        ("い", "id: b"),
        ("ろ", "id: a10"),
        ("は", "id: a9"),
        ("に", "id: a-1"),
    ];
    assert_eq!(
        ranked(CatalogKind::Strategy, &list),
        ["に", "ろ", "は", "い"]
    );
}

#[test]
fn events_are_chronological_and_complete() {
    let (events, tags) = orders(
        CatalogKind::Strategy,
        &[
            ("late", "ply: min 3"),
            ("motif", "role: motif"),
            ("base", ""),
            ("fine", "refines: base"),
        ],
    );
    // 取って代わられた base も、並びには残る
    assert_eq!(events, ["fine", "base", "motif", "late"]);
    assert_eq!(tags, ["fine", "late", "motif"]);
}

#[test]
fn tags_are_chosen_per_side() {
    // 後手だけが詳しいほうを満たす
    let base = "=== name: 振り飛車\nwhere: R in files 5..9\n\n";
    let fine = "=== name: 四間飛車\nrefines: 振り飛車\nwhere: R in file 6\n\n";
    let linked = Linked::parse("", &[base, fine].concat());
    let scan = linked.scan_from(&Position::hirate(), &encode("2h5h 8b4b"), true);
    let tag =
        |side: u8| scan.strategies.main_tags[usize::from(side)].map(|event| linked.hit(&event).0);
    assert_eq!(tag(BLACK).as_deref(), Some("振り飛車"));
    assert_eq!(tag(WHITE).as_deref(), Some("四間飛車"));
}

#[test]
fn no_events_no_tag() {
    let linked = Linked::parse("", "=== name: x\nwhere: R in file 9\n");
    let scan = linked.scan_from(&Position::hirate(), &encode("7g7f"), true);
    assert_eq!(scan.strategies.main_tags, [None, None]);
    let ranking = linked.engine.ranking(CatalogKind::Strategy);
    assert!(ranking.rank_main_tags(&[], BLACK).is_empty());
}

#[test]
fn catalogs_are_ranked_apart() {
    let castles = "=== name: c\nwhere: K in board\n";
    let linked = Linked::parse(castles, "=== name: s\nwhere: K in board\n");
    let scan = linked.scan_from(&Position::hirate(), &encode("7g7f"), true);
    assert_eq!(scan.castles.main_tags[0].unwrap().def_id, 0);
    assert_eq!(scan.strategies.main_tags[0].unwrap().def_id, 1);
}

#[test]
fn the_real_mino_family() {
    let castles = [
        "=== name: 片美濃囲い\n\n".to_string(),
        grid(&[
            (7, ". . . . . . P P ."),
            (8, ". . . . [!GS] _ S K ."),
            (9, ". . . . . G _ N ."),
        ]),
        "\n=== name: 美濃囲い\nbelongs_to: 片美濃囲い\nrefines: 片美濃囲い\nrequires: 片美濃囲い\n\n"
            .to_string(),
        grid(&[
            (7, ". . . . . . P P ."),
            (8, ". . . . G _ S K ."),
            (9, ". . . . _ G _ N ."),
        ]),
    ]
    .concat();
    let linked = Linked::parse(&castles, "");
    // 5八金 を後に指す。片美濃が先に成立し、代表は美濃になる
    let start = position(
        &[
            (1, ". . . . k . . . ."),
            (7, ". . . . . . P P ."),
            (8, ". . . . . . S . ."),
            (9, ". . . G . G K N ."),
        ],
        "",
        BLACK,
    );
    let scan = linked.scan_from(&start, &encode("3i2h 5a5b 6i5h"), true);
    assert_eq!(
        names(&linked, &scan.castles.events),
        ["片美濃囲い", "美濃囲い"]
    );
    let tag = scan.castles.main_tags[0].unwrap();
    assert_eq!((linked.hit(&tag).0.as_str(), tag.ply), ("美濃囲い", 3));
}
