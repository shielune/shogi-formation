//! 変化 1 つを、陣営ごとの照合の形に直したものと、照らし直すきっかけの索引。
//!
//! 照らし直さなくてよい理由は v1 の plan.rs と同じで、成り立たない条件が成り立つ側へ
//! 変わる道がどれも索引に載っていることにある。`unmoved:`・`igyoku: true`・
//! `bishop_exchange: never`・`excludes:`・手数の上限は、成り立たない側へしか動かない。

use super::history::GameHistory;
use super::ir::{
    BishopExchangeIR, BishopInitiator, BoardCellIR, CaptureIR, CellMatcher, FinishMoveIR,
    FormationIR, HandIR, PathIR, PieceOwner, PieceSet, PlyWindowIR, RegionIR, UnmovedIR,
};
use super::path_fsm::{PathProgress, PathTable};
use super::validate::effective;
use crate::board::{DRAGON, HAND_TYPES, Move, NO_PIECE, Position, cell};
use crate::defs::rotate;

/// 升の中身 32 通りのうち、空の升
const EMPTY: u32 = 1;
const ALL_PIECES: u16 = (1 << (DRAGON + 1)) - 1;

pub(super) const fn color_of(owner: PieceOwner, side: u8) -> u8 {
    match owner {
        PieceOwner::Own => side,
        PieceOwner::Opponent => side ^ 1,
    }
}

fn types_of(pieces: Option<PieceSet>) -> u16 {
    pieces.map_or(ALL_PIECES, |pieces| {
        pieces
            .iter()
            .fold(0, |types, piece| types | 1 << piece as u8)
    })
}

/// 手番 `color` の `types` のどれかが居る中身の bit
fn accept(color: u8, types: u16) -> u32 {
    (0..=DRAGON)
        .filter(|&t| types & (1 << t) != 0)
        .fold(0, |bits, t| bits | 1 << cell(color, t))
}

/// 升に置ける中身の bit
pub(super) fn accept_cell(matcher: CellMatcher, side: u8) -> u32 {
    match matcher {
        CellMatcher::Empty => EMPTY,
        CellMatcher::AnyPiece { owner } => accept(color_of(owner, side), ALL_PIECES),
        CellMatcher::Pieces {
            owner,
            pieces,
            negated,
        } => {
            let bits = accept(color_of(owner, side), types_of(Some(pieces)));
            if negated { !bits } else { bits }
        }
    }
}

/// その升に自分の駒が居ることを求めるか (`no_drop` の対象)
pub(super) fn wants_own_piece(matcher: CellMatcher) -> bool {
    matches!(
        matcher,
        CellMatcher::AnyPiece {
            owner: PieceOwner::Own
        } | CellMatcher::Pieces {
            owner: PieceOwner::Own,
            negated: false,
            ..
        }
    )
}

/// `where:` か `?1:G` を片方の陣営から見たもの
#[derive(Clone, Copy, Debug)]
pub(super) struct Region {
    pub accept: u32,
    pub squares: u128,
    /// `no_drop` のもとで、打った駒を数えない
    pub skip_dropped: bool,
}

/// 陣営 1 つぶんの照合。升はすべて回したあとの添字
#[derive(Clone, Debug)]
pub(super) struct Shape {
    /// `(升, 置ける中身の bit)`。同じ升は 1 つ
    pub checks: Box<[(u8, u32)]>,
    /// 打ったままの自分の駒であってはならない升。`no_drop` でなければ空
    pub not_dropped: u128,
    /// `where:` (共通・変化の順) のあとに OR 群 (番号の順)
    pub regions: Box<[Region]>,
    pub tracks: Box<[u16]>,
}

/// 変化 1 つ。条件は共通のものを足してある
#[derive(Clone, Debug)]
pub(super) struct Variant {
    /// 属する定義の、走査の順での番号
    pub node: u16,
    pub index: u16,
    pub lo: u32,
    pub hi: u32,
    pub ply: Option<PlyWindowIR>,
    pub no_drop: bool,
    pub igyoku: Option<bool>,
    pub bishop: Option<BishopExchangeIR>,
    pub cells: Box<[BoardCellIR]>,
    pub hands: Box<[HandIR]>,
    pub unmoved: Box<[UnmovedIR]>,
    pub finish: Box<[FinishMoveIR]>,
    /// `[先手, 後手]`
    pub shapes: [Shape; 2],
}

/// 照らすときに見る、その時点の対局の状態
#[derive(Clone, Debug)]
pub(super) struct State {
    pub pos: Position,
    pub history: GameHistory,
    pub paths: PathProgress,
    /// 升の中身ごとの、それが居る升
    boards: [u128; 32],
}

impl State {
    pub fn new(initial: &Position, table: &PathTable) -> State {
        let history = GameHistory::new(&initial.cells);
        let paths = PathProgress::new(table, &initial.cells, |sq| history.piece_id(sq));
        let mut boards = [0; 32];
        for (sq, &c) in initial.cells.iter().enumerate() {
            boards[usize::from(c)] |= 1 << sq;
        }
        State {
            pos: initial.clone(),
            history,
            paths,
            boards,
        }
    }

    /// 1 手指す。踏み終えた `path:` を `done` に渡す
    pub fn play(&mut self, table: &PathTable, m: &Move, ply: u16, done: impl FnMut(u16)) {
        let squares = [m.to, if m.is_drop() { m.to } else { m.from }];
        for sq in squares {
            self.boards[usize::from(self.pos.cells[usize::from(sq)])] &= !(1 << sq);
        }
        let piece_id = self.history.record_move(m, ply);
        self.pos.do_move(m);
        for sq in squares {
            self.boards[usize::from(self.pos.cells[usize::from(sq)])] |= 1 << sq;
        }
        self.paths.advance(table, m, piece_id, done);
    }

    pub fn region_holds(&self, region: &Region, side: u8) -> bool {
        let mut squares = region.squares;
        if region.skip_dropped {
            squares &= !self.history.dropped(side);
        }
        let mut bits = region.accept;
        while bits != 0 {
            if self.boards[bits.trailing_zeros() as usize] & squares != 0 {
                return true;
            }
            bits &= bits - 1;
        }
        false
    }

    pub fn hand_count(&self, hand: &HandIR, side: u8) -> u32 {
        self.pos
            .hand_count(color_of(hand.owner, side), hand.piece as u8)
            .map_or(0, u32::from)
    }

    pub fn unmoved_holds(&self, unmoved: &UnmovedIR, side: u8) -> bool {
        self.history.is_unmoved(
            &self.pos.cells,
            rotate(unmoved.square.index() as u8, side),
            color_of(unmoved.owner, side),
            unmoved.piece as u8,
        )
    }
}

/// `finish:` の 1 件が、`side` の指した手 `m` に当たるか
pub(super) fn finish_matches(finish: &FinishMoveIR, side: u8, m: &Move) -> bool {
    let captured = m.captured != NO_PIECE;
    let capture_holds = match finish.capture {
        None => true,
        Some(CaptureIR::Any) => captured,
        Some(CaptureIR::None) => !captured,
        Some(CaptureIR::Pieces { pieces, negated }) => {
            captured && (types_of(Some(pieces)) & 1 << m.captured != 0) != negated
        }
    };
    let from_holds = match finish.from {
        None => !finish.drop || m.is_drop(),
        Some(from) => !m.is_drop() && m.from == rotate(from.index() as u8, side),
    };
    m.color == side
        && m.to == rotate(finish.to.index() as u8, side)
        && capture_holds
        && from_holds
        && (!finish.promote || m.promote)
}

impl Variant {
    /// `path:` の番号が尽きれば None
    pub fn new(
        formation: &FormationIR,
        node: u16,
        index: usize,
        table: &mut PathTable,
    ) -> Option<Variant> {
        let set = effective(formation, index);
        let own = &formation.variants[index];
        let paths = set
            .paths
            .iter()
            .map(|path: &PathIR| table.intern(path))
            .collect::<Option<Vec<u16>>>()?;
        let shapes = [0, 1].map(|side| {
            let region = |owner, pieces, squares| Region {
                accept: accept(color_of(owner, side), types_of(pieces)),
                squares,
                skip_dropped: set.no_drop && owner == PieceOwner::Own,
            };
            let boxes = set
                .regions
                .iter()
                .map(|r| region(r.owner, Some(r.pieces), region_squares(r, side)));
            let groups = own.grid_or_groups.iter().map(|group| {
                let squares = group.squares.iter().fold(0, |bits, square| {
                    bits | 1 << rotate(square.index() as u8, side)
                });
                region(group.owner, group.pieces, squares)
            });
            let at = |cell: &BoardCellIR| rotate(cell.square.index() as u8, side);
            let mut checks: Vec<(u8, u32)> = Vec::new();
            for cell in &own.cells {
                let bits = accept_cell(cell.matcher, side);
                match checks.iter_mut().find(|check| check.0 == at(cell)) {
                    Some(check) => check.1 &= bits,
                    None => checks.push((at(cell), bits)),
                }
            }
            Shape {
                not_dropped: own
                    .cells
                    .iter()
                    .filter(|cell| set.no_drop && wants_own_piece(cell.matcher))
                    .fold(0, |bits, cell| bits | 1 << at(cell)),
                checks: checks.into(),
                regions: boxes.chain(groups).collect(),
                tracks: paths.iter().map(|&p| PathTable::track(p, side)).collect(),
            }
        });
        Some(Variant {
            node,
            index: index as u16,
            lo: set.ply.and_then(|ply| ply.min).unwrap_or(0),
            hi: set.ply.and_then(|ply| ply.max).unwrap_or(u32::MAX),
            ply: set.ply,
            no_drop: set.no_drop,
            igyoku: set.igyoku,
            bishop: set.bishop_exchange,
            cells: own.cells.clone().into(),
            hands: set.hands.into(),
            unmoved: set.unmoved.into(),
            finish: set.finish_moves.into(),
            shapes,
        })
    }

    pub fn in_window(&self, ply: u32) -> bool {
        self.lo <= ply && ply <= self.hi
    }

    /// 決め手の指定が無いか、最後の手 `last` が `side` の指した決め手のどれかか
    pub fn finish_holds(&self, side: u8, last: Option<&Move>) -> bool {
        self.finish.is_empty()
            || last.is_some_and(|m| self.finish.iter().any(|f| finish_matches(f, side, m)))
    }

    /// 盤の升の照合。走査は数え上げで見るので、数え上げの無い所でだけ使う
    pub fn cells_hold(&self, state: &State, side: u8) -> bool {
        self.shapes[usize::from(side)]
            .checks
            .iter()
            .all(|&(sq, bits)| bits & 1 << state.pos.cells[usize::from(sq)] != 0)
    }

    /// 手数の窓・決め手・盤の升の中身を除く、残りの条件
    pub fn holds_beyond_cells(&self, state: &State, side: u8) -> bool {
        let shape = &self.shapes[usize::from(side)];
        shape.not_dropped & state.history.dropped(side) == 0
            && shape.regions.iter().all(|r| state.region_holds(r, side))
            && self
                .hands
                .iter()
                .all(|hand| state.hand_count(hand, side) >= hand.min_count)
            && self.unmoved.iter().all(|u| state.unmoved_holds(u, side))
            && shape.tracks.iter().all(|&t| state.paths.is_completed(t))
            && self
                .igyoku
                .is_none_or(|want| state.history.igyoku(side) == want)
            && self
                .bishop
                .is_none_or(|rule| state.history.bishop_exchange_holds(&rule, side))
    }

    /// 前提を除く全部の条件
    pub fn holds(&self, state: &State, side: u8, ply: u32, last: Option<&Move>) -> bool {
        self.in_window(ply)
            && self.finish_holds(side, last)
            && self.cells_hold(state, side)
            && self.holds_beyond_cells(state, side)
    }
}

fn region_squares(region: &RegionIR, side: u8) -> u128 {
    let mut squares = 0;
    for rank in region.ranks.0..=region.ranks.1 {
        for file in region.files.0..=region.files.1 {
            squares |= 1 << rotate(crate::board::square(file, rank), side);
        }
    }
    squares
}

/// 番号ごとの一覧を 1 本に詰めたもの
#[derive(Clone, Debug)]
pub(super) struct Lists {
    start: Box<[u32]>,
    items: Box<[u16]>,
}

impl Lists {
    fn build(buckets: usize, mut pairs: Vec<(usize, u16)>) -> Lists {
        pairs.sort_unstable();
        pairs.dedup();
        let mut start = vec![0u32; buckets + 1];
        for &(bucket, _) in &pairs {
            start[bucket + 1] += 1;
        }
        for i in 0..buckets {
            start[i + 1] += start[i];
        }
        Lists {
            start: start.into(),
            items: pairs.into_iter().map(|(_, item)| item).collect(),
        }
    }

    pub fn get(&self, bucket: usize) -> &[u16] {
        &self.items[self.start[bucket] as usize..self.start[bucket + 1] as usize]
    }
}

/// 陣営 1 つぶんの、「これが起きたら照らし直す定義」の索引
#[derive(Clone, Debug)]
pub(super) struct Triggers {
    /// `升 * 32 + 中身` → その升にその中身が来ると埋まる領域を持つ定義
    pub arrivals: Lists,
    /// `持ち主の手番 * 7 + 駒種`
    pub hands: Lists,
    /// `path:` の番号 (`PathTable::track`)
    pub tracks: Lists,
    /// 決め手の行き先の升
    pub finish: Lists,
}

impl Triggers {
    pub fn build(variants: &[Variant], side: u8, tracks: usize) -> Triggers {
        let mut arrivals = Vec::new();
        let mut hands = Vec::new();
        let mut done = Vec::new();
        let mut finish = Vec::new();
        for variant in variants {
            let shape = &variant.shapes[usize::from(side)];
            let node = variant.node;
            for region in &shape.regions {
                for sq in (0..81).filter(|sq| region.squares & 1 << sq != 0) {
                    let contents = (0..32).filter(|c| region.accept & 1 << c != 0);
                    arrivals.extend(contents.map(|c| (sq * 32 + c, node)));
                }
            }
            for hand in &variant.hands {
                let color = usize::from(color_of(hand.owner, side));
                hands.push((color * HAND_TYPES + hand.piece as usize, node));
            }
            done.extend(shape.tracks.iter().map(|&t| (usize::from(t), node)));
            for f in &variant.finish {
                finish.push((usize::from(rotate(f.to.index() as u8, side)), node));
            }
        }
        Triggers {
            arrivals: Lists::build(81 * 32, arrivals),
            hands: Lists::build(2 * HAND_TYPES, hands),
            tracks: Lists::build(tracks, done),
            finish: Lists::build(81, finish),
        }
    }
}

/// 陣営によらないきっかけ
#[derive(Clone, Debug)]
pub(super) struct SharedTriggers {
    /// `(窓の始まり, 定義)` を早い順に
    pub windows: Box<[(u32, u16)]>,
    /// 自分の玉が初めて動くと成り立ちうる定義 (`igyoku: false`)
    pub king: Box<[u16]>,
    /// 角を取る手で成り立ちうる定義
    pub bishop: Box<[u16]>,
}

impl SharedTriggers {
    pub fn build(variants: &[Variant]) -> SharedTriggers {
        let mut windows: Vec<(u32, u16)> = variants.iter().map(|v| (v.lo, v.node)).collect();
        windows.sort_unstable();
        windows.dedup();
        let nodes = |wanted: &dyn Fn(&Variant) -> bool| {
            let mut nodes: Vec<u16> = variants
                .iter()
                .filter(|variant| wanted(variant))
                .map(|variant| variant.node)
                .collect();
            nodes.dedup();
            nodes.into_boxed_slice()
        };
        SharedTriggers {
            windows: windows.into(),
            king: nodes(&|v| v.igyoku == Some(false)),
            bishop: nodes(&|v| {
                v.bishop
                    .is_some_and(|rule| rule.initiator != BishopInitiator::Never)
            }),
        }
    }
}
