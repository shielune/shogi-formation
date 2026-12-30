//! 文法の受理と拒否、正規の書き方。

use super::super::*;
use super::{catalog, catalog_text, codes, formation, grid, listing, strategy};

const STRATEGY: CatalogKind = CatalogKind::Strategy;

/// 書き直したあとの本文 (`version: 2` の行は除く)
fn canonical(text: &str) -> String {
    let entry = strategy(text);
    let out = format_v2_entry(&entry, STRATEGY).unwrap_or_else(|e| panic!("{text}\n{e}"));
    assert_eq!(strategy(&out), entry, "{out}");
    out
}

/// ヘッダ 1 行がどう書き直されるか
#[track_caller]
fn header(line: &str, expected: &str) {
    let text = canonical(&format!("=== name: A\n{line}\n"));
    assert_eq!(text, format!("=== name: A\n{expected}\n"), "{line}");
}

#[track_caller]
fn rejected(line: &str) -> Vec<Diagnostic> {
    match parse_v2_single(&format!("=== name: A\n{line}\n"), STRATEGY) {
        Err(found) => found,
        Ok(parsed) => panic!("{line} was accepted: {:?}", parsed.entry),
    }
}

#[test]
fn headers_are_canonicalized() {
    for (line, expected) in [
        ("ply: min 5, max 5", "ply: 5"),
        ("ply: max 10, min 5", "ply: min 5, max 10"),
        (
            "bishop_exchange: any, recapture_within 3, max_ply 30",
            "bishop_exchange: any, max_ply 30",
        ),
        (
            "bishop_exchange: self,max_ply 9,recapture_within any",
            "bishop_exchange: self, recapture_within any, max_ply 9",
        ),
        (
            "bishop_exchange: never, recapture_within any",
            "bishop_exchange: never",
        ),
        (
            "bishop_exchange: never, recapture_within 3",
            "bishop_exchange: never, recapture_within 3",
        ),
        ("where: R in files 1..4", "where: R in files 1..4"),
        ("where: [+R,R] in files 5..9", "where: [R +R] in files 5..9"),
        (
            "where: [gs] in files 5..8 rank 8",
            "where: [sg] in files 5..8, rank 8",
        ),
        ("where: B in files 1..9, ranks 1..9", "where: B in board"),
        ("where: R in files 2..2", "where: R in file 2"),
        ("where: R in ranks 8..8", "where: R in rank 8"),
        (
            "where: R in file 2, ranks 4..8",
            "where: R in file 2, ranks 4..8",
        ),
        (
            "where: R in file 2, rank 8",
            "where: R in file 2, ranks 8..8",
        ),
        ("where: R in ranks 1..3", "where: R in ranks 1..3"),
        ("hand: B*2\nhand: r P*1", "hand: B*2 r P"),
        ("path: R 28->68  ->78", "path: R 28 -> 68 -> 78"),
        ("path: B 88 -> 22 + -> 33+", "path: B 88 -> 22+ -> 33+"),
        (
            "finish: 28>68\nfinish: 88 > 33+x b",
            "finish: 28 > 68, 88 > 33 + x B",
        ),
        ("finish: 33 打", "finish: 33 drop"),
        (
            "finish: 33 x [r,B], 44 x [!p], 55 x *, 66 x _",
            "finish: 33 x [BR], 44 x [!P], 55 x *, 66 x _",
        ),
        ("aliases: B,C\naliases: D", "aliases: B, C, D"),
        ("igyoku: true   # 居玉のまま", "igyoku: true"),
        (
            "role: opening\nevaluate: on_move\nno_drop: false\nply: 3",
            "ply: 3",
        ),
    ] {
        header(line, expected);
    }
}

#[test]
fn references_round_trip() {
    header(
        "requires: self.strategy:X, any.角換わり, opponent.castle:居飛車穴熊",
        "requires: X, any.角換わり, opponent.castle:居飛車穴熊",
    );
    header("excludes: castle:X", "excludes: castle:X");
    // 名前の頭が印と紛れるときだけ、省略せずに書く
    for target in ["any.X", "castle:X", "self.castle:X", "strategy:any.X"] {
        for side in SideScope::ALL {
            for kind in [CatalogKind::Castle, STRATEGY] {
                let mut entry = strategy("=== name: A\n");
                let wanted = RefPredicateIR {
                    side,
                    kind,
                    target: target.to_string(),
                };
                if let EntryIR::Formation(formation) = &mut entry {
                    formation.requires.push(wanted);
                }
                let text = format_v2_entry(&entry, STRATEGY).unwrap_or_default();
                assert_eq!(strategy(&text), entry, "{text}");
            }
        }
    }
}

#[test]
fn header_order_is_fixed() {
    let text = "=== name: A
id: a-1
role: motif
aliases: B
belongs_to: C
refines: D
requires: E
excludes: F
evaluate: game_end
ply: max 9
no_drop: true
bishop_exchange: any
igyoku: false
where: R in board
hand: P
unmoved: R 28
path: R 68
finish: 68
note: 覚え書き

. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. . . . . . . . .
. ?2:[sg] ?2:[sg] . . . . . .
. . [!G+P] . ~ . . . .
. . . . * . . . .
. ?1:* _ ?1:* +p . . . .
. . . . K . . . .
";
    let reversed: String = {
        let (head, body) = text.split_once("\n\n").unwrap_or_default();
        let mut lines: Vec<&str> = head.lines().skip(1).collect();
        lines.reverse();
        format!("=== name: A\n{}\n{body}", lines.join("\n"))
    };
    assert_eq!(canonical(text), text);
    assert_eq!(canonical(&reversed), text);
}

#[test]
fn variants_are_written_as_blocks() {
    let text = format!(
        "=== name: 矢倉\nwhere: B in board\nnote: x\n\n--- variant: 甲\nply: max 40\n{}\n--- variant: 乙\nigyoku: true\n",
        grid(&[(7, ". P S G . . . . .")])
    );
    assert_eq!(canonical(&text), text);
    let formation = formation(&text);
    assert_eq!(formation.variants.len(), 2);
    assert_eq!(formation.variants[1].label.as_deref(), Some("乙"));
    assert_eq!(formation.variants[1].constraints.igyoku, Some(true));
}

#[test]
fn catalog_keeps_header_comments_and_groups() {
    let text = "# 出典\n#\n// License: MIT\n\nversion: 2\nkind: castle\n\n\
                === name: 美濃系\ngroup: true\naliases: 美濃\nnote: 分類\n\n\
                === name: 居玉\nrole: fallback\nevaluate: game_end\nigyoku: true\n";
    let parsed = parse_v2_catalog(text).unwrap_or_else(|f| panic!("{}", listing(&f)));
    assert_eq!(parsed.header_comments, ["# 出典", "#", "// License: MIT"]);
    assert_eq!(
        format_v2_catalog_with_comments(&parsed.catalog, &parsed.header_comments).as_deref(),
        Ok(text)
    );
    assert!(format_v2_catalog(&parsed.catalog).is_ok_and(|text| text.starts_with("version: 2\n")));
    let bad = format_v2_catalog_with_comments(&parsed.catalog, &["=== name: X".to_string()]);
    assert!(bad.is_err());
}

#[test]
fn notes_keep_comment_marks() {
    let note = "note: 出典 https://example.com/a#b // 済";
    header(note, note);
    // 空の覚え書きは無いのと同じ
    assert_eq!(canonical("=== name: A\nnote:\n"), "=== name: A\n");
}

#[test]
fn single_text_identifies_its_version() {
    let entry = strategy("version: 2\nkind: strategy\n\n=== name: A\nigyoku: false\n");
    let text = format_v2_single(&entry, STRATEGY);
    assert_eq!(
        text.as_deref(),
        Ok("version: 2\n=== name: A\nigyoku: false\n")
    );
    for bad in [
        "version: 1\n=== name: A\n",
        "kind: castle\n=== name: A\n",
        "=== name: A\n=== name: B\n",
        "",
        "igyoku: true\n=== name: A\n",
    ] {
        assert!(parse_v2_single(bad, STRATEGY).is_err(), "{bad}");
    }
}

#[test]
fn catalog_needs_its_header_and_a_section() {
    for bad in [
        "version: 2\n=== name: A\n",
        "kind: castle\n=== name: A\n",
        "version: 2\nkind: castle\n",
        "version: 2\nkind: 囲い\n=== name: A\n",
        "=== name: A\nversion: 2\nkind: castle\n",
    ] {
        assert!(parse_v2_catalog(bad).is_err(), "{bad}");
    }
    // 改行と BOM の違いは読み飛ばす
    let text = catalog_text(STRATEGY, "=== name: A\nigyoku: false\n");
    let windows = format!("\u{feff}{}", text.replace('\n', "\r\n"));
    assert_eq!(
        parse_v2_catalog(&windows).map(|parsed| parsed.catalog),
        Ok(catalog(STRATEGY, "=== name: A\nigyoku: false\n"))
    );
}

#[test]
fn removed_headers_say_what_to_use() {
    for (line, hint) in [
        ("parent: X", "belongs_to"),
        ("category: true", "group"),
        ("priority: 1", "role"),
        ("side: ibisha", "where"),
        ("opponent_style: ibisha", "where"),
        ("board: B", "where"),
        ("opponent_hand: B", "hand"),
        ("visited: R 2 8", "path"),
        ("evaluate_at_game_end: true", "evaluate"),
        ("description: x", "note"),
    ] {
        let found = rejected(line);
        assert_eq!(codes(&found), [Code::E000], "{line}");
        assert!(found[0].message.contains("removed in v2"), "{line}");
        assert!(found[0].message.contains(hint), "{line}");
    }
}

#[test]
fn malformed_lines_are_rejected() {
    for line in [
        "unknown: 1",
        "id: Upper",
        "id: 日本",
        "group: yes",
        "aliases:",
        "aliases: a,,b",
        "requires: self.",
        "requires: castle:",
        "evaluate: later",
        "ply: 5, max 9",
        "ply: min 1, min 2",
        "ply: -1",
        "ply: 99999999999",
        "bishop_exchange: true",
        "bishop_exchange: any, max_ply 0",
        "bishop_exchange: any, max_ply 3, max_ply 4",
        "igyoku: 1",
        "where: R files 1..4",
        "where: R in files 4..1",
        "where: R in files 0..4",
        "where: R in file 1..4",
        "where: * in board",
        "where: [!R] in board",
        "where: R in",
        "where: R in board board",
        "hand:",
        "hand: B*x",
        "unmoved: R 2 8",
        "unmoved: R 20",
        "unmoved: [RB] 28",
        "path: R",
        "path: R 28 -> ",
        "path: R 28 68",
        "path: [!R] 28",
        "finish: 8 8 > 3 3",
        "finish:",
        "finish: 28 > ",
        "finish: 28 x",
        "finish: 28 x ~",
        "finish: 28 > 38 > 48",
        "--- 変化: 甲",
        "--- variant:",
        "--- variant: 甲\nrole: motif",
        "=== 名前: B",
    ] {
        assert!(rejected(line).iter().any(Diagnostic::is_error), "{line}");
    }
}

#[test]
fn malformed_grids_are_rejected() {
    let nine = grid(&[(9, "K . . . . . . . .")]);
    for body in [
        nine.lines().skip(1).map(|l| format!("{l}\n")).collect(),
        format!("{nine}. . . . . . . . .\n"),
        grid(&[(9, "K . . . . . . .")]),
        format!("{nine}igyoku: true\n"),
        format!("{nine}--- variant: 甲\nigyoku: true\n"),
        grid(&[(9, "X . . . . . . . .")]),
        grid(&[(9, "[] . . . . . . . .")]),
        grid(&[(9, "[G . . . . . . . .")]),
        grid(&[(9, "[G+] . . . . . . . .")]),
        grid(&[(9, "[!] . . . . . . . .")]),
        grid(&[(9, "+G . . . . . . . .")]),
        grid(&[(9, "?G ?G . . . . . . .")]),
        grid(&[(9, "?0:G ?0:G . . . . . . .")]),
        grid(&[(9, "?1:_ ?1:_ . . . . . . .")]),
        grid(&[(9, "?1:[!G] ?1:[!G] . . . . . . .")]),
        grid(&[(9, "?1:. ?1:. . . . . . . .")]),
    ] {
        assert!(!rejected(&body).is_empty(), "{body}");
    }
}

#[test]
fn all_errors_are_collected_with_positions() {
    let found = rejected("ply: x\nigyoku: maybe\nwhere: R in files 1..4\nhand: B Q");
    let at: Vec<(u32, u32, u32)> = found
        .iter()
        .filter_map(|d| d.span)
        .map(|span| (span.line, span.column, span.length))
        .collect();
    assert_eq!(at, [(2, 6, 1), (3, 9, 5), (5, 9, 1)]);
    assert!(found.iter().all(|d| d.definition.as_deref() == Some("A")));
    // 列は文字で数える
    let found = rejected("requires: 美濃囲い, castle:");
    assert_eq!(
        found[0].span.map(|span| (span.column, span.length)),
        Some((17, 7))
    );
}

#[test]
fn spec_examples_parse() {
    // docs/dsl-v2.md §3.6 の例 4 と例 6
    let feint = "=== name: 陽動振り飛車\nrole: opening\nwhere: R in files 5..8, rank 8\n\
                 --- variant: 中飛車へ陽動\npath: R 28 -> 26 -> 58\n\
                 --- variant: 四間飛車へ陽動\npath: R 28 -> 26 -> 68\n";
    assert_eq!(formation(feint).variants.len(), 2);
    assert_eq!(validate_entry(&strategy(feint), STRATEGY, None), []);
    let tobe = format!(
        "=== name: 戸辺流4→3戦法\nwhere: R in files 5..9\npath: R 28 -> 68 -> 78\nply: max 16\n\n{}",
        grid(&[
            (2, ". . . . . . . b ."),
            (3, ". . . . . . _ . ."),
            (6, ". . P . . . . . ."),
            (7, ". . _ P . . . P ."),
            (8, ". B R . . . K _ ."),
        ])
    );
    let found = validate_entry(&strategy(&tobe), STRATEGY, None);
    assert_eq!(codes(&found), [Code::W004]);
}

#[test]
fn unwritable_ir_is_refused() {
    let edit = |change: &dyn Fn(&mut FormationIR)| {
        let mut entry = strategy("=== name: A\nigyoku: false\n");
        if let EntryIR::Formation(formation) = &mut entry {
            change(formation);
        }
        format_v2_entry(&entry, STRATEGY)
    };
    assert!(edit(&|_| {}).is_ok());
    let changes: [&dyn Fn(&mut FormationIR); 9] = [
        &|f| f.name = " A".to_string(),
        &|f| f.name = "A # B".to_string(),
        &|f| f.name = String::new(),
        &|f| f.id = "Not A Slug".to_string(),
        &|f| f.note = Some("a\nb".to_string()),
        &|f| f.variants.clear(),
        &|f| f.variants.push(VariantIR::default()),
        &|f| f.role = FormationRole::Castle(CastleRole::Complete),
        &|f| {
            f.shared.ply = Some(PlyWindowIR {
                min: None,
                max: None,
            });
        },
    ];
    for (i, change) in changes.iter().enumerate() {
        assert!(edit(change).is_err(), "change {i}");
    }
}
