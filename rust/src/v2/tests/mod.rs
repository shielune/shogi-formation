mod diagnostics;
mod differential;
mod features;
mod gating;
mod hash_json;
mod history;
mod parse_format;
mod progress;
mod ranking;
mod real_data;
mod real_games;
mod roundtrip;
mod scan_support;
mod v1;
mod wasm;

use super::{CatalogIR, CatalogKind, Code, Diagnostic, EntryIR, FormationIR};
use super::{parse_v2_catalog, parse_v2_single};

const EMPTY_ROW: &str = ". . . . . . . . .\n";

/// 指定した段だけを書いた盤面。残りは `.`
fn grid(rows: &[(usize, &str)]) -> String {
    (1..=9)
        .map(|rank| match rows.iter().find(|row| row.0 == rank) {
            Some((_, row)) => format!("{row}\n"),
            None => EMPTY_ROW.to_string(),
        })
        .collect()
}

fn catalog_text(kind: CatalogKind, body: &str) -> String {
    format!("version: 2\nkind: {}\n\n{body}", kind.as_str())
}

/// 読めるはずの戦法 1 つ
fn strategy(text: &str) -> EntryIR {
    match parse_v2_single(text, CatalogKind::Strategy) {
        Ok(parsed) => parsed.entry,
        Err(found) => panic!("{text}\n{}", listing(&found)),
    }
}

fn formation(text: &str) -> FormationIR {
    match strategy(text) {
        EntryIR::Formation(formation) => *formation,
        EntryIR::Group(group) => panic!("{} is a group", group.name),
    }
}

fn catalog(kind: CatalogKind, body: &str) -> CatalogIR {
    match parse_v2_catalog(&catalog_text(kind, body)) {
        Ok(parsed) => parsed.catalog,
        Err(found) => panic!("{body}\n{}", listing(&found)),
    }
}

fn listing(found: &[Diagnostic]) -> String {
    found.iter().map(|d| format!("{d}\n")).collect()
}

fn codes(found: &[Diagnostic]) -> Vec<Code> {
    found.iter().map(|d| d.code).collect()
}
