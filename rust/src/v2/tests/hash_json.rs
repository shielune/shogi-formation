//! JSON の形と、検出に効く部分だけのハッシュ。

use super::super::hash::sha256;
use super::super::*;
use super::{formation, grid, strategy};

fn hash(text: &str) -> String {
    detection_hash(&strategy(text), "1").unwrap_or_else(|| panic!("no hash: {text}"))
}

#[test]
fn json_has_the_documented_shape() {
    let text = format!(
        "=== name: A\nid: a\nrequires: any.castle:C\nply: max 9\nwhere: r in files 6..9\nhand: B*2\n\
         unmoved: K 59\npath: B 88 -> 33+\nfinish: 88 > 33 + x [!P], 44 drop\nbishop_exchange: self\n\n{}",
        grid(&[(8, "_ ~ [G+P] ?1:S ?1:S ?2:* ?2:* . .")])
    );
    let json = strategy(&text).to_canonical_json();
    let expected = concat!(
        r#"{"entryType":"formation","id":"a","name":"A","aliases":[],"note":null,"belongsTo":[],"#,
        r#""role":"opening","refines":[],"requires":[{"side":"any","kind":"castle","target":"C"}],"#,
        r#""excludes":[],"evaluate":"on_move","shared":{"ply":{"min":null,"max":9},"noDrop":false,"#,
        r#""bishopExchange":{"initiator":"self","recaptureWithin":3,"maxPly":null},"igyoku":null,"#,
        r#""regions":[{"owner":"opponent","pieces":["R"],"files":[6,9],"ranks":[1,9]}],"#,
        r#""hands":[{"owner":"self","piece":"B","minCount":2}],"#,
        r#""unmoved":[{"owner":"self","piece":"K","square":{"file":5,"rank":9}}],"#,
        r#""paths":[{"owner":"self","pieces":["B"],"steps":[{"square":{"file":8,"rank":8},"promoted":false},"#,
        r#"{"square":{"file":3,"rank":3},"promoted":true}]}],"#,
        r#""finishMoves":[{"from":{"file":8,"rank":8},"to":{"file":3,"rank":3},"drop":false,"promote":true,"#,
        r#""capture":{"kind":"pieces","pieces":["P"],"negated":true}},"#,
        r#"{"from":null,"to":{"file":4,"rank":4},"drop":true,"promote":false,"capture":null}]},"#,
        r#""variants":[{"label":null,"constraints":{"ply":null,"noDrop":false,"bishopExchange":null,"#,
        r#""igyoku":null,"regions":[],"hands":[],"unmoved":[],"paths":[],"finishMoves":[]},"#,
        r#""cells":[{"square":{"file":9,"rank":8},"kind":"empty"},"#,
        r#"{"square":{"file":8,"rank":8},"kind":"any_piece","owner":"opponent"},"#,
        r#"{"square":{"file":7,"rank":8},"kind":"pieces","owner":"self","pieces":["G","+P"],"negated":false}],"#,
        r#""gridOrGroups":[{"groupId":1,"owner":"self","pieces":["S"],"squares":[{"file":6,"rank":8},{"file":5,"rank":8}]},"#,
        r#"{"groupId":2,"owner":"self","pieces":"any","squares":[{"file":4,"rank":8},{"file":3,"rank":8}]}]}]}"#,
    );
    assert_eq!(json, expected);
    assert_eq!(EntryIR::from_json(&json), Ok(strategy(&text)));

    let catalog = super::catalog(
        CatalogKind::Castle,
        "=== name: G\ngroup: true\nnote: \"\\\n",
    );
    assert_eq!(
        catalog.to_canonical_json(),
        r#"{"schemaVersion":2,"kind":"castle","entries":[{"entryType":"group","id":"G","name":"G","aliases":[],"belongsTo":[],"note":"\"\\"}]}"#
    );
}

#[test]
fn json_reading_is_strict_but_ignores_layout() {
    let entry = strategy("=== name: A\nigyoku: false\n");
    let json = entry.to_canonical_json();
    // 空白・キーの順・逃がし方の違いは同じ IR に落ちる
    let spaced = json
        .replace(':', " : ")
        .replace(',', ",\n ")
        .replace("\"A\"", "\"\\u0041\"");
    assert_eq!(EntryIR::from_json(&spaced), Ok(entry));
    for (from, to, message) in [
        ("\"igyoku\":false", "\"igyoku\":0", "$.shared.igyoku"),
        ("\"noDrop\":false,", "", "missing \"noDrop\""),
        (
            "\"aliases\":[]",
            "\"aliases\":[],\"extra\":1",
            "unknown key \"extra\"",
        ),
        (
            "\"aliases\":[]",
            "\"aliases\":[],\"aliases\":[]",
            "duplicate key",
        ),
        ("\"role\":\"opening\"", "\"role\":\"x\"", "$.role"),
        (
            "\"ply\":null",
            "\"ply\":{\"min\":1.5,\"max\":null}",
            "integers",
        ),
        (
            "\"ply\":null",
            "\"ply\":{\"min\":null,\"max\":null}",
            "$.shared.ply",
        ),
        ("formation", "other", "$.entryType"),
        ("}]}", "}]} x", "trailing"),
    ] {
        let broken = json.replacen(from, to, 1);
        assert_ne!(broken, json, "{from}");
        let error = EntryIR::from_json(&broken).err().unwrap_or_default();
        assert!(error.contains(message), "{from} -> {to}: {error}");
    }
    let empty = json
        .split_once("\"variants\":")
        .map(|(head, _)| format!("{head}\"variants\":[]}}"))
        .unwrap_or_default();
    assert!(EntryIR::from_json(&empty).is_err());
    let deep = "[".repeat(100_000);
    assert!(CatalogIR::from_json(&deep).is_err());
    assert!(CatalogIR::from_json(r#"{"schemaVersion":1,"kind":"castle","entries":[]}"#).is_err());
    for bad in [
        r#""\ud800""#,
        r#""\u00g0""#,
        "\"a",
        "01",
        "-1",
        "\"\n\"",
        r#""\é""#,
    ] {
        assert!(EntryIR::from_json(bad).is_err(), "{bad}");
    }
}

#[test]
fn json_reads_surrogate_pairs() {
    let entry = strategy("=== name: 🀄\nigyoku: false\n");
    let escaped = entry.to_canonical_json().replace('🀄', "\\ud83c\\udc04");
    assert_eq!(EntryIR::from_json(&escaped), Ok(entry));
}

#[test]
fn from_json_normalizes() {
    let mut entry = strategy(&format!(
        "=== name: A\n{}",
        grid(&[(1, "K . . . . . . . ."), (9, ". . . . . . . . G")])
    ));
    let expected = entry.clone();
    if let EntryIR::Formation(formation) = &mut entry {
        formation.variants[0].cells.reverse();
        formation.variants[0].label = Some("甲".to_string());
        formation.variants[0].constraints.igyoku = Some(true);
    }
    let json = entry.to_canonical_json();
    let read = EntryIR::from_json(&json).unwrap_or_else(|error| panic!("{error}"));
    let formation = read.formation().unwrap_or_else(|| panic!("group"));
    assert_eq!(
        formation.variants,
        expected
            .formation()
            .map(|f| f.variants.clone())
            .unwrap_or_default()
    );
    assert_eq!(formation.shared.igyoku, Some(true));
}

#[test]
fn sha256_matches_published_vectors() {
    let hex = |input: &[u8]| -> String {
        sha256(input)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    };
    assert_eq!(
        hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
}

#[test]
fn hash_ignores_what_does_not_affect_detection() {
    let base = "=== name: A\nigyoku: false\nrequires: X, Y\nwhere: R in board\nwhere: B in board\n";
    let expected = hash(base);
    for same in [
        "=== name: 別名\nigyoku: false\nrequires: X, Y\nwhere: R in board\nwhere: B in board\n",
        "=== name: A\nid: a\nrole: motif\naliases: B\nbelongs_to: C\nrefines: D\nnote: n\n\
         igyoku: false\nrequires: Y, X\nwhere: B in board\nwhere: R in board\n",
    ] {
        assert_eq!(hash(same), expected, "{same}");
    }
    for other in [
        "igyoku: true\nrequires: X, Y\nwhere: R in board\nwhere: B in board",
        "igyoku: false\nrequires: X\nwhere: R in board\nwhere: B in board",
        "igyoku: false\nrequires: X, opponent.Y\nwhere: R in board\nwhere: B in board",
        "igyoku: false\nrequires: X\nexcludes: Y\nwhere: R in board\nwhere: B in board",
        "igyoku: false\nrequires: X, Y\nwhere: R in board\nwhere: B in rank 8",
        "igyoku: false\nrequires: X, Y\nwhere: R in board\nwhere: B in board\nply: 3",
        "igyoku: false\nrequires: X, Y\nwhere: R in board\nwhere: B in board\nevaluate: game_end",
    ] {
        assert_ne!(
            hash(&format!("=== name: A\n{other}\n")),
            expected,
            "{other}"
        );
    }
    assert_ne!(detection_hash(&strategy(base), "2"), Some(expected));
}

#[test]
fn hash_ignores_group_numbers_and_variant_labels() {
    let text = |a: u8, b: u8, label: &str| {
        format!(
            "=== name: A\n--- variant: {label}\n{}--- variant: 乙\nigyoku: false\n",
            grid(&[(8, &format!("?{a}:G ?{a}:G ?{b}:S ?{b}:S . . . . ."))])
        )
    };
    assert_eq!(hash(&text(1, 2, "甲")), hash(&text(7, 3, "丙")));
}

#[test]
fn only_fallback_roles_reach_the_hash() {
    let castle = |role: &str| {
        let body = format!("=== name: A\nrole: {role}\nigyoku: true\n");
        let catalog = super::catalog(CatalogKind::Castle, &body);
        detection_hash(&catalog.entries[0], "1")
    };
    assert_eq!(castle("complete"), castle("transitional"));
    assert_ne!(castle("complete"), castle("fallback"));
    let group = strategy("=== name: G\ngroup: true\n");
    assert_eq!(detection_hash(&group, "1"), None);
    assert_eq!(
        formation("=== name: A\n").role,
        CatalogKind::Strategy.default_role()
    );
}
