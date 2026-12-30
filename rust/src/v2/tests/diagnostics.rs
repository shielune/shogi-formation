//! E000 から E016、W001 から W005 を 1 つずつ。どれも「出る例」と「出ない例」を並べる。

use super::super::*;
use super::{catalog, catalog_text, codes, grid, listing};

const CASTLE: CatalogKind = CatalogKind::Castle;
const STRATEGY: CatalogKind = CatalogKind::Strategy;

/// 読んで検証した指摘。通っても警告は返る
fn compile(text: &str) -> Vec<Diagnostic> {
    match compile_v2_single(text, STRATEGY) {
        Ok(parsed) => parsed.warnings,
        Err(found) => found,
    }
}

fn compile_catalog(kind: CatalogKind, body: &str) -> Vec<Diagnostic> {
    match compile_v2_catalog(&catalog_text(kind, body)) {
        Ok(parsed) => parsed.warnings,
        Err(found) => found,
    }
}

#[track_caller]
fn expect(text: &str, expected: &[Code]) -> Vec<Diagnostic> {
    let found = compile(text);
    assert_eq!(codes(&found), expected, "{text}\n{}", listing(&found));
    found
}

#[track_caller]
fn expect_catalog(kind: CatalogKind, body: &str, expected: &[Code]) -> Vec<Diagnostic> {
    let found = compile_catalog(kind, body);
    assert_eq!(codes(&found), expected, "{body}\n{}", listing(&found));
    found
}

/// ヘッダだけの定義
fn headers(lines: &str) -> String {
    format!("=== name: A\n{lines}\n")
}

/// ヘッダと盤面のある定義
fn board(lines: &str, rows: &[(usize, &str)]) -> String {
    format!("=== name: A\n{lines}\n{}", grid(rows))
}

#[test]
fn severity_follows_the_code() {
    assert_eq!(Code::ALL.len(), 22);
    for code in Code::ALL {
        let expected = if code.as_str().starts_with('W') {
            Severity::Warning
        } else {
            Severity::Error
        };
        assert_eq!(code.severity(), expected, "{code:?}");
    }
}

#[test]
fn e000_names_and_ids_are_unique() {
    let found = expect_catalog(
        STRATEGY,
        "=== name: A\nid: x\naliases: B\nigyoku: false\n\n=== name: B\nid: x\nigyoku: false\n",
        &[Code::E000, Code::E000],
    );
    assert!(found[0].message.contains("name \"B\""));
    assert!(found[1].message.contains("id \"x\""));
}

#[test]
fn e000_ir_that_cannot_be_written() {
    let mut entry = super::strategy(&headers("igyoku: false"));
    let EntryIR::Formation(formation) = &mut entry else {
        panic!("not a formation");
    };
    formation.aliases.push("a, b".to_string());
    assert_eq!(codes(&validate_entry(&entry, STRATEGY, None)), [Code::E000]);
}

#[test]
fn e001_piece_supply() {
    let found = expect(&board("", &[(8, ". R R R . . . . .")]), &[Code::E001]);
    assert!(found[0].message.contains("requires 3 of \"R\""));
    assert_eq!(found[0].line(), Some(10));
    expect(&board("", &[(8, ". R . . . . . r .")]), &[]);
    // 成駒も両陣営も持駒も同じ 2 枚から出る
    expect(
        &board("hand: R", &[(8, ". +R . . . . . r .")]),
        &[Code::E001],
    );
    // 同じ駒を求める `hand:` は多いほうだけ数える
    expect(&headers("hand: B B*2"), &[]);
    // 同じ升の `unmoved:` は盤面と重ねて数えない
    expect(
        &board("unmoved: R 28\nhand: r", &[(8, ". . . . . . . R .")]),
        &[],
    );
    expect(
        &board("unmoved: R 28\nhand: r", &[(5, ". . . . . . . R .")]),
        &[Code::E001],
    );
    // 玉は陣営ごとに 1 枚
    expect(&board("", &[(5, "K k . . . . . . .")]), &[]);
    expect(&board("", &[(5, "K K . . . . . . .")]), &[Code::E001]);
    expect(&board("", &[(5, "k k . . . . . . .")]), &[Code::E001]);
    // どちらかの駒、の並びも合わせた枚数を超えられない
    let nine = "[SG] [SG] [SG] [SG] [SG] [SG] [SG] [SG] [SG]";
    let found = expect(&board("", &[(5, nine)]), &[Code::E001]);
    assert!(found[0].message.contains("requires 9 of \"S/G\""));
    let eight = "[SG] [SG] [SG] [SG] [SG] [SG] [SG] [SG] .";
    expect(&board("", &[(5, eight)]), &[]);
}

#[test]
fn e002_two_pawns() {
    let found = expect(
        &board("", &[(6, "P . . . . . . . ."), (7, "P . . . . . . . .")]),
        &[Code::E002],
    );
    assert!(found[0].message.contains("file 9"));
    expect(
        &board("", &[(3, "p . . . . . . . ."), (4, "p . . . . . . . .")]),
        &[Code::E002],
    );
    // と金・先後・別の筋は二歩ではない
    expect(
        &board("", &[(3, "+P p . . . . . . ."), (7, "P P . . . . . . .")]),
        &[],
    );
}

#[test]
fn e003_dead_ends() {
    for (rank, row, bad) in [
        (1, "P . . . . . . . .", true),
        (1, "L . . . . . . . .", true),
        (2, "N . . . . . . . .", true),
        (2, "P . . . . . . . .", false),
        (3, "N . . . . . . . .", false),
        (9, "p . . . . . . . .", true),
        (8, "n . . . . . . . .", true),
        (1, "[PL] . . . . . . . .", true),
        (1, "[P+P] . . . . . . . .", false),
        (1, "[!P] . . . . . . . .", false),
        (1, "?1:P ?1:P . . . . . . .", true),
    ] {
        let expected: &[Code] = if bad { &[Code::E003] } else { &[] };
        expect(&board("", &[(rank, row)]), expected);
    }
    expect(&headers("where: P in rank 1"), &[Code::E003]);
    expect(&headers("where: P in ranks 1..2"), &[]);
    expect(&headers("unmoved: l 19"), &[Code::W002, Code::E003]);
}

#[test]
fn e004_ply_windows() {
    let with = |ply: &str| headers(&format!("igyoku: false\nply: {ply}"));
    expect(&with("min 5, max 4"), &[Code::E004]);
    expect(&with("min 0"), &[Code::E004]);
    expect(&with("0"), &[Code::E004]);
    expect(&with("max 0"), &[Code::E004]);
    expect(&with("min 4, max 4"), &[]);
    let variants =
        "igyoku: false\nply: max 10\n--- variant: 甲\nply: min 11\n--- variant: 乙\nply: 10";
    let found = expect(&headers(variants), &[Code::E004]);
    assert_eq!(found[0].variant.as_deref(), Some("甲"));
    assert_eq!(found[0].line(), Some(5));
}

#[test]
fn e005_hands() {
    for (hand, bad) in [
        ("K", true),
        ("k", true),
        ("+P", true),
        ("P*0", true),
        ("P*19", true),
        ("B*3", true),
        ("P*18", false),
        ("B r*2", false),
    ] {
        let expected: &[Code] = if bad { &[Code::E005] } else { &[] };
        expect(&headers(&format!("hand: {hand}")), expected);
    }
}

#[test]
fn e006_dangling_references() {
    for key in ["belongs_to", "refines", "requires", "excludes"] {
        let body = format!("=== name: A\nigyoku: false\n{key}: 居ない\n");
        let found = expect_catalog(STRATEGY, &body, &[Code::E006]);
        assert!(found[0].message.contains(key));
        assert_eq!(found[0].line(), Some(6));
    }
    // 別名でも引ける。もう一方のカタログは、合わせて見るまで分からない
    let strategies = "=== name: A\naliases: 甲\nigyoku: false\n\n\
                      === name: B\nbelongs_to: 甲\nrequires: castle:美濃囲い\n";
    expect_catalog(STRATEGY, strategies, &[]);
    let strategies = catalog(STRATEGY, strategies);
    let known = catalog(CASTLE, "=== name: 美濃囲い\nigyoku: false\n");
    let unknown = catalog(CASTLE, "=== name: 穴熊\nigyoku: false\n");
    assert_eq!(validate_linked(&known, &strategies, None), []);
    let found = validate_linked(&unknown, &strategies, None);
    assert_eq!(codes(&found), [Code::E006]);
    assert_eq!(found[0].catalog, Some(STRATEGY));
    // 順番を取り違えて渡したら、空振りさせずに断る
    let swapped = validate_linked(&strategies, &known, None);
    assert_eq!(codes(&swapped), [Code::E000]);
}

#[test]
fn e007_cycles() {
    for (key, code) in [
        ("belongs_to", Code::E007),
        ("refines", Code::E007),
        ("requires", Code::E007),
        ("excludes", Code::E007),
    ] {
        let body = format!(
            "=== name: A\nigyoku: false\n{key}: B\n\n=== name: B\nigyoku: false\n{key}: C\n\n\
             === name: C\nigyoku: false\n{key}: A\n"
        );
        let found = expect_catalog(STRATEGY, &body, &[code]);
        assert!(found[0].message.ends_with("A -> B -> C -> A"));
    }
    expect_catalog(
        STRATEGY,
        "=== name: A\nigyoku: false\nrefines: A\n",
        &[Code::E007],
    );
    // 前提と除外は 1 つの図として見る。種類の違う参照どうしは混ぜない
    let mixed = |a: &str, b: &str| {
        format!("=== name: A\nigyoku: false\n{a}: B\n\n=== name: B\nigyoku: false\n{b}: A\n")
    };
    expect_catalog(STRATEGY, &mixed("requires", "excludes"), &[Code::E007]);
    expect_catalog(STRATEGY, &mixed("belongs_to", "requires"), &[]);
    // カタログをまたぐ循環
    let castles = catalog(CASTLE, "=== name: C\nrequires: strategy:S\n");
    let strategies = catalog(STRATEGY, "=== name: S\nexcludes: opponent.castle:C\n");
    let found = validate_linked(&castles, &strategies, None);
    assert_eq!(codes(&found), [Code::E007]);
}

#[test]
fn e008_groups_are_not_targets() {
    for key in ["refines", "requires", "excludes"] {
        let body = format!("=== name: 群\ngroup: true\n\n=== name: A\nigyoku: false\n{key}: 群\n");
        expect_catalog(STRATEGY, &body, &[Code::E008]);
    }
    expect_catalog(
        STRATEGY,
        "=== name: 群\ngroup: true\n\n=== name: A\nigyoku: false\nbelongs_to: 群\n",
        &[],
    );
}

#[test]
fn e009_finish_against_the_board() {
    // 2八 から 6八 へ
    for (finish, row, bad) in [
        ("28 > 68", ". . . . . . . R .", true),
        ("28 > 68", ". . . . . . . * .", true),
        ("28 > 68", ". . . . . . . _ .", false),
        ("28 > 68", ". . . . . . . [!R] .", false),
        ("28 > 68", ". . . _ . . . . .", true),
        ("28 > 68", ". . . r . . . . .", true),
        ("28 > 68", ". . . ~ . . . . .", true),
        ("28 > 68", ". . . [!r] . . . . .", false),
        ("28 > 68", ". . . R . . . . .", false),
        ("28 > 68", ". . . * . . . . .", false),
        ("28 > 28", ". . . R . . . . .", true),
        // どれか 1 つでよいが、1 手ずつ見ても成り立ちえない手は言う
        ("28 > 68, 28 > 58", ". . . R _ . . . .", true),
    ] {
        let text = board(&format!("finish: {finish}"), &[(8, row)]);
        let expected: &[Code] = if bad { &[Code::E009] } else { &[] };
        expect(&text, expected);
    }
    for (finish, row, bad) in [
        ("88 > 33 +", ". . . . . . B . .", true),
        ("88 > 33 +", ". . . . . . +B . .", false),
        ("88 > 33 +", ". . . . . . [B+B] . .", false),
        ("33 drop", ". . . . . . +B . .", true),
        ("33 drop", ". . . . . . B . .", false),
    ] {
        let text = board(&format!("finish: {finish}"), &[(3, row)]);
        let expected: &[Code] = if bad { &[Code::E009] } else { &[] };
        expect(&text, expected);
    }
    // 打った駒を禁じながら、打って揃える
    let b = [(3, ". . . . . . B . .")];
    expect(&board("finish: 33 drop\nno_drop: true", &b), &[Code::E009]);
    let empty = [(4, ". . . . . . B . .")];
    expect(&board("finish: 33 drop\nno_drop: true", &empty), &[]);
    // 動かしていないはずの升を動かす
    expect(&headers("unmoved: R 28\nfinish: 28 > 68"), &[Code::E009]);
    // 打ちは移動元・成り・取りと両立しない
    for finish in ["88 > 33 drop", "33 + drop", "33 drop + ", "33 drop x B"] {
        let found = compile(&headers(&format!("finish: {finish}")));
        assert!(found.iter().any(Diagnostic::is_error), "{finish}");
    }
    expect(&headers("finish: 33 drop x B"), &[Code::E009]);
}

#[test]
fn e009_shared_finish_needs_only_one_variant() {
    let text = |second: &str| {
        format!(
            "=== name: A\nfinish: 28 > 68, 28 > 78\n--- variant: 四間\n{}--- variant: 三間\n{}",
            grid(&[(8, ". . _ R . . . . .")]),
            grid(&[(8, second)])
        )
    };
    // 7八 への手は四間では矛盾するが、三間では成り立つ
    expect(&text(". . R _ . . . . ."), &[]);
    // 三間の盤面が 2八 に駒を求めると、三間だけがどの手でも成立しない
    let found = expect(&text(". . R . . . . S ."), &[Code::E009, Code::E009]);
    assert!(found[0].message.contains("78"));
    assert_eq!(found[1].variant.as_deref(), Some("三間"));
}

#[test]
fn e010_all_wildcards() {
    expect(&board("igyoku: false", &[]), &[Code::E010]);
}

#[test]
fn e011_group_with_conditions() {
    for line in [
        "role: motif",
        "refines: B",
        "requires: B",
        "excludes: B",
        "evaluate: game_end",
        "ply: 3",
        "no_drop: false",
        "bishop_exchange: any",
        "igyoku: true",
        "where: R in board",
        "hand: P",
        "unmoved: R 28",
        "path: R 28 -> 68",
        "finish: 68",
        "--- variant: 甲",
    ] {
        expect(&headers(&format!("group: true\n{line}")), &[Code::E011]);
        // 並びに依らない
        if !line.starts_with("---") {
            expect(&headers(&format!("{line}\ngroup: true")), &[Code::E011]);
        }
    }
    let found = compile(&board("group: true", &[]));
    assert!(codes(&found).contains(&Code::E011));
    expect(
        &headers("group: true\nid: a\naliases: B\nbelongs_to: C\nnote: x"),
        &[],
    );
}

#[test]
fn e012_duplicate_scalars() {
    for (first, second) in [
        ("id: a", "id: b"),
        ("group: false", "group: false"),
        ("note: a", "note: b"),
        ("role: motif", "role: motif"),
        ("evaluate: on_move", "evaluate: game_end"),
        ("ply: 1", "ply: 2"),
        ("no_drop: true", "no_drop: true"),
        ("bishop_exchange: any", "bishop_exchange: self"),
        ("igyoku: false", "igyoku: true"),
    ] {
        let found = compile(&headers(&format!("{first}\n{second}")));
        assert_eq!(codes(&found), [Code::E012], "{first}");
        assert_eq!(found[0].line(), Some(3));
    }
    let twice = "version: 2\nversion: 2\n=== name: A\nigyoku: false\n";
    expect(twice, &[Code::E012]);
    // 範囲が違えば重複ではないが、食い違ってはいけない
    let scoped = |own: &str| {
        headers(&format!(
            "igyoku: false\n--- variant: 甲\n{own}\nply: 5\n--- variant: 乙"
        ))
    };
    expect(&scoped("igyoku: false"), &[]);
    let found = expect(&scoped("igyoku: true"), &[Code::E012]);
    assert_eq!(found[0].variant.as_deref(), Some("甲"));
    // 変化が 1 つだけのときも同じ
    let single = headers("bishop_exchange: any\n--- variant: 甲\nbishop_exchange: never");
    expect(&single, &[Code::W003, Code::E012]);
}

#[test]
fn e013_inconsistent_or_group() {
    let found = expect(
        &board("", &[(8, "?1:G ?1:G ?1:S . . . . . .")]),
        &[Code::E013],
    );
    assert_eq!(found[0].span.map(|span| span.column), Some(11));
    expect(
        &board("", &[(8, "?1:G ?1:G ?1:g . . . . . .")]),
        &[Code::E013],
    );
    expect(&board("", &[(8, "?1:[GS] ?1:[SG] . . . . . . .")]), &[]);
    // IR を直に組んだときは検証器が言う
    let mut entry = super::strategy(&board("", &[(8, "?1:G ?1:G ?2:S ?2:S . . . . .")]));
    if let EntryIR::Formation(formation) = &mut entry {
        formation.variants[0].grid_or_groups[1].group_id = 1;
    }
    assert_eq!(codes(&validate_entry(&entry, STRATEGY, None)), [Code::E013]);
}

#[test]
fn e014_singleton_or_group() {
    let found = expect(&board("", &[(8, "?1:G . . . . . . . .")]), &[Code::E014]);
    assert!(found[0].message.contains("98"));
}

#[test]
fn e015_mixed_case_and_roles_and_conflicts() {
    expect(&board("", &[(8, "[Gs] . . . . . . . .")]), &[Code::E015]);
    expect(&headers("where: [Rr] in board"), &[Code::E015]);
    expect(&headers("igyoku: false\nrole: 主役"), &[Code::E015]);
    expect(&headers("igyoku: false\nrole: complete"), &[Code::E015]);
    expect_catalog(
        CASTLE,
        "=== name: A\nigyoku: false\nrole: opening\n",
        &[Code::E015],
    );
    expect_catalog(
        CASTLE,
        "=== name: A\nigyoku: false\nrole: transitional\n",
        &[],
    );
    // `unmoved:` と盤面
    for (cell, bad) in [
        ("_", true),
        ("G", true),
        ("r", true),
        ("~", true),
        ("[!R]", true),
        ("R", false),
        ("*", false),
        ("[RG]", false),
        ("[!G]", false),
        ("[!r]", false),
    ] {
        let row = format!(". . . . . . . {cell} .");
        let expected: &[Code] = if bad { &[Code::E015] } else { &[] };
        expect(&board("unmoved: R 28", &[(8, &row)]), expected);
    }
    // 成れない駒の `+`
    for piece in ["K", "G", "+R", "[SG]"] {
        expect(&headers(&format!("path: {piece} 33+")), &[Code::E015]);
    }
    expect(&headers("path: [SB] 88 -> 33+"), &[]);
}

#[test]
fn e016_prerequisite_comes_too_late() {
    let pair = |parent: &str, child: &str| {
        format!(
            "=== name: 親\nigyoku: false\nply: {parent}\n\n=== name: 子\nrequires: 親\nply: {child}\n"
        )
    };
    let found = expect_catalog(STRATEGY, &pair("12", "10"), &[Code::E016]);
    assert_eq!(found[0].definition.as_deref(), Some("子"));
    expect_catalog(STRATEGY, &pair("min 12", "max 11"), &[Code::E016]);
    expect_catalog(STRATEGY, &pair("min 12", "max 12"), &[]);
    expect_catalog(STRATEGY, &pair("max 12", "max 10"), &[]);
    // 前提の前提も待つ
    let chain = "=== name: 祖\nigyoku: false\nply: min 20\n\n=== name: 親\nrequires: 祖\n\n\
                 === name: 子\nrequires: opponent.親\nply: max 15\n";
    expect_catalog(STRATEGY, chain, &[Code::E016]);
    // 変化ごとに見る。親はどれか 1 つの変化が間に合えばよい
    let variants = "=== name: 親\nigyoku: false\n--- variant: 早\nply: min 5\n\
                    --- variant: 遅\nply: min 30\n\n\
                    === name: 子\nrequires: 親\n--- variant: 甲\nply: max 4\n\
                    --- variant: 乙\nply: max 5\n";
    let found = expect_catalog(STRATEGY, variants, &[Code::E016]);
    assert_eq!(found[0].variant.as_deref(), Some("甲"));
    // カタログをまたぐ前提
    let castles = catalog(CASTLE, "=== name: C\nigyoku: false\nply: min 9\n");
    let strategies = catalog(STRATEGY, "=== name: S\nrequires: castle:C\nply: max 8\n");
    let found = validate_linked(&castles, &strategies, None);
    assert_eq!(codes(&found), [Code::E016]);
}

#[test]
fn w001_tautological_paths() {
    for (path, trivial) in [
        ("R 28", true),
        ("r 82", true),
        ("[GS] 39", true),
        ("K 59", true),
        ("P 77", true),
        ("r 28", false),
        ("S 28", false),
        ("R 68", false),
        ("+R 28", false),
        ("R 28 -> 68", false),
    ] {
        let expected: &[Code] = if trivial { &[Code::W001] } else { &[] };
        expect(&headers(&format!("path: {path}")), expected);
    }
}

#[test]
fn w002_unmoved_outside_the_initial_position() {
    expect(&headers("unmoved: R 68"), &[Code::W002]);
    expect(&headers("unmoved: R 82"), &[Code::W002]);
    expect(&headers("unmoved: r 82"), &[]);
    expect(&headers("unmoved: B 88\nunmoved: b 22"), &[]);
}

#[test]
fn w003_redundant_variant() {
    let text = headers("--- variant: 甲\nigyoku: false");
    let found = compile(&text);
    assert_eq!(codes(&found), [Code::W003]);
    assert_eq!(found[0].variant.as_deref(), Some("甲"));
    // 名札は残らず、条件は共通の側に入る
    let formation = super::formation(&text);
    assert_eq!(formation.variants, [VariantIR::default()]);
    assert_eq!(formation.shared.igyoku, Some(false));
}

#[test]
fn w004_region_implied_by_the_grid() {
    let rook = [(8, ". . . . . . . R .")];
    expect(&board("where: R in files 1..4", &rook), &[Code::W004]);
    expect(&board("where: [R +R] in files 1..4", &rook), &[Code::W004]);
    expect(&board("where: R in files 5..9", &rook), &[]);
    expect(&board("where: r in files 1..4", &rook), &[]);
    let either = [(8, ". . . . . . . [RG] .")];
    expect(&board("where: R in files 1..4", &either), &[]);
    // 共通の領域は、すべての変化から従うときだけ
    let variants = |second: &str| {
        format!(
            "=== name: A\nwhere: R in files 1..4\n--- variant: 甲\n{}--- variant: 乙\n{}",
            grid(&rook),
            grid(&[(8, second)])
        )
    };
    expect(&variants(". . . . . . R . ."), &[Code::W004]);
    expect(&variants("G . . . . . . . ."), &[]);
}

#[test]
fn w005_no_constraint() {
    expect("=== name: A\n", &[Code::W005]);
    expect(&headers("ply: 1"), &[Code::W005]);
    expect(&headers("no_drop: true"), &[Code::W005]);
    expect(&headers("requires: B"), &[]);
    expect(&headers("bishop_exchange: any"), &[]);
    let found = expect(
        &headers("--- variant: 甲\nigyoku: false\n--- variant: 乙\nply: 3"),
        &[Code::W005],
    );
    assert_eq!(found[0].variant.as_deref(), Some("乙"));
}
