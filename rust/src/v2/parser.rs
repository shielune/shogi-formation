//! 定義 DSL v2 のパーサ (docs/dsl-v2.md §3)。
//!
//! 誤りに当たっても読める所まで読み、見つけた指摘を全部返す。ここで言うのは文法の誤りと、
//! IR に残らない書き方の誤り (E009 の打ち、E010 から E013、E015 の先後の混在)、W003 だけ。
//! 意味の検証は validate.rs が持つ。
//!
//! `note:` の値だけは `#` と `//` も本文として読む。残すための覚え書きなので、
//! URL を書いた途端に後ろが消えることの無いようにする。

use super::cells::{CellToken, parse_cell};
use super::diagnostic::{Code, Diagnostic, EntrySpans, Field, SourceMap};
use super::ir::{
    BoardCellIR, CatalogIR, CatalogKind, ConstraintSetIR, EntryIR, Evaluate, FormationIR,
    FormationRole, GridOrGroupIR, GroupIR, RefPredicateIR, SquareIR, VariantIR,
};
use super::parser_values as values;
use super::source::{Text, lines, strip_comment};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedCatalog {
    pub catalog: CatalogIR,
    pub spans: SourceMap,
    /// 最初の定義より前にあるコメント行 (`#` か `//` ごと)。IR には入らない
    pub header_comments: Vec<String>,
    pub warnings: Vec<Diagnostic>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedEntry {
    pub entry: EntryIR,
    pub spans: EntrySpans,
    pub warnings: Vec<Diagnostic>,
}

/// カタログのファイルを読む。`version: 2` と `kind:` が要る
pub fn parse_v2_catalog(text: &str) -> Result<ParsedCatalog, Vec<Diagnostic>> {
    let document = Document::read(text, None);
    let mut found = document.diagnostics;
    if document.version.is_none() {
        found.push(Diagnostic::new(Code::E000, "missing \"version: 2\""));
    }
    let Some(kind) = document.kind else {
        found.push(Diagnostic::new(
            Code::E000,
            "missing \"kind: castle\" or \"kind: strategy\"",
        ));
        return Err(found);
    };
    if document.entries.is_empty() {
        found.push(Diagnostic::new(Code::E000, "no \"=== name:\" section"));
    }
    if found.iter().any(Diagnostic::is_error) {
        return Err(found);
    }
    let (entries, spans) = document.entries.into_iter().unzip();
    Ok(ParsedCatalog {
        catalog: CatalogIR { kind, entries },
        spans: SourceMap { entries: spans },
        header_comments: trim_blank(document.comments),
        warnings: found,
    })
}

/// 1 定義だけの本文 (D1 の `dsl`) を読む。`version: 2` と `kind:` は無くてもよい
pub fn parse_v2_single(text: &str, kind: CatalogKind) -> Result<ParsedEntry, Vec<Diagnostic>> {
    let document = Document::read(text, Some(kind));
    let mut found = document.diagnostics;
    if document.sections != 1 {
        found.push(Diagnostic::new(
            Code::E000,
            format!(
                "expected exactly one \"=== name:\" section, got {}",
                document.sections
            ),
        ));
    }
    let entry = document.entries.into_iter().next();
    match entry {
        Some((entry, spans)) if !found.iter().any(Diagnostic::is_error) => Ok(ParsedEntry {
            entry,
            spans,
            warnings: found,
        }),
        _ => Err(found),
    }
}

/// 前後の空行を落とす
pub(super) fn trim_blank(mut comments: Vec<String>) -> Vec<String> {
    while comments.last().is_some_and(String::is_empty) {
        comments.pop();
    }
    let blank = comments.iter().take_while(|line| line.is_empty()).count();
    comments.split_off(blank)
}

/// 定義より前の行をコメントとして取っておく。空行は区切りとして残す
pub(super) fn keep_comment(line: Text<'_>, comments: &mut Vec<String>) {
    let text = line.text.trim();
    if text.is_empty() || text.starts_with('#') || text.starts_with("//") {
        comments.push(text.to_string());
    }
}

#[derive(Default)]
struct Document {
    version: Option<()>,
    kind: Option<CatalogKind>,
    comments: Vec<String>,
    sections: usize,
    entries: Vec<(EntryIR, EntrySpans)>,
    diagnostics: Vec<Diagnostic>,
}

impl Document {
    /// `expected` は 1 定義だけの本文で、呼ぶ側が知っている種別
    fn read(content: &str, expected: Option<CatalogKind>) -> Document {
        let mut document = Document::default();
        let mut section: Option<Section> = None;
        for raw in lines(content) {
            let line = match header_of(raw) {
                Some((key, _)) if key.text == "note" => raw.trim(),
                _ => strip_comment(raw).trim(),
            };
            if line.text.starts_with("===") {
                document.close(section.take());
                document.sections += 1;
                let kind = expected.or(document.kind);
                section = Some(Section::open(line, kind));
                continue;
            }
            match &mut section {
                Some(_) if line.is_empty() => {}
                Some(section) => section.line(line),
                None if line.is_empty() => keep_comment(raw, &mut document.comments),
                None => {
                    if let Err(error) = document.preamble(line, expected) {
                        document.diagnostics.push(error);
                    }
                }
            }
        }
        document.close(section);
        document
    }

    fn preamble(
        &mut self,
        line: Text<'_>,
        expected: Option<CatalogKind>,
    ) -> Result<(), Diagnostic> {
        let duplicate =
            |key: Text<'_>| key.error(Code::E012, format!("duplicate header \"{}\"", key.text));
        match header_of(line) {
            Some((key, value)) if key.text == "version" => {
                if value.text != "2" {
                    return Err(value.syntax(format!(
                        "unsupported version \"{}\", expected 2",
                        value.text
                    )));
                }
                if self.version.replace(()).is_some() {
                    return Err(duplicate(key));
                }
            }
            Some((key, value)) if key.text == "kind" => {
                let kind = CatalogKind::parse(value.text).ok_or_else(|| {
                    value.syntax(format!(
                        "kind must be castle|strategy, got \"{}\"",
                        value.text
                    ))
                })?;
                if expected.is_some_and(|expected| expected != kind) {
                    return Err(value.syntax(format!(
                        "kind \"{}\" does not match the requested catalog",
                        value.text
                    )));
                }
                if self.kind.replace(kind).is_some() {
                    return Err(duplicate(key));
                }
            }
            _ => {
                return Err(line.syntax(format!(
                    "expected \"version:\", \"kind:\" or \"=== name:\", got \"{}\"",
                    line.text
                )));
            }
        }
        Ok(())
    }

    fn close(&mut self, section: Option<Section<'_>>) {
        let Some(section) = section else { return };
        let (entry, diagnostics) = section.finish();
        self.diagnostics.extend(diagnostics);
        self.entries.extend(entry);
    }
}

/// `key: value` の形なら 2 つに分ける。盤面の行 (`. ?1:G ...`) は当たらない
fn header_of(line: Text<'_>) -> Option<(Text<'_>, Text<'_>)> {
    let (key, value) = line.split_once(":")?;
    let key = key.trim();
    let is_key = key.text.starts_with(|c: char| c.is_ascii_alphabetic())
        && key
            .text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
    is_key.then(|| (key, value.trim()))
}

fn field_of(key: &str) -> Option<Field> {
    Some(match key {
        "id" => Field::Id,
        "group" => Field::Group,
        "aliases" => Field::Aliases,
        "note" => Field::Note,
        "belongs_to" => Field::BelongsTo,
        "role" => Field::Role,
        "refines" => Field::Refines,
        "requires" => Field::Requires,
        "excludes" => Field::Excludes,
        "evaluate" => Field::Evaluate,
        "ply" => Field::Ply,
        "no_drop" => Field::NoDrop,
        "bishop_exchange" => Field::BishopExchange,
        "igyoku" => Field::Igyoku,
        "where" => Field::Where,
        "hand" => Field::Hand,
        "unmoved" => Field::Unmoved,
        "path" => Field::Path,
        "finish" => Field::Finish,
        _ => return None,
    })
}

/// v1 にしか無いヘッダの書き換え先
fn removed_header(key: &str) -> Option<&'static str> {
    Some(match key {
        "parent" => "split it into \"belongs_to:\", \"requires:\" and \"refines:\"",
        "category" => "use \"group:\"",
        "priority" => "use \"role:\" and \"refines:\"",
        "side" => "use \"where: R in files 1..4\" (static) or \"where: R in files 5..9\" (ranging)",
        "opponent_style" => {
            "use \"where: r in files 6..9\" (static) or \"where: r in files 1..5\" (ranging)"
        }
        "board" => "use \"where: <piece> in board\"",
        "opponent_hand" => "use \"hand:\" with lowercase pieces",
        "visited" => "use \"path: <piece> <square>\"",
        "evaluate_at_game_end" => "use \"evaluate: game_end\"",
        "description" => "use \"note:\"",
        _ => return None,
    })
}

const fn is_scalar(field: Field) -> bool {
    matches!(
        field,
        Field::Id
            | Field::Group
            | Field::Note
            | Field::Role
            | Field::Evaluate
            | Field::Ply
            | Field::NoDrop
            | Field::BishopExchange
            | Field::Igyoku
    )
}

const fn is_definition_only(field: Field) -> bool {
    matches!(
        field,
        Field::Id
            | Field::Group
            | Field::Aliases
            | Field::Note
            | Field::BelongsTo
            | Field::Role
            | Field::Refines
            | Field::Requires
            | Field::Excludes
            | Field::Evaluate
    )
}

/// 条件と盤面を書ける範囲。定義の頭か、`--- variant:` 1 つ分
#[derive(Default)]
struct Scope<'a> {
    label: Option<Text<'a>>,
    constraints: ConstraintSetIR,
    /// 1 度しか書けないヘッダのうち、もう出たもの
    seen: Vec<Field>,
    rows: Vec<Text<'a>>,
}

struct Section<'a> {
    name: Text<'a>,
    /// 種別がまだ読めていなければ None (その誤りは文書のほうで言う)
    kind: Option<CatalogKind>,
    id: Option<String>,
    group: bool,
    aliases: Vec<String>,
    note: Option<String>,
    belongs_to: Vec<String>,
    role: Option<FormationRole>,
    refines: Vec<String>,
    requires: Vec<RefPredicateIR>,
    excludes: Vec<RefPredicateIR>,
    evaluate: Evaluate,
    /// 先頭が定義の頭、続きが変化
    scopes: Vec<Scope<'a>>,
    /// 分類の節に書けないもの
    not_for_groups: Vec<Text<'a>>,
    spans: EntrySpans,
    diagnostics: Vec<Diagnostic>,
}

impl<'a> Section<'a> {
    fn open(line: Text<'a>, kind: Option<CatalogKind>) -> Self {
        let mut section = Section {
            name: line,
            kind,
            id: None,
            group: false,
            aliases: Vec::new(),
            note: None,
            belongs_to: Vec::new(),
            role: None,
            refines: Vec::new(),
            requires: Vec::new(),
            excludes: Vec::new(),
            evaluate: Evaluate::OnMove,
            scopes: vec![Scope::default()],
            not_for_groups: Vec::new(),
            spans: EntrySpans::default(),
            diagnostics: Vec::new(),
        };
        match header_of(line.from(3).trim()) {
            Some((key, name)) if key.text == "name" && !name.is_empty() => section.name = name,
            _ => section.report(line.syntax(format!(
                "expected \"=== name: <name>\", got \"{}\"",
                line.text
            ))),
        }
        section.spans.push(Field::Name, None, section.name.span());
        section
    }

    fn report(&mut self, diagnostic: Diagnostic) {
        let variant = self.scopes.last().and_then(|scope| scope.label);
        self.report_in(variant, diagnostic);
    }

    fn report_in(&mut self, variant: Option<Text<'_>>, diagnostic: Diagnostic) {
        self.diagnostics.push(Diagnostic {
            catalog: self.kind,
            definition: Some(self.name.text.to_string()),
            variant: variant.map(|label| label.text.to_string()),
            ..diagnostic
        });
    }

    /// 今読んでいる変化の番号
    fn variant_index(&self) -> Option<usize> {
        self.scopes.len().checked_sub(2)
    }

    fn line(&mut self, line: Text<'a>) {
        if line.text.starts_with("---") {
            self.open_variant(line);
            return;
        }
        let Some(scope) = self.scopes.last_mut() else {
            return;
        };
        match header_of(line) {
            None => scope.rows.push(line),
            Some((key, _)) if !scope.rows.is_empty() => {
                let message = format!("header \"{}\" must come before the grid", key.text);
                self.report(key.syntax(message));
            }
            Some((key, value)) => {
                if let Err(error) = self.header(key, value) {
                    self.report(error);
                }
            }
        }
    }

    fn open_variant(&mut self, line: Text<'a>) {
        self.not_for_groups.push(line);
        let label = match header_of(line.from(3).trim()) {
            Some((key, label)) if key.text == "variant" && !label.is_empty() => label,
            _ => {
                self.report(line.syntax(format!(
                    "expected \"--- variant: <label>\", got \"{}\"",
                    line.text
                )));
                line
            }
        };
        if let [head] = self.scopes.as_slice()
            && let Some(row) = head.rows.first().copied()
        {
            self.report(row.syntax("a grid above \"--- variant:\" belongs to no variant"));
        }
        self.scopes.push(Scope {
            label: Some(label),
            ..Scope::default()
        });
        self.spans
            .push(Field::Variant, self.variant_index(), label.span());
    }

    fn header(&mut self, key: Text<'a>, value: Text<'a>) -> Result<(), Diagnostic> {
        let Some(field) = field_of(key.text) else {
            return Err(match removed_header(key.text) {
                Some(hint) => key.syntax(format!("\"{}:\" was removed in v2: {hint}", key.text)),
                None => key.syntax(format!("unknown header \"{}\"", key.text)),
            });
        };
        if !matches!(
            field,
            Field::Id | Field::Group | Field::Aliases | Field::BelongsTo | Field::Note
        ) {
            self.not_for_groups.push(key);
        }
        let variant = self.variant_index();
        if variant.is_some() && is_definition_only(field) {
            return Err(key.syntax(format!(
                "\"{}\" belongs to the definition, not to a variant",
                key.text
            )));
        }
        let Some(scope) = self.scopes.last_mut() else {
            return Ok(());
        };
        if is_scalar(field) {
            if scope.seen.contains(&field) {
                return Err(key.error(Code::E012, format!("duplicate header \"{}\"", key.text)));
            }
            scope.seen.push(field);
        }

        let set = &mut scope.constraints;
        // 1 行に複数の項目を書けるものは項目ごと、残りは値ごとの位置を覚える
        let mut spans = vec![value.span()];
        match field {
            Field::Id => {
                if !values::is_slug(value.text) {
                    return Err(value.syntax(format!(
                        "id must match [a-z0-9][a-z0-9_-]*, got \"{}\"",
                        value.text
                    )));
                }
                self.id = Some(value.text.to_string());
            }
            Field::Group => self.group = values::parse_bool(value)?,
            Field::Note => self.note = Some(value.text.to_string()),
            Field::Aliases | Field::BelongsTo | Field::Refines => {
                let names = values::parse_names(value)?;
                spans = names.iter().map(|name| name.span()).collect();
                let list = match field {
                    Field::Aliases => &mut self.aliases,
                    Field::BelongsTo => &mut self.belongs_to,
                    _ => &mut self.refines,
                };
                list.extend(names.iter().map(|name| name.text.to_string()));
            }
            Field::Requires | Field::Excludes => {
                let names = values::parse_names(value)?;
                spans = names.iter().map(|name| name.span()).collect();
                let list = if field == Field::Requires {
                    &mut self.requires
                } else {
                    &mut self.excludes
                };
                // 種別が読めていないときは結果ごと捨てるので、仮の種別でよい
                let kind = self.kind.unwrap_or(CatalogKind::Strategy);
                for name in names {
                    list.push(values::parse_ref(name, kind)?);
                }
            }
            Field::Role => {
                let role = FormationRole::parse(value.text).ok_or_else(|| {
                    value.error(Code::E015, format!("unknown role \"{}\"", value.text))
                })?;
                self.role = Some(role);
            }
            Field::Evaluate => {
                self.evaluate = Evaluate::parse(value.text).ok_or_else(|| {
                    value.syntax(format!(
                        "evaluate must be on_move|game_end, got \"{}\"",
                        value.text
                    ))
                })?;
            }
            Field::Ply => set.ply = Some(values::parse_ply(value)?),
            Field::NoDrop => set.no_drop = values::parse_bool(value)?,
            Field::BishopExchange => {
                set.bishop_exchange = Some(values::parse_bishop_exchange(value)?);
            }
            Field::Igyoku => set.igyoku = Some(values::parse_bool(value)?),
            Field::Where => set.regions.push(values::parse_where(value)?),
            Field::Hand => {
                let hands = values::parse_hand(value)?;
                spans = vec![value.span(); hands.len()];
                set.hands.extend(hands);
            }
            Field::Unmoved => set.unmoved.push(values::parse_unmoved(value)?),
            Field::Path => set.paths.push(values::parse_path(value)?),
            Field::Finish => {
                let moves = values::parse_finish(value)?;
                spans = value.split(",").iter().map(|part| part.span()).collect();
                set.finish_moves.extend(moves);
            }
            Field::Name | Field::Grid | Field::Variant => {}
        }
        for span in spans {
            self.spans.push(field, variant, span);
        }
        Ok(())
    }

    fn finish(mut self) -> (Option<(EntryIR, EntrySpans)>, Vec<Diagnostic>) {
        let entry = if self.group {
            self.finish_group()
        } else {
            self.finish_formation()
        };
        let mut spans = self.spans;
        let entry = entry.map(|mut entry| {
            entry.normalize();
            if entry.formation().is_some_and(
                |formation| matches!(formation.variants.as_slice(), [only] if only.label.is_none()),
            ) {
                spans.flatten_variant();
            }
            (entry, spans)
        });
        (entry, self.diagnostics)
    }

    fn id(&self) -> String {
        self.id
            .clone()
            .unwrap_or_else(|| self.name.text.to_string())
    }

    fn finish_group(&mut self) -> Option<EntryIR> {
        let rows = self.scopes.iter().filter_map(|scope| scope.rows.first());
        let offending: Vec<Text<'_>> = self.not_for_groups.iter().chain(rows).copied().collect();
        for text in offending {
            self.report_in(
                None,
                text.error(
                    Code::E011,
                    format!("\"{}\" cannot be used with \"group: true\"", text.text),
                ),
            );
        }
        Some(EntryIR::Group(GroupIR {
            id: self.id(),
            name: self.name.text.to_string(),
            aliases: std::mem::take(&mut self.aliases),
            belongs_to: std::mem::take(&mut self.belongs_to),
            note: self.note.take(),
        }))
    }

    fn finish_formation(&mut self) -> Option<EntryIR> {
        let mut scopes = std::mem::take(&mut self.scopes);
        if let [_, only] = scopes.as_slice()
            && let Some(label) = only.label
        {
            self.report_in(
                Some(label),
                label.error(
                    Code::W003,
                    "a single \"--- variant:\" can be written without the block",
                ),
            );
        }
        let head = scopes.remove(0);
        let shared = head.constraints.clone();
        if scopes.is_empty() {
            scopes.push(Scope {
                constraints: ConstraintSetIR::default(),
                ..head
            });
        }
        let variants = scopes
            .into_iter()
            .enumerate()
            .map(|(index, scope)| self.variant(index, scope))
            .collect();
        Some(EntryIR::Formation(Box::new(FormationIR {
            id: self.id(),
            name: self.name.text.to_string(),
            aliases: std::mem::take(&mut self.aliases),
            note: self.note.take(),
            belongs_to: std::mem::take(&mut self.belongs_to),
            role: self.role.or(self.kind.map(CatalogKind::default_role))?,
            refines: std::mem::take(&mut self.refines),
            requires: std::mem::take(&mut self.requires),
            excludes: std::mem::take(&mut self.excludes),
            evaluate: self.evaluate,
            shared,
            variants,
        })))
    }

    fn variant(&mut self, index: usize, scope: Scope<'a>) -> VariantIR {
        let mut variant = VariantIR {
            label: scope.label.map(|label| label.text.to_string()),
            constraints: scope.constraints,
            ..VariantIR::default()
        };
        let Some(first) = scope.rows.first().copied() else {
            return variant;
        };
        if scope.rows.len() != 9 {
            self.report_in(
                scope.label,
                first.syntax(format!("expected 9 grid rows, got {}", scope.rows.len())),
            );
            return variant;
        }
        // 変化の無い定義の盤面は、共通の条件と同じ範囲にある
        let owner = scope.label.map(|_| index);
        let mut wild = true;
        for (row, line) in scope.rows.iter().enumerate() {
            self.spans.push(Field::Grid, owner, line.span());
            let cells = line.words();
            if cells.len() != 9 {
                wild = false;
                self.report_in(
                    scope.label,
                    line.syntax(format!(
                        "expected 9 cells in grid row {}, got {}",
                        row + 1,
                        cells.len()
                    )),
                );
                continue;
            }
            for (column, token) in cells.into_iter().enumerate() {
                let Some(square) = SquareIR::from_index(row * 9 + column) else {
                    continue;
                };
                wild &= token.text == ".";
                if let Err(error) = place(&mut variant, square, token) {
                    self.report_in(scope.label, error);
                }
            }
        }
        if wild {
            self.report_in(
                scope.label,
                first.error(
                    Code::E010,
                    "all 81 cells are \".\": omit the grid when no square is constrained",
                ),
            );
        }
        variant
    }
}

/// 盤面の 1 マスを変化に足す
fn place(variant: &mut VariantIR, square: SquareIR, token: Text<'_>) -> Result<(), Diagnostic> {
    match parse_cell(token)? {
        CellToken::Free => {}
        CellToken::Fixed(matcher) => variant.cells.push(BoardCellIR { square, matcher }),
        CellToken::Or {
            group_id,
            owner,
            pieces,
        } => {
            let known = variant
                .grid_or_groups
                .iter_mut()
                .find(|group| group.group_id == group_id);
            match known {
                Some(group) if (group.owner, group.pieces) != (owner, pieces) => {
                    return Err(token.error(
                        Code::E013,
                        format!(
                            "OR group ?{group_id} is already used with a different piece: \"{}\"",
                            token.text
                        ),
                    ));
                }
                Some(group) => group.squares.push(square),
                None => variant.grid_or_groups.push(GridOrGroupIR {
                    group_id,
                    owner,
                    pieces,
                    squares: vec![square],
                }),
            }
        }
    }
    Ok(())
}
