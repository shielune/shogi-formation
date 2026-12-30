//! v1 の本文を読むだけの変換 (docs/dsl-v2.md §7.3)。
//!
//! 書き換えの規則は決定的で、意味を選べない所は助言 ([`Advisory`]) にして返す。
//! ここでは v1 の文法だけを見る。できた IR の善し悪しは検証器に掛けて確かめる。

use std::collections::BTreeMap;

use super::cells::{compatible, hirate};
use super::diagnostic::{Code, Diagnostic, EntrySpans, Field, SourceMap, Span};
use super::ir::{
    BishopExchangeIR, BishopInitiator, BoardCellIR, CastleRole, CatalogIR, CatalogKind,
    CellMatcher, ConstraintSetIR, EntryIR, Evaluate, FinishMoveIR, FormationIR, FormationRole,
    GridOrGroupIR, GroupIR, HandIR, PathIR, PathStepIR, PieceCode, PieceOwner, PieceSet,
    PlyWindowIR, RefPredicateIR, RegionIR, SideScope, SquareIR, UnmovedIR, VariantIR,
};
use super::parser::{keep_comment, trim_blank};
use super::parser_values::parse_bool;
use super::source::{Text, lines, strip_comment};
use super::v1_values::{self as values, V1Cell, V1Ply};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct V1Options {
    /// 初期配置で必ず成り立つ `visited:` も `path:` に残す (検証器に W001 を言わせる)。
    /// 既定では落とす
    pub keep_tautological_visited: bool,
}

/// 親 (`parent:`) がどんな定義か。1 定義だけの本文からは分からないので、呼ぶ側が答える
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum V1ParentKind {
    /// `category: true`
    Category,
    Definition,
    /// 居ないか、分からない
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AdvisoryKind {
    /// 初期配置で必ず成り立つ `visited:` を落とした (残す設定なら、残っている)
    TautologicalVisited,
    /// `requires:` にした親が、この定義に無い升を縛っているか、同じ升で食い違う
    RequiresReview,
    /// 親が引けないので `belongs_to:` だけにした
    UnresolvedParent,
    /// 分類の先の祖先に掛かっていた親ゲートが、`requires:` にならず消えた
    GateThroughCategory,
    /// 0 でない `priority:` を落とした
    PriorityDropped,
    /// 分類の節の、効き目の無い `side:` を落とした
    SideOnCategoryDropped,
    /// `visited:` が複数ある。順の付いた `path:` に書き直せるかもしれない
    MultipleVisited,
    /// `bishop_exchange:` を手数の限り無しで写した
    BishopExchangeUnbounded,
    /// `igyoku: true` から `evaluate: game_end` を立てた
    IgyokuGameEnd,
    /// OR 群の升がちょうど長方形。`where:` のほうが読みやすいかもしれない
    OrGroupIsRectangle,
}

impl AdvisoryKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            AdvisoryKind::TautologicalVisited => "tautological_visited",
            AdvisoryKind::RequiresReview => "requires_review",
            AdvisoryKind::UnresolvedParent => "unresolved_parent",
            AdvisoryKind::GateThroughCategory => "gate_through_category",
            AdvisoryKind::PriorityDropped => "priority_dropped",
            AdvisoryKind::SideOnCategoryDropped => "side_on_category_dropped",
            AdvisoryKind::MultipleVisited => "multiple_visited",
            AdvisoryKind::BishopExchangeUnbounded => "bishop_exchange_unbounded",
            AdvisoryKind::IgyokuGameEnd => "igyoku_game_end",
            AdvisoryKind::OrGroupIsRectangle => "or_group_is_rectangle",
        }
    }
}

/// 移したあと、人が見たほうがよい所
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Advisory {
    pub kind: AdvisoryKind,
    pub definition: String,
    pub line: u32,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V1Import {
    pub catalog: CatalogIR,
    /// v1 の本文の中の位置
    pub spans: SourceMap,
    pub header_comments: Vec<String>,
    pub advisories: Vec<Advisory>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V1SingleImport {
    pub entry: EntryIR,
    pub spans: EntrySpans,
    pub advisories: Vec<Advisory>,
}

/// v1 のカタログのファイルを読む。v1 のパーサと同じく、最初の誤りで止まる
pub fn parse_v1_to_ir(
    text: &str,
    kind: CatalogKind,
    options: V1Options,
) -> Result<V1Import, Vec<Diagnostic>> {
    let (sections, comments) = read(text, kind).map_err(|error| vec![error])?;
    let index = Index::new(&sections);
    let mut advisories = Vec::new();
    let mut entries = Vec::new();
    let mut spans = Vec::new();
    for section in &sections {
        let parent = match section.parent.and_then(|name| index.get(name.text)) {
            Some(parent) if parent.category => V1ParentKind::Category,
            Some(_) => V1ParentKind::Definition,
            None => V1ParentKind::Unknown,
        };
        index.advise_parent(section, parent, &mut advisories);
        let (entry, entry_spans) = section
            .convert(kind, parent, options, &mut advisories)
            .map_err(|error| vec![section.located(kind, error)])?;
        entries.push(entry);
        spans.push(entry_spans);
    }
    Ok(V1Import {
        catalog: CatalogIR { kind, entries },
        spans: SourceMap { entries: spans },
        header_comments: trim_blank(comments),
        advisories,
    })
}

/// v1 の 1 定義だけの本文 (D1 の `dsl_version = 1` の行) を読む
pub fn parse_v1_single(
    text: &str,
    kind: CatalogKind,
    options: V1Options,
    parent_kind: impl Fn(&str) -> V1ParentKind,
) -> Result<V1SingleImport, Vec<Diagnostic>> {
    let (sections, _) = read(text, kind).map_err(|error| vec![error])?;
    let [section] = sections.as_slice() else {
        return Err(vec![Diagnostic::new(
            Code::E000,
            format!(
                "expected exactly one \"=== name:\" section, got {}",
                sections.len()
            ),
        )]);
    };
    let parent = section
        .parent
        .map_or(V1ParentKind::Unknown, |name| parent_kind(name.text));
    let mut advisories = Vec::new();
    let (entry, spans) = section
        .convert(kind, parent, options, &mut advisories)
        .map_err(|error| vec![section.located(kind, error)])?;
    Ok(V1SingleImport {
        entry,
        spans,
        advisories,
    })
}

/// 値と、それが書かれていた位置
type Placed<T> = (T, Span);

struct Section<'a> {
    name: Text<'a>,
    parent: Option<Text<'a>>,
    aliases: Vec<Placed<String>>,
    /// `side:` の飛車の筋。`either` は None
    side: Option<Placed<RegionIR>>,
    opponent_style: Option<Placed<RegionIR>>,
    category: bool,
    /// 分類の節と両立しないヘッダのうち最初のもの
    condition: Option<Text<'a>>,
    ply: V1Ply,
    ply_span: Option<Span>,
    game_end: bool,
    priority: Option<Placed<i64>>,
    no_drop: Option<Placed<bool>>,
    bishop: Option<Placed<BishopInitiator>>,
    igyoku: Option<Placed<bool>>,
    description: Option<Placed<String>>,
    boards: Vec<Placed<RegionIR>>,
    hands: Vec<Placed<HandIR>>,
    unmoved: Vec<Placed<UnmovedIR>>,
    visited: Vec<Placed<(PieceCode, SquareIR)>>,
    finish: Vec<Placed<FinishMoveIR>>,
    rows: Vec<Text<'a>>,
    cells: Vec<BoardCellIR>,
    /// 最初に現れた順
    or_groups: Vec<(PieceOwner, PieceSet, Vec<SquareIR>)>,
}

fn read(content: &str, kind: CatalogKind) -> Result<(Vec<Section<'_>>, Vec<String>), Diagnostic> {
    let mut sections: Vec<Section<'_>> = Vec::new();
    let mut comments = Vec::new();
    for raw in lines(content) {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            if sections.is_empty() {
                keep_comment(raw, &mut comments);
            }
            continue;
        }
        if line.text.starts_with("===") {
            if let Some(section) = sections.last_mut() {
                section
                    .close()
                    .map_err(|error| section.located(kind, error))?;
            }
            sections.push(Section::open(line)?);
            continue;
        }
        let Some(section) = sections.last_mut() else {
            return Err(line.syntax(format!("content outside of any section: \"{}\"", line.text)));
        };
        // ヘッダは盤面より前にしか現れない
        if section.rows.is_empty() && line.text.contains(':') {
            section
                .header(line)
                .map_err(|error| section.located(kind, error))?;
        } else {
            section.rows.push(line);
        }
    }
    if let Some(section) = sections.last_mut() {
        section
            .close()
            .map_err(|error| section.located(kind, error))?;
    }
    Ok((sections, comments))
}

/// `key: value`
fn split_header(line: Text<'_>) -> Result<(Text<'_>, Text<'_>), Diagnostic> {
    match line.split_once(":") {
        Some((key, value)) if !key.trim().is_empty() => Ok((key.trim(), value.trim())),
        _ => Err(line.syntax(format!("expected \"key: value\", got \"{}\"", line.text))),
    }
}

const BOARD: (u8, u8) = (1, 9);

fn rook_region(owner: PieceOwner, files: (u8, u8)) -> RegionIR {
    RegionIR {
        owner,
        pieces: PieceSet::only(PieceCode::Rook),
        files,
        ranks: BOARD,
    }
}

impl<'a> Section<'a> {
    fn open(line: Text<'a>) -> Result<Self, Diagnostic> {
        let (key, name) = split_header(line.from(3).trim())?;
        if key.text != "name" {
            return Err(line.syntax(format!(
                "expected \"=== name: <name>\", got \"{}\"",
                line.text
            )));
        }
        Ok(Section {
            name,
            parent: None,
            aliases: Vec::new(),
            side: None,
            opponent_style: None,
            category: false,
            condition: None,
            ply: V1Ply::default(),
            ply_span: None,
            game_end: false,
            priority: None,
            no_drop: None,
            bishop: None,
            igyoku: None,
            description: None,
            boards: Vec::new(),
            hands: Vec::new(),
            unmoved: Vec::new(),
            visited: Vec::new(),
            finish: Vec::new(),
            rows: Vec::new(),
            cells: Vec::new(),
            or_groups: Vec::new(),
        })
    }

    fn located(&self, kind: CatalogKind, error: Diagnostic) -> Diagnostic {
        Diagnostic {
            catalog: Some(kind),
            definition: Some(self.name.text.to_string()),
            ..error
        }
    }

    /// 同じヘッダを 2 度書いたときは、v1 と同じく後のものが勝つ
    fn header(&mut self, line: Text<'a>) -> Result<(), Diagnostic> {
        let (key, value) = split_header(line)?;
        let span = value.span();
        if matches!(
            key.text,
            "board"
                | "hand"
                | "opponent_hand"
                | "opponent_style"
                | "ply"
                | "unmoved"
                | "visited"
                | "igyoku"
                | "evaluate_at_game_end"
                | "finish"
                | "no_drop"
                | "bishop_exchange"
        ) {
            self.condition.get_or_insert(key);
        }
        match key.text {
            "parent" => self.parent = Some(value),
            "aliases" => {
                self.aliases = value
                    .split(",")
                    .into_iter()
                    .filter(|alias| !alias.is_empty())
                    .map(|alias| (alias.text.to_string(), alias.span()))
                    .collect();
            }
            // 相手の筋は相手から見て数えるので、定義視点では裏返る
            "side" | "opponent_style" => {
                let own = key.text == "side";
                let files = match (value.text, own) {
                    ("ibisha", true) => Some((1, 4)),
                    ("furibisha", true) => Some((5, 9)),
                    ("ibisha", false) => Some((6, 9)),
                    ("furibisha", false) => Some((1, 5)),
                    ("either", _) => None,
                    _ => {
                        return Err(value.syntax(format!(
                            "{} must be ibisha|furibisha|either, got \"{}\"",
                            key.text, value.text
                        )));
                    }
                };
                let (slot, owner) = if own {
                    (&mut self.side, PieceOwner::Own)
                } else {
                    (&mut self.opponent_style, PieceOwner::Opponent)
                };
                *slot = files.map(|files| (rook_region(owner, files), span));
            }
            "board" => {
                for token in value.words() {
                    let region = RegionIR {
                        owner: PieceOwner::Own,
                        pieces: PieceSet::only(values::parse_type(token)?),
                        files: BOARD,
                        ranks: BOARD,
                    };
                    self.boards.push((region, token.span()));
                }
            }
            "hand" | "opponent_hand" => {
                let owner = if key.text == "hand" {
                    PieceOwner::Own
                } else {
                    PieceOwner::Opponent
                };
                let hands = values::parse_hand(value, owner)?;
                self.hands
                    .extend(hands.into_iter().map(|hand| (hand, span)));
            }
            "category" => self.category = parse_bool(value)?,
            "description" => {
                self.description = Some((value.text.to_string(), span));
            }
            "ply" => {
                values::parse_ply(value, &mut self.ply)?;
                self.ply_span = Some(span);
            }
            "unmoved" => {
                let (piece, square) = values::parse_placed(value)?;
                let unmoved = UnmovedIR {
                    owner: PieceOwner::Own,
                    piece,
                    square,
                };
                self.unmoved.push((unmoved, span));
            }
            "visited" => self.visited.push((values::parse_placed(value)?, span)),
            "igyoku" => {
                let required = parse_bool(value)?;
                if self.igyoku.is_some_and(|(known, _)| known != required) {
                    return Err(key.error(Code::E012, "conflicting \"igyoku\" headers"));
                }
                self.igyoku = Some((required, span));
                self.game_end |= required;
            }
            "evaluate_at_game_end" => self.game_end = parse_bool(value)?,
            "finish" => {
                let moves = values::parse_finish(value)?;
                self.finish.extend(
                    moves
                        .into_iter()
                        .map(|(finish, text)| (finish, text.span())),
                );
            }
            "priority" => self.priority = Some((values::parse_priority(value)?, span)),
            "no_drop" => self.no_drop = Some((parse_bool(value)?, span)),
            "bishop_exchange" => self.bishop = Some((values::parse_bishop(value)?, span)),
            _ => return Err(key.syntax(format!("unknown header \"{}\"", key.text))),
        }
        Ok(())
    }

    /// 節を読み切ったところで、盤面を読む
    fn close(&mut self) -> Result<(), Diagnostic> {
        if self.category {
            return match self.condition.or(self.rows.first().copied()) {
                Some(text) => Err(text.error(
                    Code::E011,
                    format!("\"{}\" cannot be used with \"category: true\"", text.text),
                )),
                None => Ok(()),
            };
        }
        if self.rows.len() != 9 {
            return Err(self
                .name
                .syntax(format!("expected 9 grid rows, got {}", self.rows.len())));
        }
        for (row, line) in self.rows.iter().enumerate() {
            let tokens = line.words();
            if tokens.len() != 9 {
                return Err(line.syntax(format!(
                    "expected 9 cells at row {}, got {}",
                    row + 1,
                    tokens.len()
                )));
            }
            for (column, token) in tokens.into_iter().enumerate() {
                let Some(square) = SquareIR::from_index(row * 9 + column) else {
                    continue;
                };
                if token.text == "." {
                    continue;
                }
                match values::parse_cell(token)? {
                    V1Cell::Fixed(matcher) => self.cells.push(BoardCellIR { square, matcher }),
                    V1Cell::Or(owner, pieces) => {
                        let known = self
                            .or_groups
                            .iter_mut()
                            .find(|group| (group.0, group.1) == (owner, pieces));
                        match known {
                            Some(group) => group.2.push(square),
                            None => self.or_groups.push((owner, pieces, vec![square])),
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn convert(
        &self,
        kind: CatalogKind,
        parent: V1ParentKind,
        options: V1Options,
        advisories: &mut Vec<Advisory>,
    ) -> Result<(EntryIR, EntrySpans), Diagnostic> {
        let mut advise = |kind, span: Span, message: String| {
            advisories.push(Advisory {
                kind,
                definition: self.name.text.to_string(),
                line: span.line,
                message,
            });
        };
        let mut spans = EntrySpans::default();
        spans.push(Field::Name, None, self.name.span());
        let name = self.name.text.to_string();
        let aliases = unzip(&self.aliases, Field::Aliases, &mut spans);
        let note = self.description.as_ref().map(|(text, span)| {
            spans.push(Field::Note, None, *span);
            text.clone()
        });
        let mut belongs_to = Vec::new();
        let mut refines = Vec::new();
        let mut requires = Vec::new();
        if let Some(target) = self.parent {
            spans.push(Field::BelongsTo, None, target.span());
            belongs_to.push(target.text.to_string());
            if parent == V1ParentKind::Unknown {
                advise(
                    AdvisoryKind::UnresolvedParent,
                    target.span(),
                    format!(
                        "parent \"{}\" is not known here: only \"belongs_to:\" was written",
                        target.text
                    ),
                );
            }
        }
        if let Some((priority, span)) = self.priority
            && priority != 0
        {
            advise(
                AdvisoryKind::PriorityDropped,
                span,
                format!("priority {priority} was dropped: use \"role:\" or \"refines:\""),
            );
        }
        if self.category {
            if let Some((_, span)) = self.side {
                advise(
                    AdvisoryKind::SideOnCategoryDropped,
                    span,
                    "\"side:\" has no effect on a category and was dropped".to_string(),
                );
            }
            let mut entry = EntryIR::Group(GroupIR {
                id: name.clone(),
                name,
                aliases,
                belongs_to,
                note,
            });
            entry.normalize();
            return Ok((entry, spans));
        }

        if let Some(target) = self.parent
            && parent == V1ParentKind::Definition
        {
            spans.push(Field::Refines, None, target.span());
            refines.push(target.text.to_string());
            spans.push(Field::Requires, None, target.span());
            requires.push(RefPredicateIR {
                side: SideScope::Own,
                kind,
                target: target.text.to_string(),
            });
        }
        let regions = [self.side, self.opponent_style]
            .into_iter()
            .flatten()
            .chain(self.boards.iter().copied())
            .collect::<Vec<_>>();
        let shared = ConstraintSetIR {
            ply: self.ply_window(&mut spans),
            no_drop: scalar(self.no_drop, Field::NoDrop, &mut spans).unwrap_or(false),
            bishop_exchange: scalar(self.bishop, Field::BishopExchange, &mut spans).map(
                |initiator| BishopExchangeIR {
                    initiator,
                    recapture_within: None,
                    max_ply: None,
                },
            ),
            igyoku: scalar(self.igyoku, Field::Igyoku, &mut spans),
            regions: unzip(&regions, Field::Where, &mut spans),
            hands: unzip(&self.hands, Field::Hand, &mut spans),
            unmoved: unzip(&self.unmoved, Field::Unmoved, &mut spans),
            paths: self.paths(options, &mut spans, &mut advise),
            finish_moves: unzip(&self.finish, Field::Finish, &mut spans),
        };
        if let Some((initiator, span)) = self.bishop
            && initiator != BishopInitiator::Never
        {
            advise(
                AdvisoryKind::BishopExchangeUnbounded,
                span,
                "kept v1 meaning with \"recapture_within any\": consider the default 3".to_string(),
            );
        }
        if let Some((true, span)) = self.igyoku
            && self.game_end
        {
            advise(
                AdvisoryKind::IgyokuGameEnd,
                span,
                "\"igyoku: true\" implied \"evaluate: game_end\": confirm it is intended"
                    .to_string(),
            );
        }
        for row in &self.rows {
            spans.push(Field::Grid, None, row.span());
        }
        let variant = self.board(&mut advise)?;
        // 居玉だけを言う囲いは、他の囲いが無いときの代わり
        let only_igyoku = ConstraintSetIR {
            igyoku: Some(true),
            ..ConstraintSetIR::default()
        };
        let role = if kind == CatalogKind::Castle && !variant.has_grid() && shared == only_igyoku {
            FormationRole::Castle(CastleRole::Fallback)
        } else {
            kind.default_role()
        };
        let mut entry = EntryIR::Formation(Box::new(FormationIR {
            id: name.clone(),
            name,
            aliases,
            note,
            belongs_to,
            role,
            refines,
            requires,
            excludes: Vec::new(),
            evaluate: if self.game_end {
                Evaluate::GameEnd
            } else {
                Evaluate::OnMove
            },
            shared,
            variants: vec![variant],
        }));
        entry.normalize();
        Ok((entry, spans))
    }

    fn ply_window(&self, spans: &mut EntrySpans) -> Option<PlyWindowIR> {
        let V1Ply { eq, min, max } = self.ply;
        eq.or(min).or(max)?;
        if let Some(span) = self.ply_span {
            spans.push(Field::Ply, None, span);
        }
        let exact = PlyWindowIR { min: eq, max: eq };
        Some(exact.intersect(PlyWindowIR { min, max }))
    }

    fn paths(
        &self,
        options: V1Options,
        spans: &mut EntrySpans,
        advise: &mut impl FnMut(AdvisoryKind, Span, String),
    ) -> Vec<PathIR> {
        let mut paths = Vec::new();
        for &((piece, square), span) in &self.visited {
            if hirate(square) == Some((PieceOwner::Own, piece)) {
                let outcome = if options.keep_tautological_visited {
                    "kept"
                } else {
                    "dropped"
                };
                advise(
                    AdvisoryKind::TautologicalVisited,
                    span,
                    format!(
                        "visited {} {square} always holds from the initial position: {outcome}",
                        piece.as_str()
                    ),
                );
                if !options.keep_tautological_visited {
                    continue;
                }
            }
            spans.push(Field::Path, None, span);
            paths.push(PathIR {
                owner: PieceOwner::Own,
                pieces: PieceSet::only(piece),
                steps: vec![PathStepIR {
                    square,
                    promoted: false,
                }],
            });
        }
        if let [first, _, ..] = self.visited.as_slice() {
            advise(
                AdvisoryKind::MultipleVisited,
                first.1,
                format!(
                    "{} \"visited:\" headers: consider one ordered \"path:\"",
                    self.visited.len()
                ),
            );
        }
        paths
    }

    fn board(
        &self,
        advise: &mut impl FnMut(AdvisoryKind, Span, String),
    ) -> Result<VariantIR, Diagnostic> {
        let mut variant = VariantIR {
            cells: self.cells.clone(),
            ..VariantIR::default()
        };
        for (owner, pieces, squares) in &self.or_groups {
            // 1 升だけの OR は、その升にその駒が居ることと同じ
            if let [square] = squares.as_slice() {
                variant.cells.push(BoardCellIR {
                    square: *square,
                    matcher: CellMatcher::Pieces {
                        owner: *owner,
                        pieces: *pieces,
                        negated: false,
                    },
                });
                continue;
            }
            let group_id = variant.grid_or_groups.len() as u8 + 1;
            if group_id > 9 {
                return Err(self.name.syntax("more than 9 different \"?\" pieces"));
            }
            if is_rectangle(squares) {
                advise(
                    AdvisoryKind::OrGroupIsRectangle,
                    self.name.span(),
                    format!("OR group ?{group_id} fills a rectangle: \"where:\" may read better"),
                );
            }
            variant.grid_or_groups.push(GridOrGroupIR {
                group_id,
                owner: *owner,
                pieces: Some(*pieces),
                squares: squares.clone(),
            });
        }
        Ok(variant)
    }

    /// 何かしら条件を書いている升 (mito-definitions の lineage.ts の constrainedSquares)
    fn constrained(&self) -> BTreeMap<usize, SquareIR> {
        self.cells
            .iter()
            .map(|cell| cell.square)
            .chain(self.unmoved.iter().map(|(unmoved, _)| unmoved.square))
            .chain(self.visited.iter().map(|((_, square), _)| *square))
            .map(|square| (square.index(), square))
            .collect()
    }
}

/// 1 つだけの項目の値を取り出し、位置を覚える
fn scalar<T: Copy>(value: Option<Placed<T>>, field: Field, spans: &mut EntrySpans) -> Option<T> {
    let (value, span) = value?;
    spans.push(field, None, span);
    Some(value)
}

fn unzip<T: Clone>(items: &[Placed<T>], field: Field, spans: &mut EntrySpans) -> Vec<T> {
    items
        .iter()
        .map(|(item, span)| {
            spans.push(field, None, *span);
            item.clone()
        })
        .collect()
}

fn is_rectangle(squares: &[SquareIR]) -> bool {
    let size = |value: fn(SquareIR) -> u8| {
        let values = || squares.iter().copied().map(value);
        match (values().min(), values().max()) {
            (Some(min), Some(max)) => usize::from(max - min) + 1,
            _ => 0,
        }
    };
    size(SquareIR::file) * size(SquareIR::rank) == squares.len()
}

/// 名前と別名から引く索引。本名が別名より勝ち、同じ本名は後のものが勝つ (hierarchy.ts)
struct Index<'s, 'a>(BTreeMap<&'s str, &'s Section<'a>>);

impl<'s, 'a> Index<'s, 'a> {
    fn new(sections: &'s [Section<'a>]) -> Self {
        let mut index = BTreeMap::new();
        for section in sections {
            for (alias, _) in &section.aliases {
                index.entry(alias.as_str()).or_insert(section);
            }
        }
        for section in sections {
            index.insert(section.name.text, section);
        }
        Index(index)
    }

    fn get(&self, name: &str) -> Option<&'s Section<'a>> {
        self.0.get(name).copied()
    }

    fn advise_parent(
        &self,
        section: &Section<'a>,
        parent: V1ParentKind,
        advisories: &mut Vec<Advisory>,
    ) {
        let Some(name) = section.parent else { return };
        let mut advise = |kind, message| {
            advisories.push(Advisory {
                kind,
                definition: section.name.text.to_string(),
                line: name.line,
                message,
            });
        };
        match parent {
            V1ParentKind::Category if !section.category => {
                if let Some(ancestor) = self.gate_beyond(section) {
                    advise(
                        AdvisoryKind::GateThroughCategory,
                        format!(
                            "v1 also gated this on \"{}\" beyond the category",
                            ancestor.name.text
                        ),
                    );
                }
            }
            V1ParentKind::Definition if !section.category => {
                let Some(parent) = self.get(name.text) else {
                    return;
                };
                if let Some(message) = review(parent, section) {
                    advise(AdvisoryKind::RequiresReview, message);
                }
            }
            _ => {}
        }
    }

    /// 分類を素通しして登った先の、最初の分類でない祖先
    fn gate_beyond(&self, section: &Section<'a>) -> Option<&'s Section<'a>> {
        let mut seen = vec![section.name.text];
        let mut next = section.parent;
        while let Some(ancestor) = next.and_then(|name| self.get(name.text)) {
            if seen.contains(&ancestor.name.text) {
                return None;
            }
            if !ancestor.category {
                return Some(ancestor);
            }
            seen.push(ancestor.name.text);
            next = ancestor.parent;
        }
        None
    }
}

/// 親を前提にすると子が落ちうる理由。親だけが縛る升と、両立しない升を並べる
fn review(parent: &Section<'_>, child: &Section<'_>) -> Option<String> {
    let covered = child.constrained();
    let list = |squares: Vec<SquareIR>| {
        let squares: Vec<String> = squares.iter().map(SquareIR::to_string).collect();
        squares.join(" ")
    };
    let gaps: Vec<SquareIR> = parent
        .constrained()
        .into_iter()
        .filter(|(index, _)| !covered.contains_key(index))
        .map(|(_, square)| square)
        .collect();
    let clashes: Vec<SquareIR> = parent
        .cells
        .iter()
        .filter(|cell| {
            child.cells.iter().any(|other| {
                other.square == cell.square && !compatible(other.matcher, cell.matcher)
            })
        })
        .map(|cell| cell.square)
        .collect();
    let mut reasons = Vec::new();
    if !gaps.is_empty() {
        reasons.push(format!("it alone constrains {}", list(gaps)));
    }
    if !clashes.is_empty() {
        reasons.push(format!("it contradicts this shape at {}", list(clashes)));
    }
    (!reasons.is_empty()).then(|| {
        format!(
            "\"requires: {}\" may be too strict: {}",
            parent.name.text,
            reasons.join("; ")
        )
    })
}
