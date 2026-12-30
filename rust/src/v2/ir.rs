//! Canonical IR v2 (docs/dsl-v2.md §4.1)。
//!
//! 座標も駒の先後も、すべて定義視点 (先手視点) で持つ。JSON の綴りは ir_json.rs。
//!
//! # 正規形
//!
//! 同じ意味の定義が 1 つの値に落ちるよう、次を満たすものを正規形と呼ぶ ([`EntryIR::normalize`])。
//! パーサ・v1 変換・JSON の読み込みは必ず正規形を返す。
//!
//! - 升は段の昇順・筋の降順、OR 群は番号順に並ぶ (駒の集合は [`PieceSet`] が並びを持たない)
//! - 変化が 1 つだけなら名札を持たず、条件は全部 `shared` に入る
//! - 空の `note` は `None`

/// IR の版 (`schemaVersion`)
pub const SCHEMA_VERSION: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CatalogKind {
    Castle,
    Strategy,
}

impl CatalogKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            CatalogKind::Castle => "castle",
            CatalogKind::Strategy => "strategy",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [CatalogKind::Castle, CatalogKind::Strategy]
            .into_iter()
            .find(|kind| kind.as_str() == text)
    }

    /// `role:` を書かなかったときの役割
    pub const fn default_role(self) -> FormationRole {
        match self {
            CatalogKind::Castle => FormationRole::Castle(CastleRole::Complete),
            CatalogKind::Strategy => FormationRole::Strategy(StrategyRole::Opening),
        }
    }
}

/// 前提 (`requires:` / `excludes:`) がどちらの陣営の成立を見るか
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SideScope {
    Own,
    Opponent,
    Any,
}

impl SideScope {
    pub const ALL: [SideScope; 3] = [SideScope::Own, SideScope::Opponent, SideScope::Any];

    pub const fn as_str(self) -> &'static str {
        match self {
            SideScope::Own => "self",
            SideScope::Opponent => "opponent",
            SideScope::Any => "any",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|side| side.as_str() == text)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PieceOwner {
    Own,
    Opponent,
}

impl PieceOwner {
    pub const fn as_str(self) -> &'static str {
        match self {
            PieceOwner::Own => "self",
            PieceOwner::Opponent => "opponent",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [PieceOwner::Own, PieceOwner::Opponent]
            .into_iter()
            .find(|owner| owner.as_str() == text)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StrategyRole {
    Opening,
    Motif,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CastleRole {
    Complete,
    Transitional,
    Fallback,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FormationRole {
    Strategy(StrategyRole),
    Castle(CastleRole),
}

impl FormationRole {
    pub const ALL: [FormationRole; 5] = [
        FormationRole::Strategy(StrategyRole::Opening),
        FormationRole::Strategy(StrategyRole::Motif),
        FormationRole::Castle(CastleRole::Complete),
        FormationRole::Castle(CastleRole::Transitional),
        FormationRole::Castle(CastleRole::Fallback),
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            FormationRole::Strategy(StrategyRole::Opening) => "opening",
            FormationRole::Strategy(StrategyRole::Motif) => "motif",
            FormationRole::Castle(CastleRole::Complete) => "complete",
            FormationRole::Castle(CastleRole::Transitional) => "transitional",
            FormationRole::Castle(CastleRole::Fallback) => "fallback",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|role| role.as_str() == text)
    }

    pub const fn kind(self) -> CatalogKind {
        match self {
            FormationRole::Strategy(_) => CatalogKind::Strategy,
            FormationRole::Castle(_) => CatalogKind::Castle,
        }
    }

    pub const fn is_fallback(self) -> bool {
        matches!(self, FormationRole::Castle(CastleRole::Fallback))
    }
}

/// 升。`file` は 1..=9 (右から左)、`rank` は 1..=9 (上から下)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SquareIR {
    file: u8,
    rank: u8,
}

impl SquareIR {
    /// 盤の外なら None
    pub const fn new(file: u8, rank: u8) -> Option<Self> {
        if file >= 1 && file <= 9 && rank >= 1 && rank <= 9 {
            Some(SquareIR { file, rank })
        } else {
            None
        }
    }

    /// 9一 が 0、1九 が 80 (盤面の並び順)
    pub const fn from_index(index: usize) -> Option<Self> {
        if index < 81 {
            SquareIR::new(9 - (index % 9) as u8, (index / 9) as u8 + 1)
        } else {
            None
        }
    }

    pub const fn file(self) -> u8 {
        self.file
    }

    pub const fn rank(self) -> u8 {
        self.rank
    }

    pub const fn index(self) -> usize {
        (self.rank as usize - 1) * 9 + (9 - self.file as usize)
    }
}

impl std::fmt::Display for SquareIR {
    /// `76` の形
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", self.file, self.rank)
    }
}

/// 駒種。並びは board.rs の駒種の番号と同じ
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum PieceCode {
    Pawn,
    Lance,
    Knight,
    Silver,
    Gold,
    Bishop,
    Rook,
    King,
    PromPawn,
    PromLance,
    PromKnight,
    PromSilver,
    Horse,
    Dragon,
}

impl PieceCode {
    pub const ALL: [PieceCode; 14] = [
        PieceCode::Pawn,
        PieceCode::Lance,
        PieceCode::Knight,
        PieceCode::Silver,
        PieceCode::Gold,
        PieceCode::Bishop,
        PieceCode::Rook,
        PieceCode::King,
        PieceCode::PromPawn,
        PieceCode::PromLance,
        PieceCode::PromKnight,
        PieceCode::PromSilver,
        PieceCode::Horse,
        PieceCode::Dragon,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            PieceCode::Pawn => "P",
            PieceCode::Lance => "L",
            PieceCode::Knight => "N",
            PieceCode::Silver => "S",
            PieceCode::Gold => "G",
            PieceCode::Bishop => "B",
            PieceCode::Rook => "R",
            PieceCode::King => "K",
            PieceCode::PromPawn => "+P",
            PieceCode::PromLance => "+L",
            PieceCode::PromKnight => "+N",
            PieceCode::PromSilver => "+S",
            PieceCode::Horse => "+B",
            PieceCode::Dragon => "+R",
        }
    }

    /// 大文字の綴りだけを読む
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|piece| piece.as_str() == text)
    }

    pub const fn is_promoted(self) -> bool {
        self as u8 >= PieceCode::PromPawn as u8
    }

    pub const fn can_promote(self) -> bool {
        !matches!(self, PieceCode::Gold | PieceCode::King) && !self.is_promoted()
    }

    /// 成る前の駒種
    pub const fn base(self) -> PieceCode {
        match self {
            PieceCode::PromPawn => PieceCode::Pawn,
            PieceCode::PromLance => PieceCode::Lance,
            PieceCode::PromKnight => PieceCode::Knight,
            PieceCode::PromSilver => PieceCode::Silver,
            PieceCode::Horse => PieceCode::Bishop,
            PieceCode::Dragon => PieceCode::Rook,
            other => other,
        }
    }

    /// 両陣営あわせた枚数。玉だけは片方の陣営の枚数
    pub const fn supply(self) -> u32 {
        match self.base() {
            PieceCode::Pawn => 18,
            PieceCode::Lance | PieceCode::Knight | PieceCode::Silver | PieceCode::Gold => 4,
            PieceCode::Bishop | PieceCode::Rook => 2,
            _ => 1,
        }
    }
}

/// 駒種の集合。並びは常に P..+R で、重複を持てない
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PieceSet(u16);

impl PieceSet {
    pub const fn only(piece: PieceCode) -> Self {
        PieceSet(1 << piece as u8)
    }

    pub const fn insert(&mut self, piece: PieceCode) {
        self.0 |= 1 << piece as u8;
    }

    pub const fn contains(self, piece: PieceCode) -> bool {
        self.0 & (1 << piece as u8) != 0
    }

    pub const fn is_subset(self, other: PieceSet) -> bool {
        self.0 & !other.0 == 0
    }

    pub const fn intersect(self, other: PieceSet) -> PieceSet {
        PieceSet(self.0 & other.0)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn len(self) -> usize {
        self.0.count_ones() as usize
    }

    pub fn iter(self) -> impl Iterator<Item = PieceCode> {
        PieceCode::ALL
            .into_iter()
            .filter(move |&piece| self.contains(piece))
    }
}

impl FromIterator<PieceCode> for PieceSet {
    fn from_iter<I: IntoIterator<Item = PieceCode>>(pieces: I) -> Self {
        let mut set = PieceSet::default();
        for piece in pieces {
            set.insert(piece);
        }
        set
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogIR {
    pub kind: CatalogKind,
    pub entries: Vec<EntryIR>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryIR {
    Group(GroupIR),
    Formation(Box<FormationIR>),
}

/// 分類の節。検出も前提の判定もしない
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupIR {
    /// 書かれていなければ `name` と同じ
    pub id: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub belongs_to: Vec<String>,
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormationIR {
    /// 書かれていなければ `name` と同じ
    pub id: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub note: Option<String>,
    pub belongs_to: Vec<String>,
    pub role: FormationRole,
    pub refines: Vec<String>,
    pub requires: Vec<RefPredicateIR>,
    pub excludes: Vec<RefPredicateIR>,
    pub evaluate: Evaluate,
    /// すべての変化に掛かる条件
    pub shared: ConstraintSetIR,
    /// どれか 1 つが成り立てばよい形。空にはならない
    pub variants: Vec<VariantIR>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Evaluate {
    #[default]
    OnMove,
    GameEnd,
}

impl Evaluate {
    pub const fn as_str(self) -> &'static str {
        match self {
            Evaluate::OnMove => "on_move",
            Evaluate::GameEnd => "game_end",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Evaluate::OnMove, Evaluate::GameEnd]
            .into_iter()
            .find(|evaluate| evaluate.as_str() == text)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RefPredicateIR {
    pub side: SideScope,
    pub kind: CatalogKind,
    pub target: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VariantIR {
    /// 変化が 1 つだけのときは None
    pub label: Option<String>,
    pub constraints: ConstraintSetIR,
    pub cells: Vec<BoardCellIR>,
    pub grid_or_groups: Vec<GridOrGroupIR>,
}

/// 盤の升以外の条件。
///
/// `shared` と変化の両方にあるときは、`ply` は共通部分、`no_drop` はどちらか、
/// `finish_moves` は合わせてどれか 1 つ、残りは全部を求める。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConstraintSetIR {
    pub ply: Option<PlyWindowIR>,
    pub no_drop: bool,
    pub bishop_exchange: Option<BishopExchangeIR>,
    pub igyoku: Option<bool>,
    pub regions: Vec<RegionIR>,
    pub hands: Vec<HandIR>,
    pub unmoved: Vec<UnmovedIR>,
    pub paths: Vec<PathIR>,
    pub finish_moves: Vec<FinishMoveIR>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PlyWindowIR {
    pub min: Option<u32>,
    pub max: Option<u32>,
}

impl PlyWindowIR {
    /// 両方を満たす窓。空になることもある (E004)
    pub fn intersect(self, other: PlyWindowIR) -> PlyWindowIR {
        PlyWindowIR {
            min: self.min.max(other.min),
            max: match (self.max, other.max) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            },
        }
    }

    pub fn is_empty(self) -> bool {
        self.min == Some(0) || self.max.is_some_and(|max| max < self.min.unwrap_or(1))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BishopInitiator {
    Own,
    Opponent,
    Any,
    Never,
}

impl BishopInitiator {
    pub const ALL: [BishopInitiator; 4] = [
        BishopInitiator::Own,
        BishopInitiator::Opponent,
        BishopInitiator::Any,
        BishopInitiator::Never,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            BishopInitiator::Own => "self",
            BishopInitiator::Opponent => "opponent",
            BishopInitiator::Any => "any",
            BishopInitiator::Never => "never",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|init| init.as_str() == text)
    }

    /// `recapture_within` を書かなかったときの手数。None は限り無し
    pub const fn default_recapture_within(self) -> Option<u32> {
        match self {
            BishopInitiator::Never => None,
            _ => Some(3),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BishopExchangeIR {
    pub initiator: BishopInitiator,
    /// None は限り無し
    pub recapture_within: Option<u32>,
    pub max_ply: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BoardCellIR {
    pub square: SquareIR,
    pub matcher: CellMatcher,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CellMatcher {
    Empty,
    AnyPiece {
        owner: PieceOwner,
    },
    Pieces {
        owner: PieceOwner,
        pieces: PieceSet,
        negated: bool,
    },
}

/// 盤面に書いた升をまたぐ OR (`?1:G`)
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GridOrGroupIR {
    /// 1..=9
    pub group_id: u8,
    pub owner: PieceOwner,
    /// None はどの駒でもよい (JSON では `"any"`)
    pub pieces: Option<PieceSet>,
    pub squares: Vec<SquareIR>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RegionIR {
    pub owner: PieceOwner,
    pub pieces: PieceSet,
    /// `(lo, hi)`、1..=9
    pub files: (u8, u8),
    /// `(lo, hi)`、1..=9
    pub ranks: (u8, u8),
}

impl RegionIR {
    pub const fn contains(&self, square: SquareIR) -> bool {
        self.files.0 <= square.file
            && square.file <= self.files.1
            && self.ranks.0 <= square.rank
            && square.rank <= self.ranks.1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HandIR {
    pub owner: PieceOwner,
    /// 玉と成駒は持てない (E005)
    pub piece: PieceCode,
    pub min_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UnmovedIR {
    pub owner: PieceOwner,
    pub piece: PieceCode,
    pub square: SquareIR,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PathIR {
    pub owner: PieceOwner,
    pub pieces: PieceSet,
    pub steps: Vec<PathStepIR>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PathStepIR {
    pub square: SquareIR,
    /// その升に成った姿で居ること (`33+`)
    pub promoted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FinishMoveIR {
    pub from: Option<SquareIR>,
    pub to: SquareIR,
    pub drop: bool,
    pub promote: bool,
    pub capture: Option<CaptureIR>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CaptureIR {
    Any,
    None,
    Pieces { pieces: PieceSet, negated: bool },
}

impl ConstraintSetIR {
    pub fn is_empty(&self) -> bool {
        *self == ConstraintSetIR::default()
    }

    /// `other` をこちらへ足す。両方にあって食い違う角交換か居玉は合わせられないので、
    /// 何も変えずに false を返す
    #[must_use]
    pub fn merge(&mut self, other: &ConstraintSetIR) -> bool {
        if conflicts(&self.bishop_exchange, &other.bishop_exchange)
            || conflicts(&self.igyoku, &other.igyoku)
        {
            return false;
        }
        self.ply = match (self.ply, other.ply) {
            (Some(a), Some(b)) => Some(a.intersect(b)),
            (a, b) => a.or(b),
        };
        self.no_drop |= other.no_drop;
        self.bishop_exchange = self.bishop_exchange.or(other.bishop_exchange);
        self.igyoku = self.igyoku.or(other.igyoku);
        self.regions.extend_from_slice(&other.regions);
        self.hands.extend_from_slice(&other.hands);
        self.unmoved.extend_from_slice(&other.unmoved);
        self.paths.extend_from_slice(&other.paths);
        self.finish_moves.extend_from_slice(&other.finish_moves);
        true
    }
}

/// 両方にあって食い違うか
pub(super) fn conflicts<T: PartialEq>(a: &Option<T>, b: &Option<T>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if a != b)
}

impl VariantIR {
    pub fn has_grid(&self) -> bool {
        !self.cells.is_empty() || !self.grid_or_groups.is_empty()
    }
}

impl CatalogIR {
    /// 正規形にする
    pub fn normalize(&mut self) {
        for entry in &mut self.entries {
            entry.normalize();
        }
    }
}

impl EntryIR {
    pub fn id(&self) -> &str {
        match self {
            EntryIR::Group(group) => &group.id,
            EntryIR::Formation(formation) => &formation.id,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            EntryIR::Group(group) => &group.name,
            EntryIR::Formation(formation) => &formation.name,
        }
    }

    pub fn aliases(&self) -> &[String] {
        match self {
            EntryIR::Group(group) => &group.aliases,
            EntryIR::Formation(formation) => &formation.aliases,
        }
    }

    pub fn belongs_to(&self) -> &[String] {
        match self {
            EntryIR::Group(group) => &group.belongs_to,
            EntryIR::Formation(formation) => &formation.belongs_to,
        }
    }

    pub fn note(&self) -> Option<&str> {
        match self {
            EntryIR::Group(group) => group.note.as_deref(),
            EntryIR::Formation(formation) => formation.note.as_deref(),
        }
    }

    pub fn formation(&self) -> Option<&FormationIR> {
        match self {
            EntryIR::Group(_) => None,
            EntryIR::Formation(formation) => Some(formation),
        }
    }

    /// 正規形にする
    pub fn normalize(&mut self) {
        match self {
            EntryIR::Group(group) => drop_empty_note(&mut group.note),
            EntryIR::Formation(formation) => formation.normalize(),
        }
    }
}

fn drop_empty_note(note: &mut Option<String>) {
    if note.as_deref() == Some("") {
        *note = None;
    }
}

impl FormationIR {
    fn normalize(&mut self) {
        drop_empty_note(&mut self.note);
        for variant in &mut self.variants {
            variant.cells.sort_by_key(|cell| cell.square.index());
            for group in &mut variant.grid_or_groups {
                group.squares.sort_by_key(|square| square.index());
            }
            variant.grid_or_groups.sort_by_key(|group| group.group_id);
        }
        // 変化が 1 つだけなら共通の条件と区別が無い。合わせられない食い違いは
        // そのまま残し、検証器 (E012) に言わせる
        if let [only] = self.variants.as_mut_slice()
            && self.shared.merge(&only.constraints)
        {
            only.constraints = ConstraintSetIR::default();
            only.label = None;
        }
    }
}
