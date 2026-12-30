//! WASM に出す関数を、ポインタごと呼ぶ。

use super::super::json::Json;
use super::super::wasm_api::*;
use super::super::*;
use super::scan_support::encode;
use super::{catalog_text, grid};

fn output() -> String {
    // SAFETY: 直前の呼び出しの出力域
    let raw = unsafe { std::slice::from_raw_parts(v2_out_ptr(), v2_out_len()) };
    String::from_utf8(raw.to_vec()).unwrap()
}

fn json() -> Json {
    Json::parse(&output()).unwrap_or_else(|error| panic!("{error}: {}", output()))
}

/// `a.b.0.c` の形で引く
fn at<'a>(json: &'a Json, path: &str) -> &'a Json {
    path.split('.').fold(json, |json, key| match json {
        Json::Object(members) => {
            let found = members.iter().find(|(name, _)| name == key);
            &found.unwrap_or_else(|| panic!("no {key} in {json:?}")).1
        }
        Json::Array(items) => &items[key.parse::<usize>().unwrap()],
        other => panic!("{key} of {other:?}"),
    })
}

fn string(json: &Json, path: &str) -> String {
    match at(json, path) {
        Json::Str(value) => value.clone(),
        other => panic!("{path}: {other:?}"),
    }
}

fn len(json: &Json, path: &str) -> usize {
    match at(json, path) {
        Json::Array(items) => items.len(),
        other => panic!("{path}: {other:?}"),
    }
}

fn parse(text: &str, kind: u32) -> u32 {
    // SAFETY: 読める所を渡す
    unsafe { v2_parse_and_validate(text.as_ptr(), text.len(), kind) }
}

fn format(text: &str) -> u32 {
    // SAFETY: 読める所を渡す
    unsafe { v2_format(text.as_ptr(), text.len()) }
}

fn compile(castles: &str, strategies: &str) -> u32 {
    // SAFETY: 読める所を渡す
    unsafe {
        v2_compile_engine(
            castles.as_ptr(),
            castles.len(),
            strategies.as_ptr(),
            strategies.len(),
        )
    }
}

fn scan(handle: u32, games: &[&str], options: &str) -> u32 {
    let moves: Vec<u8> = games.iter().flat_map(|game| encode(game)).collect();
    let lens: Vec<u8> = games
        .iter()
        .flat_map(|game| (game.split_whitespace().count() as u32).to_le_bytes())
        .collect();
    // SAFETY: 読める所を渡す
    unsafe {
        v2_scan_games(
            handle,
            moves.as_ptr(),
            moves.len(),
            lens.as_ptr(),
            games.len(),
            options.as_ptr(),
            options.len(),
        )
    }
}

fn progress(handle: u32, usis: &str, ply: u32, side: u32, options: &str) -> u32 {
    let moves = encode(usis);
    // SAFETY: 読める所を渡す
    unsafe {
        v2_inspect_progress(
            handle,
            moves.as_ptr(),
            moves.len(),
            ply,
            side,
            options.as_ptr(),
            options.len(),
        )
    }
}

fn castles() -> String {
    let body = format!(
        "=== name: 囲い\nid: kakoi\n\n{}",
        grid(&[(6, "P . . . . . . . .")])
    );
    catalog_text(CatalogKind::Castle, &body)
}

fn strategies() -> String {
    let body = format!(
        "=== name: 戦法\nrequires: castle:囲い\n\n{}",
        grid(&[(6, ". . P . . . . . .")])
    );
    catalog_text(CatalogKind::Strategy, &body)
}

#[test]
fn parse_a_catalog_text_and_its_json() {
    assert_eq!(parse(&castles(), 0), 0);
    let first = json();
    assert_eq!(string(&first, "ir.kind"), "castle");
    assert_eq!(string(&first, "ir.entries.0.name"), "囲い");
    assert_eq!(len(&first, "diagnostics"), 0);
    // 出てきた JSON を入れ直しても同じ
    let ir = at(&first, "ir").write();
    assert_eq!(parse(&ir, 0), 0);
    assert_eq!(json(), first);
}

#[test]
fn parse_reports_diagnostics_with_the_ir() {
    let text = catalog_text(CatalogKind::Strategy, "=== name: x\nrequires: 無い\n");
    assert_eq!(parse(&text, 0), 0);
    let found = json();
    assert_eq!(string(&found, "ir.entries.0.name"), "x");
    assert_eq!(string(&found, "diagnostics.0.code"), "E006");
    assert_eq!(string(&found, "diagnostics.0.severity"), "error");
    assert_eq!(string(&found, "diagnostics.0.definition"), "x");
    assert_eq!(at(&found, "diagnostics.0.span.line"), &Json::Int(5));
}

#[test]
fn parse_failures_have_no_ir() {
    for text in ["", "=== name: x", "{", "{}", "version: 1\nkind: castle\n"] {
        assert_eq!(parse(text, 0), 0, "{text}");
        let found = json();
        assert_eq!(at(&found, "ir"), &Json::Null, "{text}");
        assert!(len(&found, "diagnostics") > 0, "{text}");
    }
}

#[test]
fn parse_a_single_definition() {
    let text = "version: 2\n=== name: 居玉\nrole: fallback\nevaluate: game_end\nigyoku: true\n";
    assert_eq!(parse(text, 1), 0);
    let found = json();
    assert_eq!(string(&found, "ir.entryType"), "formation");
    assert_eq!(len(&found, "diagnostics"), 0);
    let ir = at(&found, "ir").write();
    assert_eq!(parse(&ir, 0), 0);
    assert_eq!(json(), found);
    // 戦法としては役割が合わない
    assert_eq!(parse(text, 2), 0);
    assert!(output().contains("\"E015\""));
}

#[test]
fn format_returns_plain_canonical_text() {
    let text = castles();
    assert_eq!(parse(&text, 0), 0);
    let ir = at(&json(), "ir").write();
    assert_eq!(format(&ir), 0);
    let formatted = output();
    assert_eq!(
        formatted,
        format_v2_catalog(&CatalogIR::from_json(&ir).unwrap()).unwrap()
    );
    assert_eq!(parse(&formatted, 0), 0);
    assert_eq!(at(&json(), "ir").write(), ir);
    // 1 定義には version が付く
    let entry = CatalogIR::from_json(&ir).unwrap().entries.remove(0);
    assert_eq!(format(&entry.to_canonical_json()), 0);
    assert!(output().starts_with("version: 2\n=== name: 囲い\n"));
}

#[test]
fn format_rejects_what_is_not_ir() {
    for text in ["", "version: 2", "{}", "[]"] {
        assert_eq!(format(text), 1, "{text}");
        assert!(!string(&json(), "error").is_empty());
    }
}

#[test]
fn v1_texts_become_ir() {
    let text = "=== name: x\nside: ibisha\nvisited: R 2 8\nboard: B\n\n".to_string()
        + &grid(&[(6, ". . P . . . . . .")]);
    // SAFETY: 読める所を渡す
    let status = unsafe { v2_parse_v1_to_ir(text.as_ptr(), text.len(), 2) };
    assert_eq!(status, 0, "{}", output());
    let found = json();
    assert_eq!(string(&found, "ir.kind"), "strategy");
    assert_eq!(string(&found, "advisories.0.kind"), "tautological_visited");
    assert_eq!(len(&found, "diagnostics"), 0);
    // SAFETY: 読める所を渡す
    unsafe {
        assert_eq!(v2_parse_v1_to_ir(text.as_ptr(), text.len(), 0), 1);
        let broken = "=== name: x\nside: どこか\n";
        assert_eq!(v2_parse_v1_to_ir(broken.as_ptr(), broken.len(), 1), 0);
    }
    assert_eq!(at(&json(), "ir"), &Json::Null);
}

#[test]
fn scan_many_games() {
    let handle = compile(&castles(), &strategies());
    assert!(handle > 0, "{}", output());
    let compiled = json();
    assert_eq!(string(&compiled, "definitions.0.id"), "kakoi");
    assert_eq!(string(&compiled, "definitions.1.kind"), "strategy");

    assert_eq!(scan(handle, &["7g7f 3c3d 9g9f", "", "7g7f"], ""), 0);
    let found = json();
    assert_eq!(len(&found, "games"), 3);
    assert_eq!(at(&found, "games.0.legalPlies"), &Json::Int(3));
    let event = at(&found, "games.0.strategies.events.0");
    assert_eq!(
        event.write(),
        "{\"defId\":1,\"kind\":\"strategy\",\"id\":\"戦法\",\"name\":\"戦法\",\
         \"side\":\"black\",\"ply\":3,\"variantIndex\":0}"
    );
    assert_eq!(at(&found, "games.0.strategies.mainTags.black"), event);
    assert_eq!(at(&found, "games.0.strategies.mainTags.white"), &Json::Null);
    assert_eq!(len(&found, "games.2.castles.events"), 0);
    assert!(!output().contains("rankedTags"));

    assert_eq!(scan(handle, &["7g7f 3c3d 9g9f"], "{\"ranked\":true}"), 0);
    let ranked = json();
    assert_eq!(at(&ranked, "games.0.strategies.rankedTags.black.0"), event);
    // SAFETY: 整数だけを渡す
    unsafe { v2_free_engine(handle) };
}

#[test]
fn scan_options_and_errors() {
    let handle = compile(&castles(), &strategies());
    let text = "{\"moverOnly\":false}";
    assert_eq!(scan(handle, &["7g7f 3c3d 9g9f"], text), 0);
    for options in [
        "[]",
        "{",
        "{\"x\":1}",
        "{\"moverOnly\":1}",
        "{\"exclude\":[]}",
    ] {
        assert_eq!(scan(handle, &["7g7f"], options), 1, "{options}");
        assert!(!string(&json(), "error").is_empty());
    }
    let moves = encode("7g7f 3c3d");
    for lens in [vec![1u32], vec![3], vec![u32::MAX, u32::MAX], vec![]] {
        let bytes: Vec<u8> = lens.iter().flat_map(|n| n.to_le_bytes()).collect();
        // SAFETY: 読める所を渡す
        let status = unsafe {
            v2_scan_games(
                handle,
                moves.as_ptr(),
                moves.len(),
                bytes.as_ptr(),
                lens.len(),
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(status, 1, "{lens:?}");
    }
    // SAFETY: null は読まれずに断られる
    unsafe {
        let status = v2_scan_games(
            handle,
            std::ptr::null(),
            5,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
        );
        assert_eq!(status, 1);
        v2_free_engine(handle);
        v2_free_engine(handle);
        v2_free_engine(0);
    }
    assert_eq!(scan(handle, &["7g7f"], ""), 1);
    assert_eq!(scan(0, &["7g7f"], ""), 1);
}

#[test]
fn compile_failures_return_zero() {
    assert_eq!(compile("", &strategies()), 0);
    assert!(len(&json(), "diagnostics") > 0);
    let alone = catalog_text(CatalogKind::Castle, "=== name: 別\nwhere: K in board\n");
    assert_eq!(compile(&alone, &strategies()), 0);
    assert_eq!(string(&json(), "diagnostics.0.code"), "E006");
    let bad = [0xff_u8, 0xfe];
    // SAFETY: 読める所を渡す
    let handle = unsafe { v2_compile_engine(bad.as_ptr(), 2, std::ptr::null(), 0) };
    assert_eq!(handle, 0);
    assert!(output().contains("UTF-8"));
}

#[test]
fn handles_are_reused_after_free() {
    let first = compile(&castles(), &strategies());
    let second = compile(&castles(), &strategies());
    assert_ne!(first, second);
    // SAFETY: 整数だけを渡す
    unsafe { v2_free_engine(first) };
    assert_eq!(compile(&castles(), &strategies()), first);
    assert_eq!(scan(second, &["9g9f"], ""), 0);
    // SAFETY: 整数だけを渡す
    unsafe {
        v2_free_engine(first);
        v2_free_engine(second);
    }
}

#[test]
fn progress_as_json() {
    let handle = compile(&castles(), &strategies());
    assert_eq!(progress(handle, "7g7f 3c3d", 2, 0, ""), 0);
    let found = json();
    assert_eq!(string(&found, "0.name"), "囲い");
    assert_eq!(at(&found, "0.oneAway"), &Json::Bool(true));
    assert_eq!(
        at(&found, "0.missing.0").write(),
        "{\"kind\":\"cell\",\"square\":{\"file\":9,\"rank\":6},\
         \"expected\":{\"kind\":\"pieces\",\"owner\":\"self\",\"pieces\":[\"P\"],\
         \"negated\":false},\"notDropped\":false}"
    );
    // 9六歩 で囲いが成立し、同じ手で戦法の前提が揃う
    assert_eq!(
        at(&found, "1.missing.0").write(),
        "{\"kind\":\"prerequisite\",\"targetDefId\":0,\"side\":\"black\"}"
    );
    assert_eq!(at(&found, "1.oneAway"), &Json::Bool(true));
    assert_eq!(at(&found, "1.matchedCount"), &Json::Int(1));
    assert_eq!(at(&found, "1.totalCount"), &Json::Int(2));

    assert_eq!(progress(handle, "7g7f", 1, 0, "{\"exclude\":[0]}"), 0);
    assert_eq!(string(&json(), "0.name"), "戦法");
    for (ply, side, options) in [
        (5, 0, ""),
        (70_000, 0, ""),
        (1, 2, ""),
        (1, 0, "{\"ranked\":true}"),
        (1, 0, "{\"exclude\":[\"a\"]}"),
    ] {
        assert_eq!(progress(handle, "7g7f", ply, side, options), 1);
        assert!(!string(&json(), "error").is_empty());
    }
    // SAFETY: 整数だけを渡す
    unsafe { v2_free_engine(handle) };
}

#[test]
fn every_missing_kind_has_a_json_form() {
    let castles = catalog_text(CatalogKind::Castle, "=== name: 門\nwhere: K in board\n");
    let body = "=== name: x\nexcludes: any.castle:門\nply: min 9\nbishop_exchange: any\nigyoku: false\n\
                where: R in file 5\nhand: P*2 g\nunmoved: P 77\npath: S 57\nfinish: 55\n";
    let handle = compile(&castles, &catalog_text(CatalogKind::Strategy, body));
    assert!(handle > 0, "{}", output());
    assert_eq!(progress(handle, "7g7f", 1, 0, "{\"exclude\":[0]}"), 0);
    let found = json();
    let kinds: Vec<String> = (0..len(&found, "0.missing"))
        .map(|i| string(&found, &format!("0.missing.{i}.kind")))
        .collect();
    assert_eq!(
        kinds,
        [
            "region",
            "hand",
            "hand",
            "excluded",
            "ply",
            "finish",
            "unmoved",
            "path",
            "igyoku",
            "bishop_exchange"
        ]
    );
    assert_eq!(string(&found, "0.missing.3.side"), "any");
    assert_eq!(string(&found, "0.missing.2.owner"), "opponent");
    // SAFETY: 整数だけを渡す
    unsafe { v2_free_engine(handle) };
}
