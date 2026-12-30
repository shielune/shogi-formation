//! 定義 DSL v2 (docs/dsl-v2.md)。
//!
//! v1 の走査器 (この crate の他のモジュール) とは別に動く。入り口は次のとおり。
//!
//! - [`compile_v2_catalog`] / [`compile_v2_single`] — 本文を読んで検証までする。
//!   E010 から E014 の一部は IR に残らない書き方の誤りなので、本文から始めるときは
//!   `validate` だけでなくこちらを通す
//! - [`format_v2_catalog`] / [`format_v2_single`] — IR を唯一の正規の本文にする
//! - [`parse_v1_to_ir`] / [`parse_v1_single`] — v1 の本文を読むだけの変換
//! - [`validate_catalog`] / [`validate_linked`] — IR の意味の検証
//! - [`detection_hash`] — 検出に効く部分だけのハッシュ
//! - [`LinkedEngine`] — 囲いと戦法をつないだ走査器。代表の札は [`Ranking`]、
//!   「あと何が足りないか」は [`LinkedEngine::inspect_progress`]
//! - wasm_api.rs — 上のものを JSON で出し入れする WASM の関数

mod cells;
mod diagnostic;
mod engine;
mod format;
mod graph;
mod hash;
mod history;
mod ir;
mod ir_json;
mod json;
mod parser;
mod parser_values;
mod path_fsm;
mod plan;
mod progress;
mod ranking;
mod source;
mod v1_adapter;
mod v1_values;
mod validate;
mod validate_board;
mod wasm_api;

#[cfg(test)]
mod naive_ref;
#[cfg(test)]
mod tests;

pub use diagnostic::{Code, Diagnostic, EntrySpans, Field, Severity, SourceMap, Span};
pub use engine::{CatalogScan, Definition, DetectionEvent, GameScan, LinkedEngine, ScanOptions};
pub use format::{
    FormatError, format_v2_catalog, format_v2_catalog_with_comments, format_v2_entry,
    format_v2_single,
};
pub use hash::{detection_hash, detection_projection};
pub use history::{GameHistory, MAX_PLIES};
pub use ir::*;
pub use parser::{ParsedCatalog, ParsedEntry, parse_v2_catalog, parse_v2_single};
pub use path_fsm::{PathProgress, PathTable};
pub use progress::{
    ANY_SIDE, CellExpectation, HistoryMissingKind, MissingCondition, PlyOutOfRange, ProgressReport,
};
pub use ranking::Ranking;
pub use v1_adapter::{
    Advisory, AdvisoryKind, V1Import, V1Options, V1ParentKind, V1SingleImport, parse_v1_single,
    parse_v1_to_ir,
};
pub use validate::{validate_catalog, validate_entry, validate_linked};

/// 読んで検証する。誤りが 1 つでもあれば、読めた分も含めて全部の指摘を返す。
/// 通ったときの `warnings` には検証器の警告も入る
pub fn compile_v2_catalog(text: &str) -> Result<ParsedCatalog, Vec<Diagnostic>> {
    let mut parsed = parse_v2_catalog(text)?;
    let found = validate_catalog(&parsed.catalog, Some(&parsed.spans));
    parsed.warnings = accept(std::mem::take(&mut parsed.warnings), found)?;
    Ok(parsed)
}

/// 1 定義だけを読んで検証する。他の定義との関係 (E006 E007 E008 E016) は見られない
pub fn compile_v2_single(text: &str, kind: CatalogKind) -> Result<ParsedEntry, Vec<Diagnostic>> {
    let mut parsed = parse_v2_single(text, kind)?;
    let found = validate_entry(&parsed.entry, kind, Some(&parsed.spans));
    parsed.warnings = accept(std::mem::take(&mut parsed.warnings), found)?;
    Ok(parsed)
}

fn accept(
    warnings: Vec<Diagnostic>,
    found: Vec<Diagnostic>,
) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
    let all = combine(warnings, found);
    if all.iter().any(Diagnostic::is_error) {
        Err(all)
    } else {
        Ok(all)
    }
}

/// パーサの警告と検証器の指摘を合わせる
fn combine(mut warnings: Vec<Diagnostic>, found: Vec<Diagnostic>) -> Vec<Diagnostic> {
    // 1 つだけの変化が共通の条件と食い違うと名札が残り、W003 は検証器からも出る
    let known = warnings.clone();
    warnings.extend(found.into_iter().filter(|d| {
        d.code != Code::W003
            || !known
                .iter()
                .any(|w| (w.code, &w.definition) == (d.code, &d.definition))
    }));
    warnings
}
