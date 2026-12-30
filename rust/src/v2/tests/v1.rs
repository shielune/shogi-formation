//! v1 の読み込みと書き換え (docs/dsl-v2.md §7.3)。

use super::super::*;
use super::{codes, grid, listing};

fn import(kind: CatalogKind, text: &str) -> V1Import {
    parse_v1_to_ir(text, kind, V1Options::default())
        .unwrap_or_else(|found| panic!("{text}\n{}", listing(&found)))
}

/// 戦法 1 つを書き換えた v2 の本文と、助言の種類
fn migrated(headers: &str, rows: &[(usize, &str)]) -> (String, Vec<AdvisoryKind>) {
    let import = import(
        CatalogKind::Strategy,
        &format!("=== name: A\n{headers}\n{}", grid(rows)),
    );
    let text = format_v2_entry(&import.catalog.entries[0], CatalogKind::Strategy)
        .unwrap_or_else(|error| panic!("{error}"));
    let kinds = import.advisories.iter().map(|a| a.kind).collect();
    (text, kinds)
}

#[track_caller]
fn header(v1: &str, v2: &str, advisories: &[AdvisoryKind]) {
    let (text, kinds) = migrated(v1, &[]);
    let expected = if v2.is_empty() {
        "=== name: A\n".to_string()
    } else {
        format!("=== name: A\n{v2}\n")
    };
    assert_eq!(text, expected, "{v1}");
    assert_eq!(kinds, advisories, "{v1}");
}

#[test]
fn headers_are_rewritten() {
    use AdvisoryKind::{
        BishopExchangeUnbounded, IgyokuGameEnd, MultipleVisited, PriorityDropped,
        TautologicalVisited, UnresolvedParent,
    };
    for (v1, v2, advisories) in [
        ("side: ibisha", "where: R in files 1..4", &[][..]),
        ("side: furibisha", "where: R in files 5..9", &[]),
        ("side: either", "", &[]),
        ("opponent_style: ibisha", "where: r in files 6..9", &[]),
        ("opponent_style: furibisha", "where: r in files 1..5", &[]),
        ("opponent_style: either", "", &[]),
        ("board: B +R", "where: B in board\nwhere: +R in board", &[]),
        ("hand: B*2\nopponent_hand: R", "hand: B*2 r", &[]),
        ("visited: R 6 8", "path: R 68", &[]),
        ("visited: +R 2 4", "path: +R 24", &[]),
        ("visited: R 2 8", "", &[TautologicalVisited]),
        (
            "visited: S 5 7\nvisited: S 6 6",
            "path: S 57\npath: S 66",
            &[MultipleVisited],
        ),
        ("unmoved: K 5 9", "unmoved: K 59", &[]),
        (
            "igyoku: true",
            "evaluate: game_end\nigyoku: true",
            &[IgyokuGameEnd],
        ),
        ("igyoku: false", "igyoku: false", &[]),
        ("evaluate_at_game_end: true", "evaluate: game_end", &[]),
        (
            "igyoku: true\nevaluate_at_game_end: false",
            "igyoku: true",
            &[],
        ),
        (
            "bishop_exchange: self",
            "bishop_exchange: self, recapture_within any",
            &[BishopExchangeUnbounded],
        ),
        (
            "bishop_exchange: true",
            "bishop_exchange: any, recapture_within any",
            &[BishopExchangeUnbounded],
        ),
        ("bishop_exchange: never", "bishop_exchange: never", &[]),
        (
            "finish: 8 8 > 3 3 + x P, 7 7 打",
            "finish: 88 > 33 + x P, 77 drop",
            &[],
        ),
        (
            "finish: 3 8\nfinish: 2 4 x [!bR]",
            "finish: 38, 24 x [!BR]",
            &[],
        ),
        ("priority: -10", "", &[PriorityDropped]),
        ("priority: 0", "", &[]),
        ("description: 説明", "note: 説明", &[]),
        ("ply: 10", "ply: 10", &[]),
        ("ply: max 10", "ply: max 10", &[]),
        ("ply: min 5, max 10", "ply: min 5, max 10", &[]),
        ("no_drop: true", "no_drop: true", &[]),
        ("aliases: B, C", "aliases: B, C", &[]),
        ("parent: 居ない", "belongs_to: 居ない", &[UnresolvedParent]),
        // 2 度書いたヘッダは後のものが勝つ
        (
            "side: ibisha\nside: either\naliases: B\naliases: C",
            "aliases: C",
            &[],
        ),
    ] {
        header(v1, v2, advisories);
    }
}

#[test]
fn or_cells_become_named_groups() {
    let (text, advisories) = migrated(
        "",
        &[
            (6, ". . P ?P ?P . . . ."),
            (7, ". P S ?[SG] . . . . ."),
            (8, "?r . ?[GS] . . . . . ."),
        ],
    );
    let expected = grid(&[
        (6, ". . P ?1:P ?1:P . . . ."),
        (7, ". P S ?2:[SG] . . . . ."),
        // 1 升だけの `?r` は駒をそのまま書くのと同じ
        (8, "r . ?2:[SG] . . . . . ."),
    ]);
    assert_eq!(text, format!("=== name: A\n\n{expected}"));
    assert_eq!(advisories, [AdvisoryKind::OrGroupIsRectangle]);
}

#[test]
fn parents_split_by_what_they_are() {
    let body = grid(&[(8, ". . . . . . . R .")]);
    let other = grid(&[(8, ". . . . . . G S .")]);
    let text = format!(
        "=== name: 根\n{body}\n=== name: 群\ncategory: true\nparent: 根\nside: ibisha\n\n\
         === name: 甲\naliases: 子\nparent: 群\n{body}\n=== name: 乙\nparent: 子\n{body}\n\
         === name: 丙\nparent: 根\n{other}"
    );
    let import = import(CatalogKind::Strategy, &text);
    let formation = |i: usize| {
        import.catalog.entries[i]
            .formation()
            .unwrap_or_else(|| panic!("entry {i} is a group"))
    };
    assert_eq!(import.catalog.entries[1].belongs_to(), ["根"]);
    assert!(import.catalog.entries[1].formation().is_none());
    assert_eq!(formation(2).belongs_to, ["群"]);
    assert_eq!(
        (formation(2).refines.len(), formation(2).requires.len()),
        (0, 0)
    );
    // 別名で書いた親も引ける
    assert_eq!(formation(3).belongs_to, ["子"]);
    assert_eq!(formation(3).refines, ["子"]);
    assert_eq!(
        formation(3).requires,
        [RefPredicateIR {
            side: SideScope::Own,
            kind: CatalogKind::Strategy,
            target: "子".to_string(),
        }]
    );
    let advisories: Vec<(AdvisoryKind, &str)> = import
        .advisories
        .iter()
        .map(|a| (a.kind, a.definition.as_str()))
        .collect();
    assert_eq!(
        advisories,
        [
            (AdvisoryKind::SideOnCategoryDropped, "群"),
            (AdvisoryKind::GateThroughCategory, "甲"),
            (AdvisoryKind::RequiresReview, "丙"),
        ]
    );
    assert!(
        import.advisories[2]
            .message
            .contains("contradicts this shape at 28")
    );
    assert_eq!(validate_catalog(&import.catalog, Some(&import.spans)), []);
}

#[test]
fn igyoku_castle_becomes_the_fallback() {
    let text = format!("=== name: 居玉\nigyoku: true\n\n{}", grid(&[]));
    let import = import(CatalogKind::Castle, &text);
    let text = format_v2_entry(&import.catalog.entries[0], CatalogKind::Castle);
    assert_eq!(
        text.as_deref(),
        Ok("=== name: 居玉\nrole: fallback\nevaluate: game_end\nigyoku: true\n")
    );
}

#[test]
fn single_definitions_ask_the_caller_about_the_parent() {
    let text = format!(
        "=== name: A\nparent: P\n{}",
        grid(&[(9, "K . . . . . . . .")])
    );
    for (kind, requires, advisories) in [
        (V1ParentKind::Category, 0, 0),
        (V1ParentKind::Definition, 1, 0),
        (V1ParentKind::Unknown, 0, 1),
    ] {
        let import = parse_v1_single(&text, CatalogKind::Castle, V1Options::default(), |name| {
            assert_eq!(name, "P");
            kind
        })
        .unwrap_or_else(|found| panic!("{}", listing(&found)));
        let formation = import.entry.formation().map(|f| f.requires.len());
        assert_eq!(formation, Some(requires));
        assert_eq!(import.entry.belongs_to(), ["P"]);
        assert_eq!(import.advisories.len(), advisories);
    }
    let two = format!("{text}\n{text}");
    let options = V1Options::default();
    let found = parse_v1_single(&two, CatalogKind::Castle, options, |_| {
        V1ParentKind::Unknown
    });
    assert!(found.is_err());
}

#[test]
fn v1_syntax_is_kept_strict() {
    let board = grid(&[(9, "K . . . . . . . .")]);
    for (bad, code) in [
        (
            format!("=== name: A\nwhere: R in board\n{board}"),
            Code::E000,
        ),
        (format!("=== name: A\nside: x\n{board}"), Code::E000),
        (format!("=== name: A\nvisited: R 28\n{board}"), Code::E000),
        (format!("=== name: A\nhand: B*0\n{board}"), Code::E000),
        (format!("=== name: A\npriority: 1.5\n{board}"), Code::E000),
        (
            format!("=== name: A\nfinish: 3 3 打 x P\n{board}"),
            Code::E009,
        ),
        (
            format!("=== name: A\nigyoku: true\nigyoku: false\n{board}"),
            Code::E012,
        ),
        ("=== name: A\n".to_string(), Code::E000),
        ("=== title: A\n".to_string(), Code::E000),
        (format!("ply: 3\n=== name: A\n{board}"), Code::E000),
        (
            "=== name: A\ncategory: true\nply: 3\n".to_string(),
            Code::E011,
        ),
        (format!("=== name: A\ncategory: true\n{board}"), Code::E011),
        (
            format!("=== name: A\n{}", grid(&[(9, "~ . . . . . . . .")])),
            Code::E000,
        ),
        (
            format!("=== name: A\n{}", grid(&[(9, "[gs] . . . . . . . .")])),
            Code::E000,
        ),
        (
            format!("=== name: A\n{}", grid(&[(9, "?* ?* . . . . . . .")])),
            Code::E000,
        ),
        (
            format!("=== name: A\n{}", grid(&[(9, "?1:G ?1:G . . . . . . .")])),
            Code::E000,
        ),
        (
            format!("=== name: A\n{}", grid(&[(9, "[Gs] . . . . . . . .")])),
            Code::E015,
        ),
    ] {
        let found = parse_v1_to_ir(&bad, CatalogKind::Strategy, V1Options::default())
            .err()
            .unwrap_or_default();
        assert_eq!(codes(&found), [code], "{bad}");
        assert!(found[0].span.is_some());
    }
}
