//! v2 を WASM に書き出す関数。文字列は UTF-8、構造のあるものは JSON で出し入れする。
//!
//! 入力の領域は v1 と同じく `alloc` で確保して渡し、戻ったら `dealloc` で返す。長さが 0 なら
//! null でもよい。結果は v2 専用の出力域に書き、`v2_out_ptr` と `v2_out_len` (バイト数) で
//! 読む。次に `v2_out_*` でない v2 の関数を呼ぶまで残る。
//!
//! | 関数 | 返す値 | 出力域 |
//! |---|---|---|
//! | `v2_parse_and_validate(text, kind)` | status | `{ir, diagnostics}` |
//! | `v2_format(ir)` | status | v2 の本文 (JSON ではない) |
//! | `v2_parse_v1_to_ir(text, kind)` | status | `{ir, advisories, diagnostics}` |
//! | `v2_compile_engine(castles, strategies)` | handle か 0 | `{definitions, diagnostics}` |
//! | `v2_scan_games(handle, moves, lens, options)` | status | `{games: [...]}` |
//! | `v2_inspect_progress(handle, moves, ply, side, options)` | status | `ProgressReport[]` |
//! | `v2_free_engine(handle)` | 無し | 空 |
//!
//! - status は 0 が成功。1 のときの出力域は `{"error": "..."}`。本文や IR の誤りは失敗でなく、
//!   `ir: null` か誤りの混じった `diagnostics` で返す
//! - `kind` は 0 が指定無し、1 が囲い、2 が戦法。`v2_parse_and_validate` の本文は、0 なら
//!   カタログ、1 か 2 ならその種別の 1 定義として読む。JSON の IR はカタログか 1 定義かを
//!   中身で見分ける (`kind` は分類の節 1 つのときだけ見る)
//! - `castles` と `strategies` は IR の JSON でも v2 の本文でもよい
//! - `moves` は lib.rs の「棋譜の符号」(1 手 5 バイト)、`lens` は局ごとの手数の u32 の列
//! - `options` は JSON で、省く (長さ 0) か項目を欠けば既定。走査は `moverOnly` (既定 true) と
//!   `ranked` (既定 false。`rankedTags` も返す)、進み具合は `moverOnly` と `exclude`
//!   (飛ばす `defId` の列)
//! - 陣営は入力では 0 が先手で 1 が後手、出力では `"black"` と `"white"`

use std::cell::RefCell;
use std::fmt::Write;

use super::diagnostic::{Code, Diagnostic};
use super::engine::{CatalogScan, DetectionEvent, GameScan, LinkedEngine, ScanOptions};
use super::format::{format_v2_catalog, format_v2_single};
use super::ir::{BoardCellIR, CatalogIR, CatalogKind, CellMatcher, EntryIR, PieceCode, SquareIR};
use super::ir_json::{
    array, catalog_json, cell_json, entry_json, nullable, object, square_json, text,
};
use super::json::Json;
use super::progress::{ANY_SIDE, HistoryMissingKind, MissingCondition, ProgressReport};
use super::v1_adapter::{Advisory, V1Options, parse_v1_to_ir};
use super::validate::{validate_catalog, validate_entry};
use super::{combine, parse_v2_catalog, parse_v2_single};
use crate::ffi::bytes;
use crate::scan::MOVE_BYTES;

const OK: u32 = 0;
const FAILED: u32 = 1;

struct Compiled {
    engine: LinkedEngine,
    /// `defId` ごとの、検出の JSON の決まった部分
    labels: Vec<String>,
}

#[derive(Default)]
struct Api {
    /// handle - 1 → 走査器。返した所は None
    engines: Vec<Option<Box<Compiled>>>,
    out: String,
}

thread_local! {
    static API: RefCell<Api> = RefCell::new(Api::default());
}

/// 結果を出力域に置いて status を返す
fn finish(result: Result<String, String>) -> u32 {
    let (status, out) = match result {
        Ok(out) => (OK, out),
        Err(error) => (FAILED, object([("error", text(&error))]).write()),
    };
    API.with_borrow_mut(|api| api.out = out);
    status
}

/// # Safety
///
/// `ptr` から `len` バイトが、返した文字列を使うあいだ読めること
unsafe fn string<'a>(ptr: *const u8, len: usize) -> Result<&'a str, String> {
    // SAFETY: 呼び出し側が保証する
    let raw = unsafe { bytes(ptr, len) }.ok_or("null pointer with a non-zero length")?;
    std::str::from_utf8(raw).map_err(|error| format!("input is not UTF-8: {error}"))
}

fn kind_of(kind: u32) -> Result<Option<CatalogKind>, String> {
    match kind {
        0 => Ok(None),
        1 => Ok(Some(CatalogKind::Castle)),
        2 => Ok(Some(CatalogKind::Strategy)),
        _ => Err(format!("unknown catalog kind {kind}")),
    }
}

fn diagnostics_json(found: &[Diagnostic]) -> Json {
    array(found, |d| {
        object([
            ("code", text(d.code.as_str())),
            ("severity", text(d.severity.as_str())),
            ("catalog", nullable(d.catalog, |kind| text(kind.as_str()))),
            ("definition", nullable(d.definition.as_deref(), text)),
            ("variant", nullable(d.variant.as_deref(), text)),
            (
                "span",
                nullable(d.span, |span| {
                    object([
                        ("line", Json::Int(span.line)),
                        ("column", Json::Int(span.column)),
                        ("length", Json::Int(span.length)),
                    ])
                }),
            ),
            ("message", text(&d.message)),
        ])
    })
}

/// 読めたものと指摘。読めなければ指摘だけ
type Reading<T> = Result<(T, Vec<Diagnostic>), Vec<Diagnostic>>;

enum Document {
    Catalog(CatalogIR),
    Entry(EntryIR, CatalogKind),
}

fn is_json(source: &str) -> bool {
    source.trim_start().starts_with('{')
}

fn bad_json(message: String) -> Vec<Diagnostic> {
    vec![Diagnostic::new(Code::E000, message)]
}

fn read_json(source: &str, kind: Option<CatalogKind>) -> Result<Document, String> {
    let is_entry = match Json::parse(source)? {
        Json::Object(members) => members.iter().any(|(key, _)| key == "entryType"),
        _ => false,
    };
    if !is_entry {
        return CatalogIR::from_json(source).map(Document::Catalog);
    }
    let entry = EntryIR::from_json(source)?;
    let kind = entry
        .formation()
        .map(|formation| formation.role.kind())
        .or(kind)
        .unwrap_or(CatalogKind::Strategy);
    Ok(Document::Entry(entry, kind))
}

fn read_catalog(source: &str) -> Reading<CatalogIR> {
    if is_json(source) {
        return CatalogIR::from_json(source)
            .map(|catalog| (catalog, Vec::new()))
            .map_err(bad_json);
    }
    let parsed = parse_v2_catalog(source)?;
    let found = validate_catalog(&parsed.catalog, Some(&parsed.spans));
    Ok((parsed.catalog, combine(parsed.warnings, found)))
}

/// 読んで検証する
fn read_document(source: &str, kind: Option<CatalogKind>) -> Reading<Document> {
    if is_json(source) {
        let document = read_json(source, kind).map_err(bad_json)?;
        let found = match &document {
            Document::Catalog(catalog) => validate_catalog(catalog, None),
            Document::Entry(entry, kind) => validate_entry(entry, *kind, None),
        };
        return Ok((document, found));
    }
    let Some(kind) = kind else {
        return read_catalog(source).map(|(catalog, found)| (Document::Catalog(catalog), found));
    };
    let parsed = parse_v2_single(source, kind)?;
    let found = validate_entry(&parsed.entry, kind, Some(&parsed.spans));
    Ok((
        Document::Entry(parsed.entry, kind),
        combine(parsed.warnings, found),
    ))
}

fn parse_and_validate(source: &str, kind: u32) -> Result<String, String> {
    let (ir, found) = match read_document(source, kind_of(kind)?) {
        Ok((Document::Catalog(catalog), found)) => (catalog_json(&catalog), found),
        Ok((Document::Entry(entry, _), found)) => (entry_json(&entry), found),
        Err(found) => (Json::Null, found),
    };
    Ok(object([("ir", ir), ("diagnostics", diagnostics_json(&found))]).write())
}

fn format(source: &str) -> Result<String, String> {
    match read_json(source, None)? {
        Document::Catalog(catalog) => format_v2_catalog(&catalog),
        Document::Entry(entry, kind) => format_v2_single(&entry, kind),
    }
    .map_err(|error| error.to_string())
}

fn advisory_json(advisory: &Advisory) -> Json {
    object([
        ("kind", text(advisory.kind.as_str())),
        ("definition", text(&advisory.definition)),
        ("line", Json::Int(advisory.line)),
        ("message", text(&advisory.message)),
    ])
}

fn parse_v1(source: &str, kind: u32) -> Result<String, String> {
    let kind = kind_of(kind)?.ok_or("a v1 text needs a catalog kind")?;
    let (ir, advisories, found) = match parse_v1_to_ir(source, kind, V1Options::default()) {
        Ok(import) => (
            catalog_json(&import.catalog),
            import.advisories,
            validate_catalog(&import.catalog, Some(&import.spans)),
        ),
        Err(found) => (Json::Null, Vec::new(), found),
    };
    Ok(object([
        ("ir", ir),
        ("advisories", array(&advisories, advisory_json)),
        ("diagnostics", diagnostics_json(&found)),
    ])
    .write())
}

fn compile(castles: &str, strategies: &str) -> Result<LinkedEngine, Vec<Diagnostic>> {
    // 片方が読めなくても、もう片方の誤りまで見せる
    match (read_catalog(castles), read_catalog(strategies)) {
        (Ok((castles, _)), Ok((strategies, _))) => LinkedEngine::compile(&castles, &strategies),
        (a, b) => Err([a.err(), b.err()].into_iter().flatten().flatten().collect()),
    }
}

/// `{"defId":0,"kind":"castle","id":"...","name":"..."` まで。閉じない
fn label(def_id: usize, engine: &LinkedEngine) -> String {
    let definition = &engine.definitions()[def_id];
    let mut json = object([
        ("defId", Json::Int(def_id as u32)),
        ("kind", text(definition.kind.as_str())),
        ("id", text(&definition.id)),
        ("name", text(&definition.name)),
    ])
    .write();
    json.pop();
    json
}

const SIDES: [&str; 2] = ["black", "white"];

struct Options {
    scan: ScanOptions,
    ranked: bool,
    exclude: Vec<u32>,
}

/// `allowed` に無い項目は断る
fn read_options(source: &str, allowed: &[&str]) -> Result<Options, String> {
    let mut options = Options {
        scan: ScanOptions::default(),
        ranked: false,
        exclude: Vec::new(),
    };
    if source.is_empty() {
        return Ok(options);
    }
    let Json::Object(members) = Json::parse(source)? else {
        return Err("options must be an object".to_string());
    };
    for (key, value) in members {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("unknown option \"{key}\""));
        }
        match (key.as_str(), value) {
            ("moverOnly", Json::Bool(value)) => options.scan.mover_only = value,
            ("ranked", Json::Bool(value)) => options.ranked = value,
            ("exclude", Json::Array(items)) => {
                for item in items {
                    let Json::Int(def_id) = item else {
                        return Err("\"exclude\" must hold defIds".to_string());
                    };
                    options.exclude.push(def_id);
                }
            }
            _ => return Err(format!("option \"{key}\" has a wrong type")),
        }
    }
    Ok(options)
}

/// `items` をコンマで区切って書く
fn join<T>(out: &mut String, items: &[T], mut write: impl FnMut(&mut String, &T)) {
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write(out, item);
    }
}

impl Compiled {
    fn write_event(&self, out: &mut String, event: &DetectionEvent) {
        out.push_str(&self.labels[event.def_id as usize]);
        let _ = write!(
            out,
            ",\"side\":\"{}\",\"ply\":{},\"variantIndex\":{}}}",
            SIDES[usize::from(event.side)],
            event.ply,
            event.variant_index
        );
    }

    fn write_catalog(&self, out: &mut String, kind: CatalogKind, scan: &CatalogScan, ranked: bool) {
        out.push_str("{\"events\":[");
        join(out, &scan.events, |out, event| self.write_event(out, event));
        out.push_str("],\"mainTags\":{");
        join(out, &[0, 1], |out, &side| {
            let _ = write!(out, "\"{}\":", SIDES[side]);
            match &scan.main_tags[side] {
                Some(event) => self.write_event(out, event),
                None => out.push_str("null"),
            }
        });
        out.push('}');
        if ranked {
            out.push_str(",\"rankedTags\":{");
            join(out, &[0u8, 1], |out, &side| {
                let _ = write!(out, "\"{}\":[", SIDES[usize::from(side)]);
                let tags = self.engine.ranking(kind).rank_main_tags(&scan.events, side);
                join(out, &tags, |out, event| self.write_event(out, event));
                out.push(']');
            });
            out.push('}');
        }
        out.push('}');
    }

    fn write_game(&self, out: &mut String, scan: &GameScan, ranked: bool) {
        let _ = write!(out, "{{\"legalPlies\":{},\"castles\":", scan.legal_plies);
        self.write_catalog(out, CatalogKind::Castle, &scan.castles, ranked);
        out.push_str(",\"strategies\":");
        self.write_catalog(out, CatalogKind::Strategy, &scan.strategies, ranked);
        out.push('}');
    }

    fn scan(&self, moves: &[u8], lens: &[u8], options: &str) -> Result<String, String> {
        let options = read_options(options, &["moverOnly", "ranked"])?;
        let mut rest = moves;
        let mut out = String::from("{\"games\":[");
        for (i, len) in lens.as_chunks::<4>().0.iter().enumerate() {
            let split = (u32::from_le_bytes(*len) as usize)
                .checked_mul(MOVE_BYTES)
                .and_then(|len| rest.split_at_checked(len));
            let Some((game, tail)) = split else {
                return Err("the moves are shorter than the game lengths".to_string());
            };
            rest = tail;
            if i > 0 {
                out.push(',');
            }
            let scan = self.engine.scan_game(game, options.scan);
            self.write_game(&mut out, &scan, options.ranked);
        }
        if !rest.is_empty() {
            return Err("the moves are longer than the game lengths".to_string());
        }
        out.push_str("]}");
        Ok(out)
    }

    fn progress(&self, moves: &[u8], ply: u32, side: u32, options: &str) -> Result<String, String> {
        let options = read_options(options, &["moverOnly", "exclude"])?;
        if !moves.len().is_multiple_of(MOVE_BYTES) {
            return Err("the moves are not a multiple of 5 bytes".to_string());
        }
        let ply = u16::try_from(ply).map_err(|_| format!("ply {ply} is out of range"))?;
        let side = u8::try_from(side)
            .ok()
            .filter(|side| *side < 2)
            .ok_or_else(|| format!("side must be 0 or 1, got {side}"))?;
        let reports = self
            .engine
            .inspect_progress(moves, ply, side, &options.exclude, options.scan)
            .map_err(|error| error.to_string())?;
        let mut out = String::from("[");
        join(&mut out, &reports, |out, report| {
            self.write_report(out, report);
        });
        out.push(']');
        Ok(out)
    }

    fn write_report(&self, out: &mut String, report: &ProgressReport) {
        out.push_str(&self.labels[report.def_id as usize]);
        let _ = write!(
            out,
            ",\"variantIndex\":{},\"matchedCount\":{},\"totalCount\":{},\"oneAway\":{},\
             \"missing\":{}}}",
            report.variant_index,
            report.matched_count,
            report.total_count,
            report.one_away,
            array(&report.missing, missing_json).write()
        );
    }
}

fn side_json(side: u8) -> Json {
    text(if side == ANY_SIDE {
        "any"
    } else {
        SIDES[usize::from(side)]
    })
}

fn missing_json(missing: &MissingCondition) -> Json {
    let index = |kind: &str, name: &'static str, index: u16| {
        object([("kind", text(kind)), (name, Json::Int(index.into()))])
    };
    match *missing {
        MissingCondition::Cell { square, expected } => {
            // 升は盤の上のもの。求める中身だけを定義の升と同じ形で書く
            let square = SquareIR::from_index(usize::from(square));
            object([
                ("kind", text("cell")),
                ("square", nullable(square, square_json)),
                ("expected", matcher_json(expected.matcher)),
                ("notDropped", Json::Bool(expected.not_dropped)),
            ])
        }
        MissingCondition::Region { region_index } => index("region", "regionIndex", region_index),
        MissingCondition::Hand {
            owner,
            piece,
            need,
            have,
        } => object([
            ("kind", text("hand")),
            ("owner", text(if owner == 0 { "self" } else { "opponent" })),
            ("piece", text(PieceCode::ALL[usize::from(piece)].as_str())),
            ("need", Json::Int(need.into())),
            ("have", Json::Int(have.into())),
        ]),
        MissingCondition::Prerequisite {
            target_def_id,
            side,
        } => object([
            ("kind", text("prerequisite")),
            ("targetDefId", Json::Int(target_def_id)),
            ("side", side_json(side)),
        ]),
        MissingCondition::History { kind } => match kind {
            HistoryMissingKind::Ply { min, max } => object([
                ("kind", text("ply")),
                ("min", nullable(min, Json::Int)),
                ("max", nullable(max, Json::Int)),
            ]),
            HistoryMissingKind::Finish => object([("kind", text("finish"))]),
            HistoryMissingKind::Unmoved { index: i } => index("unmoved", "index", i),
            HistoryMissingKind::Path { index: i } => index("path", "index", i),
            HistoryMissingKind::Igyoku { expected } => {
                object([("kind", text("igyoku")), ("expected", Json::Bool(expected))])
            }
            HistoryMissingKind::BishopExchange => object([("kind", text("bishop_exchange"))]),
            HistoryMissingKind::Excluded {
                target_def_id,
                side,
            } => object([
                ("kind", text("excluded")),
                ("targetDefId", Json::Int(target_def_id)),
                ("side", side_json(side)),
            ]),
        },
    }
}

/// 盤面の升の JSON から升を除いたもの
fn matcher_json(matcher: CellMatcher) -> Json {
    let Some(square) = SquareIR::from_index(0) else {
        return Json::Null;
    };
    let Json::Object(mut members) = cell_json(&BoardCellIR { square, matcher }) else {
        return Json::Null;
    };
    members.retain(|(key, _)| key != "square");
    Json::Object(members)
}

/// `handle` の走査器で作った結果を出力域に置く
fn with_engine(handle: u32, run: impl FnOnce(&Compiled) -> Result<String, String>) -> u32 {
    let result = API.with_borrow(|api| {
        (handle as usize)
            .checked_sub(1)
            .and_then(|i| api.engines.get(i))
            .and_then(Option::as_ref)
            .ok_or_else(|| format!("unknown engine handle {handle}"))
            .and_then(|compiled| run(compiled))
    });
    finish(result)
}

/// 本文か IR の JSON を読んで検証する
///
/// # Safety
///
/// `ptr` から `len` バイトが読めること
#[unsafe(no_mangle)]
pub unsafe extern "C" fn v2_parse_and_validate(ptr: *const u8, len: usize, kind: u32) -> u32 {
    // SAFETY: 呼び出し側が保証する
    finish(unsafe { string(ptr, len) }.and_then(|source| parse_and_validate(source, kind)))
}

/// カタログか 1 定義の IR の JSON を、正規の v2 の本文にする
///
/// # Safety
///
/// `ptr` から `len` バイトが読めること
#[unsafe(no_mangle)]
pub unsafe extern "C" fn v2_format(ptr: *const u8, len: usize) -> u32 {
    // SAFETY: 呼び出し側が保証する
    finish(unsafe { string(ptr, len) }.and_then(format))
}

/// v1 のカタログの本文を IR に移す
///
/// # Safety
///
/// `ptr` から `len` バイトが読めること
#[unsafe(no_mangle)]
pub unsafe extern "C" fn v2_parse_v1_to_ir(ptr: *const u8, len: usize, kind: u32) -> u32 {
    // SAFETY: 呼び出し側が保証する
    finish(unsafe { string(ptr, len) }.and_then(|source| parse_v1(source, kind)))
}

/// 2 つのカタログから走査器を作る。誤りがあれば 0、無ければ 1 以上の handle
///
/// # Safety
///
/// どちらの `ptr` からも、その `len` バイトが読めること
#[unsafe(no_mangle)]
pub unsafe extern "C" fn v2_compile_engine(
    castles_ptr: *const u8,
    castles_len: usize,
    strategies_ptr: *const u8,
    strategies_len: usize,
) -> u32 {
    // SAFETY: 呼び出し側が保証する
    let sources = unsafe {
        (
            string(castles_ptr, castles_len),
            string(strategies_ptr, strategies_len),
        )
    };
    let compiled = match sources {
        (Ok(castles), Ok(strategies)) => compile(castles, strategies),
        (a, b) => Err([a.err(), b.err()]
            .into_iter()
            .flatten()
            .flat_map(bad_json)
            .collect()),
    };
    let engine = match compiled {
        Ok(engine) => engine,
        Err(found) => {
            let out = object([
                ("definitions", Json::Array(Vec::new())),
                ("diagnostics", diagnostics_json(&found)),
            ]);
            finish(Ok(out.write()));
            return 0;
        }
    };
    let labels: Vec<String> = (0..engine.definitions().len())
        .map(|def_id| label(def_id, &engine))
        .collect();
    let mut out = String::from("{\"definitions\":[");
    join(&mut out, &labels, |out, label| {
        out.push_str(label);
        out.push('}');
    });
    out.push_str("],\"diagnostics\":");
    out.push_str(&diagnostics_json(engine.warnings()).write());
    out.push('}');
    finish(Ok(out));
    API.with_borrow_mut(|api| {
        let slot = match api.engines.iter().position(Option::is_none) {
            Some(free) => free,
            None => {
                api.engines.push(None);
                api.engines.len() - 1
            }
        };
        api.engines[slot] = Some(Box::new(Compiled { engine, labels }));
        slot as u32 + 1
    })
}

/// 走査器を捨てる。知らない handle は無視する
///
/// # Safety
///
/// 引数は整数だけなので、いつ呼んでもよい
#[unsafe(no_mangle)]
pub unsafe extern "C" fn v2_free_engine(handle: u32) {
    API.with_borrow_mut(|api| {
        api.out = String::new();
        let slot = (handle as usize)
            .checked_sub(1)
            .and_then(|i| api.engines.get_mut(i));
        if let Some(slot) = slot {
            *slot = None;
        }
    });
}

/// 平手の棋譜をまとめて走査する
///
/// # Safety
///
/// `moves_ptr` から `moves_len` バイト、`lens_ptr` から `games * 4` バイト、
/// `options_ptr` から `options_len` バイトが読めること
#[unsafe(no_mangle)]
pub unsafe extern "C" fn v2_scan_games(
    handle: u32,
    moves_ptr: *const u8,
    moves_len: usize,
    lens_ptr: *const u8,
    games: usize,
    options_ptr: *const u8,
    options_len: usize,
) -> u32 {
    // SAFETY: 呼び出し側が保証する
    let (moves, lens, options) = unsafe {
        (
            bytes(moves_ptr, moves_len),
            games.checked_mul(4).and_then(|len| bytes(lens_ptr, len)),
            string(options_ptr, options_len),
        )
    };
    with_engine(handle, |compiled| match (moves, lens) {
        (Some(moves), Some(lens)) => compiled.scan(moves, lens, options?),
        _ => Err("null pointer with a non-zero length".to_string()),
    })
}

/// 平手の 1 局の `ply` 手目のあとで、`side` から見た全部の変化の進み具合を調べる
///
/// # Safety
///
/// `moves_ptr` から `moves_len` バイト、`options_ptr` から `options_len` バイトが読めること
#[unsafe(no_mangle)]
pub unsafe extern "C" fn v2_inspect_progress(
    handle: u32,
    moves_ptr: *const u8,
    moves_len: usize,
    ply: u32,
    side: u32,
    options_ptr: *const u8,
    options_len: usize,
) -> u32 {
    // SAFETY: 呼び出し側が保証する
    let (moves, options) = unsafe {
        (
            bytes(moves_ptr, moves_len),
            string(options_ptr, options_len),
        )
    };
    with_engine(handle, |compiled| match moves {
        Some(moves) => compiled.progress(moves, ply, side, options?),
        None => Err("null pointer with a non-zero length".to_string()),
    })
}

/// v2 の出力域の先頭
///
/// # Safety
///
/// 次に `v2_out_*` でない v2 の関数を呼ぶまでのあいだだけ読めること
#[unsafe(no_mangle)]
pub unsafe extern "C" fn v2_out_ptr() -> *const u8 {
    API.with_borrow(|api| api.out.as_ptr())
}

/// v2 の出力域の長さ (バイト数)
///
/// # Safety
///
/// 引数は無いので、いつ呼んでもよい
#[unsafe(no_mangle)]
pub unsafe extern "C" fn v2_out_len() -> usize {
    API.with_borrow(|api| api.out.len())
}
