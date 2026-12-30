//! 実物の v1 カタログ (data/*.txt) を変換して検証する。

use std::collections::BTreeMap;

use super::super::*;
use super::{codes, listing};

const CASTLES: &str = include_str!("../../../../data/castles.txt");
const STRATEGIES: &str = include_str!("../../../../data/strategies.txt");

const KEEP: V1Options = V1Options {
    keep_tautological_visited: true,
};

fn import(text: &str, kind: CatalogKind, options: V1Options) -> V1Import {
    parse_v1_to_ir(text, kind, options).unwrap_or_else(|found| panic!("{}", listing(&found)))
}

fn both(options: V1Options) -> [V1Import; 2] {
    [
        import(CASTLES, CatalogKind::Castle, options),
        import(STRATEGIES, CatalogKind::Strategy, options),
    ]
}

fn linked(options: V1Options) -> Vec<Diagnostic> {
    let [castles, strategies] = both(options);
    validate_linked(
        &castles.catalog,
        &strategies.catalog,
        Some((&castles.spans, &strategies.spans)),
    )
}

#[test]
fn every_definition_is_imported() {
    let [castles, strategies] = both(V1Options::default());
    assert_eq!(castles.catalog.entries.len(), 113);
    assert_eq!(strategies.catalog.entries.len(), 244);
    let groups: Vec<&str> = strategies
        .catalog
        .entries
        .iter()
        .filter(|entry| entry.formation().is_none())
        .map(EntryIR::name)
        .collect();
    assert_eq!(groups, ["その他", "居飛車", "振り飛車"]);
    assert!(castles.header_comments[0].starts_with("# Castle / strategy definitions"));
}

#[test]
fn known_broken_definitions_are_rejected() {
    let found = linked(V1Options::default());
    let errors: Vec<(Code, &str)> = found
        .iter()
        .filter(|d| d.is_error())
        .map(|d| (d.code, d.definition.as_deref().unwrap_or("")))
        .collect();
    assert_eq!(
        errors,
        [
            (Code::E006, "新型雁木"),
            (Code::E016, "戸辺流4→3戦法"),
            (Code::E001, "陽動振り飛車"),
        ],
        "{}",
        listing(&found)
    );
}

#[test]
fn tautological_visited_is_reported_or_dropped() {
    let count = |found: &[Diagnostic]| found.iter().filter(|d| d.code == Code::W001).count();
    assert_eq!(count(&linked(KEEP)), 23);
    assert_eq!(count(&linked(V1Options::default())), 0);
    let dropped = both(V1Options::default())
        .iter()
        .flat_map(|import| &import.advisories)
        .filter(|advisory| advisory.kind == AdvisoryKind::TautologicalVisited)
        .count();
    assert_eq!(dropped, 23);
}

#[test]
fn diagnostics_point_at_the_v1_source() {
    for found in linked(KEEP) {
        let text = match found.catalog {
            Some(CatalogKind::Castle) => CASTLES,
            _ => STRATEGIES,
        };
        let span = found.span.unwrap_or_else(|| panic!("no span: {found}"));
        let line = text.lines().nth(span.line as usize - 1).unwrap_or("");
        let end = span.column + span.length - 1;
        assert!(end as usize <= line.chars().count(), "{found}: {line}");
        if found.code == Code::W001 {
            assert!(line.starts_with("visited:"), "{found}: {line}");
        }
    }
}

#[test]
fn migrated_catalogs_round_trip() {
    for options in [V1Options::default(), KEEP] {
        for import in both(options) {
            let text = format_v2_catalog_with_comments(&import.catalog, &import.header_comments)
                .unwrap_or_else(|error| panic!("{error}"));
            let parsed = parse_v2_catalog(&text).unwrap_or_else(|f| panic!("{}", listing(&f)));
            assert_eq!(parsed.catalog, import.catalog);
            assert_eq!(parsed.header_comments, import.header_comments);
            assert!(parsed.warnings.is_empty());
            let again = format_v2_catalog_with_comments(&parsed.catalog, &parsed.header_comments);
            assert_eq!(again.as_deref(), Ok(text.as_str()));
            // 位置の出どころが変わっても、言うことは同じ
            let before = validate_catalog(&import.catalog, Some(&import.spans));
            let after = validate_catalog(&parsed.catalog, Some(&parsed.spans));
            assert_eq!(codes(&before), codes(&after));

            let json = import.catalog.to_canonical_json();
            assert_eq!(CatalogIR::from_json(&json), Ok(import.catalog));
        }
    }
}

/// `cargo test real_data::report -- --ignored --nocapture` で全部の指摘を見る
#[test]
#[ignore = "prints the full report"]
fn report() {
    for (label, options) in [("default", V1Options::default()), ("keep", KEEP)] {
        let found = linked(options);
        let mut counts: BTreeMap<Code, usize> = BTreeMap::new();
        for d in &found {
            *counts.entry(d.code).or_default() += 1;
        }
        println!("== {label}: {counts:?}");
        for d in found.iter().filter(|d| d.code != Code::W004) {
            println!("{d}");
        }
    }
    for import in both(V1Options::default()) {
        let mut counts: BTreeMap<AdvisoryKind, usize> = BTreeMap::new();
        for advisory in &import.advisories {
            *counts.entry(advisory.kind).or_default() += 1;
        }
        println!("== {:?} advisories: {counts:?}", import.catalog.kind);
        for advisory in &import.advisories {
            println!("{advisory:?}");
        }
        let w004 = validate_catalog(&import.catalog, None)
            .iter()
            .filter(|d| d.code == Code::W004)
            .count();
        println!("W004: {w004}");
    }
}
