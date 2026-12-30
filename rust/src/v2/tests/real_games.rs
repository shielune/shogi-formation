//! 実物の定義 (data/*.txt を v2 に移したもの) を、test/ の試験が使っている棋譜で回す。

use std::collections::BTreeSet;

use super::super::*;
use super::differential::{Game, check_progress};
use super::scan_support::{Linked, encode};
use crate::board::{BLACK, Position, WHITE};

const CASTLES: &str = include_str!("../../../../data/castles.txt");
const STRATEGIES: &str = include_str!("../../../../data/strategies.txt");

/// 検証器が断る 3 つ (E006 E016 E001)
const BROKEN: [&str; 3] = ["新型雁木", "戸辺流4→3戦法", "陽動振り飛車"];

const SOURCES: [&str; 10] = [
    include_str!("../../../../test/castle.test.ts"),
    include_str!("../../../../test/dsl-conditions.test.ts"),
    include_str!("../../../../test/header-requirement.test.ts"),
    include_str!("../../../../test/hierarchy.test.ts"),
    include_str!("../../../../test/match.test.ts"),
    include_str!("../../../../test/order.test.ts"),
    include_str!("../../../../test/strategy.test.ts"),
    include_str!("../../../../test/strategy-definitions.test.ts"),
    include_str!("../../../../test/technique.test.ts"),
    include_str!("../../../../test/wasm.test.ts"),
];

fn migrated(text: &str, kind: CatalogKind) -> CatalogIR {
    let mut catalog = parse_v1_to_ir(text, kind, V1Options::default())
        .unwrap()
        .catalog;
    catalog
        .entries
        .retain(|entry| !BROKEN.contains(&entry.name()));
    // 外した定義への参照も外す
    for entry in &mut catalog.entries {
        if let EntryIR::Formation(formation) = entry {
            let gone = |name: &String| BROKEN.contains(&name.as_str());
            formation.belongs_to.retain(|name| !gone(name));
            formation.refines.retain(|name| !gone(name));
            formation.requires.retain(|r| !gone(&r.target));
        }
    }
    catalog
}

fn real() -> Linked {
    Linked::new(
        migrated(CASTLES, CatalogKind::Castle),
        migrated(STRATEGIES, CatalogKind::Strategy),
    )
}

fn is_usi(token: &str) -> bool {
    let b = token.as_bytes();
    let square =
        |file: u8, rank: u8| (b'1'..=b'9').contains(&file) && (b'a'..=b'i').contains(&rank);
    matches!(b, [f, r, rest @ ..] if (square(*f, *r) || *r == b'*' && f.is_ascii_alphabetic())
        && matches!(rest, [f, r] | [f, r, b'+'] if square(*f, *r)))
}

/// 引用符に囲まれた、2 手以上の USI の列を拾う
fn games() -> Vec<String> {
    let mut games = BTreeSet::new();
    for source in SOURCES {
        for literal in source.split(['\'', '"', '`']) {
            let moves: Vec<&str> = literal.split_whitespace().collect();
            if moves.len() >= 2 && moves.iter().all(|usi| is_usi(usi)) {
                games.insert(moves.join(" "));
            }
        }
    }
    games.into_iter().collect()
}

#[test]
fn migrated_catalogs_compile() {
    let linked = real();
    assert_eq!(linked.engine.definitions().len(), 113 + 244 - 3);
    assert!(
        linked
            .engine
            .warnings()
            .iter()
            .all(|d| d.code == Code::W004)
    );
}

#[test]
fn real_games_match_the_reference() {
    let linked = real();
    let games = games();
    assert!(games.len() >= 30, "only {} games", games.len());
    let mut found = 0;
    for game in &games {
        let usis = encode(game);
        for mover_only in [true, false] {
            let scan = linked.scan_from(&Position::hirate(), &usis, mover_only);
            found += scan.castles.events.len() + scan.strategies.events.len();
        }
    }
    assert!(found > 200, "only {found} detections");
}

#[test]
fn real_games_progress_matches_the_reference() {
    let linked = real();
    let game = games().into_iter().max_by_key(String::len).unwrap();
    let game = Game {
        initial: Position::hirate(),
        usis: encode(&game),
    };
    let legal = linked
        .engine
        .scan_game(&game.usis, ScanOptions::default())
        .legal_plies;
    let mut away = 0;
    for ply in [4, 15, 24, usize::from(legal)] {
        for side in [BLACK, WHITE] {
            away += check_progress(&linked, &game, ply, side, true).1;
        }
    }
    assert!(away > 0);
}

#[test]
fn known_openings_are_named() {
    let linked = real();
    let names = |usis: &str, side: u8| -> Vec<String> {
        let scan = linked.scan_from(&Position::hirate(), &encode(usis), true);
        let events = scan.castles.events.iter().chain(&scan.strategies.events);
        events
            .filter(|event| event.side == side)
            .map(|event| linked.hit(event).0)
            .collect()
    };
    let castle = "7g7f 3c3d 2g2f 5c5d 3i4h 5d5e 5i6h 8b5b 6h7h 5a6b 7i6h 6b7b 4i5h 7b8b 2f2e 2b3c \
                  6h7g 5e5f 5g5f 5b5f 6g6f 5f5a 6f6e 3a4b 7g6f 4b5c 4h5g 7a7b 5h6g 5c5d";
    assert!(names(castle, WHITE).contains(&"片美濃囲い".to_string()));
}

/// 手元の棋譜の束で突き合わせる。1 行 1 局の USI:
/// `V2_KIFU=games.usi cargo test --release real_games::corpus -- --ignored --nocapture`
#[test]
#[ignore = "needs a game file in V2_KIFU"]
fn corpus() {
    let path = std::env::var("V2_KIFU").expect("V2_KIFU");
    let text = std::fs::read_to_string(path).unwrap();
    let linked = real();
    let games: Vec<Vec<u8>> = text.lines().map(encode).collect();
    let (mut found, mut plies) = (0, 0);
    let started = std::time::Instant::now();
    for usis in &games {
        for mover_only in [true, false] {
            let scan = linked.scan_from(&Position::hirate(), usis, mover_only);
            found += scan.castles.events.len() + scan.strategies.events.len();
            plies += usize::from(scan.legal_plies);
        }
    }
    println!(
        "{} games x 2, {plies} plies, {found} detections, all equal in {:?}",
        games.len(),
        started.elapsed()
    );
    let started = std::time::Instant::now();
    for usis in &games {
        std::hint::black_box(linked.engine.scan_game(usis, ScanOptions::default()));
    }
    println!("engine alone: {:?}", started.elapsed());
}
