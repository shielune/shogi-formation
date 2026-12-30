//! 走査器の答え合わせに使う、いちばん素朴な照らし方。
//!
//! 毎手、全部の定義を依存の順に最初から照らし、履歴の条件はそのつど指し手の列を
//! 頭から読み直して決める。速さのための控えは持たない。
//!
//! 走査器と同じ間違いをしないよう、engine.rs・plan.rs・history.rs・path_fsm.rs・ranking.rs の
//! 関数は 1 つも呼ばず、仕様 (docs/dsl-v2.md §6) から IR を直に読む。共有するのは盤
//! (board.rs) と、結果を比べるための型だけ。

use std::cmp::Ordering;

use super::engine::{CatalogScan, DetectionEvent, GameScan};
use super::ir::*;
use crate::board::{Move, NO_PIECE, Position, cell_color, cell_type, file_of, rank_of};

type Square = (u8, u8);

/// 1 枚の駒が立った所 1 つ
#[derive(Clone, Copy)]
struct Stop {
    square: Square,
    color: u8,
    before: PieceCode,
    after: PieceCode,
}

pub struct Naive<'a> {
    catalogs: [&'a CatalogIR; 2],
    /// 照らす順の、カタログを通した番号
    order: Vec<usize>,
}

/// 1 局の途中
#[derive(Clone)]
pub struct Session<'a> {
    naive: &'a Naive<'a>,
    /// `positions[p]` は p 手目を指したあと
    positions: Vec<Position>,
    /// `moves[p - 1]` が p 手目。None は手番を渡しただけ
    moves: Vec<Option<Move>>,
    /// 駒 1 枚ごとの、まだ盤に居るかと、立った所。取られた駒が踏み終えた `path:` は
    /// 成り立ったままなので、取られても消さない
    trails: Vec<(bool, Vec<Stop>)>,
    pub established: Vec<[bool; 2]>,
    events: Vec<DetectionEvent>,
}

fn piece_code(t: u8) -> PieceCode {
    PieceCode::ALL[usize::from(t)]
}

/// 盤の升と定義の升を入れ替える (どちら向きでも同じ)
fn turned(square: Square, side: u8) -> Square {
    if side == 0 {
        square
    } else {
        (10 - square.0, 10 - square.1)
    }
}

fn owner_of(color: u8, side: u8) -> PieceOwner {
    if color == side {
        PieceOwner::Own
    } else {
        PieceOwner::Opponent
    }
}

fn promoted_form(piece: PieceCode) -> PieceCode {
    PieceCode::ALL
        .into_iter()
        .find(|p| p.is_promoted() && p.base() == piece)
        .expect("the validator rejects \"+\" on other pieces")
}

fn place(square: SquareIR) -> Square {
    (square.file(), square.rank())
}

impl<'a> Naive<'a> {
    pub fn new(castles: &'a CatalogIR, strategies: &'a CatalogIR) -> Naive<'a> {
        let mut naive = Naive {
            catalogs: [castles, strategies],
            order: Vec::new(),
        };
        let mut left: Vec<usize> = (0..naive.len())
            .filter(|&def| naive.formation(def).is_some())
            .collect();
        while !left.is_empty() {
            let ready = |def: &&usize| {
                naive
                    .references(**def)
                    .iter()
                    .all(|(target, ..)| naive.order.contains(target))
            };
            let fallback = |def: usize| {
                let formation = naive.formation(def).unwrap();
                formation.role.is_fallback() && formation.evaluate == Evaluate::GameEnd
            };
            let next = *left
                .iter()
                .filter(ready)
                .find(|def| !fallback(**def))
                .or_else(|| left.iter().find(ready))
                .expect("the validator rejects cycles");
            left.retain(|&def| def != next);
            naive.order.push(next);
        }
        naive
    }

    fn len(&self) -> usize {
        self.catalogs[0].entries.len() + self.catalogs[1].entries.len()
    }

    fn entry(&self, def: usize) -> &'a EntryIR {
        let castles = self.catalogs[0].entries.len();
        if def < castles {
            &self.catalogs[0].entries[def]
        } else {
            &self.catalogs[1].entries[def - castles]
        }
    }

    pub fn formation(&self, def: usize) -> Option<&'a FormationIR> {
        self.entry(def).formation()
    }

    fn kind(&self, def: usize) -> CatalogKind {
        if def < self.catalogs[0].entries.len() {
            CatalogKind::Castle
        } else {
            CatalogKind::Strategy
        }
    }

    fn find(&self, kind: CatalogKind, name: &str) -> usize {
        let all = || (0..self.len()).filter(|&def| self.kind(def) == kind);
        all()
            .find(|&def| self.entry(def).name() == name)
            .or_else(|| all().find(|&def| self.entry(def).aliases().iter().any(|a| a == name)))
            .or_else(|| all().find(|&def| self.entry(def).id() == name))
            .expect("the validator rejects dangling references")
    }

    /// `(相手, 陣営, excludes か)`
    fn references(&self, def: usize) -> Vec<(usize, SideScope, bool)> {
        let formation = self.formation(def).unwrap();
        let of = |list: &[RefPredicateIR], excluded: bool| -> Vec<_> {
            list.iter()
                .map(|r| (self.find(r.kind, &r.target), r.side, excluded))
                .collect()
        };
        [
            of(&formation.requires, false),
            of(&formation.excludes, true),
        ]
        .concat()
    }

    pub fn start(&'a self, initial: &Position) -> Session<'a> {
        let trails = (0..81u8)
            .filter(|&sq| initial.cells[usize::from(sq)] != 0)
            .map(|sq| {
                let c = initial.cells[usize::from(sq)];
                let stop = Stop {
                    square: (file_of(sq), rank_of(sq)),
                    color: cell_color(c),
                    before: piece_code(cell_type(c)),
                    after: piece_code(cell_type(c)),
                };
                (true, vec![stop])
            })
            .collect();
        Session {
            naive: self,
            positions: vec![initial.clone()],
            moves: Vec::new(),
            trails,
            established: vec![[false; 2]; self.len()],
            events: Vec::new(),
        }
    }

    pub fn scan(&'a self, initial: &Position, usis: &[u8], mover_only: bool) -> GameScan {
        let mut session = self.start(initial);
        session.play_all(usis, mover_only, usize::MAX);
        session.finish()
    }

    fn role_rank(&self, def: usize) -> u8 {
        match self.formation(def).unwrap().role.as_str() {
            "complete" => 3,
            "opening" | "transitional" => 2,
            _ => 1,
        }
    }

    fn refines(&self, def: usize) -> Vec<usize> {
        let formation = self.formation(def).unwrap();
        formation
            .refines
            .iter()
            .map(|name| self.find(self.kind(def), name))
            .collect()
    }

    fn depth(&self, def: usize) -> usize {
        let targets = self.refines(def);
        targets
            .iter()
            .map(|&t| self.depth(t) + 1)
            .max()
            .unwrap_or(0)
    }

    /// `def` から `refines:` を 1 回以上辿って `target` に着くか
    fn reaches(&self, def: usize, target: usize) -> bool {
        self.refines(def)
            .iter()
            .any(|&t| t == target || self.reaches(t, target))
    }

    fn main_tag(&self, events: &[DetectionEvent], side: u8) -> Option<DetectionEvent> {
        let own: Vec<_> = events.iter().filter(|e| e.side == side).collect();
        let mut best: Option<DetectionEvent> = None;
        for event in &own {
            let def = event.def_id as usize;
            if own.iter().any(|e| self.reaches(e.def_id as usize, def)) {
                continue;
            }
            if best.is_none_or(|best| self.better(event, &best)) {
                best = Some(**event);
            }
        }
        best
    }

    fn better(&self, a: &DetectionEvent, b: &DetectionEvent) -> bool {
        let (x, y) = (a.def_id as usize, b.def_id as usize);
        if self.role_rank(x) != self.role_rank(y) {
            return self.role_rank(x) > self.role_rank(y);
        }
        if self.depth(x) != self.depth(y) {
            return self.depth(x) > self.depth(y);
        }
        if a.ply != b.ply {
            return a.ply < b.ply;
        }
        self.entry(x).id().as_bytes() < self.entry(y).id().as_bytes()
    }

    fn event_order(&self, a: &DetectionEvent, b: &DetectionEvent) -> Ordering {
        let (x, y) = (a.def_id as usize, b.def_id as usize);
        a.ply
            .cmp(&b.ply)
            .then(self.role_rank(y).cmp(&self.role_rank(x)))
            .then(self.depth(y).cmp(&self.depth(x)))
            .then(self.entry(x).id().cmp(self.entry(y).id()))
            .then(a.side.cmp(&b.side))
    }
}

impl<'a> Session<'a> {
    fn ply(&self) -> usize {
        self.moves.len()
    }

    pub fn position(&self) -> &Position {
        self.positions.last().unwrap()
    }

    pub fn play_all(&mut self, usis: &[u8], mover_only: bool, limit: usize) {
        for usi in usis.chunks(5) {
            if self.ply() == limit {
                return;
            }
            let Some(m) = self.position().move_from_usi(usi) else {
                return;
            };
            if !self.position().is_valid_move(&m) {
                return;
            }
            self.play(m);
            self.evaluate(mover_only);
        }
    }

    /// 手番を渡す。手数だけが進む
    pub fn pass(&mut self) {
        let mut pos = self.position().clone();
        pos.turn ^= 1;
        self.positions.push(pos);
        self.moves.push(None);
    }

    pub fn play(&mut self, m: Move) {
        let mut pos = self.position().clone();
        pos.do_move(&m);
        self.positions.push(pos);
        self.moves.push(Some(m));
        let to = (file_of(m.to), rank_of(m.to));
        if m.captured != NO_PIECE {
            let taken = self.trail_at(to);
            self.trails[taken].0 = false;
        }
        let before = piece_code(m.piece_type);
        let stop = Stop {
            square: to,
            color: m.color,
            before,
            after: if m.promote {
                promoted_form(before)
            } else {
                before
            },
        };
        if m.is_drop() {
            self.trails.push((true, vec![stop]));
        } else {
            let mover = self.trail_at((file_of(m.from), rank_of(m.from)));
            self.trails[mover].1.push(stop);
        }
    }

    fn trail_at(&self, square: Square) -> usize {
        self.trails
            .iter()
            .position(|(alive, trail)| *alive && trail.last().unwrap().square == square)
            .expect("a piece stands here")
    }

    /// 最後の手のあとで、全部の定義を照らす
    pub fn evaluate(&mut self, mover_only: bool) {
        let mover = self.moves.last().unwrap().unwrap().color;
        for &def in &self.naive.order {
            if self.naive.formation(def).unwrap().evaluate == Evaluate::GameEnd {
                continue;
            }
            for side in [0, 1] {
                if !mover_only || side == mover {
                    self.try_establish(def, side, self.ply());
                }
            }
        }
    }

    fn try_establish(&mut self, def: usize, side: u8, ply: usize) {
        if self.established[def][usize::from(side)] || !self.gates_open(def, side) {
            return;
        }
        let formation = self.naive.formation(def).unwrap();
        for index in 0..formation.variants.len() {
            if self.variant_holds(formation, index, side) {
                self.established[def][usize::from(side)] = true;
                self.events.push(DetectionEvent {
                    def_id: def as u32,
                    side,
                    ply: ply as u16,
                    variant_index: index as u16,
                });
                return;
            }
        }
    }

    pub fn finish(mut self) -> GameScan {
        let naive = self.naive;
        if self.ply() > 0 {
            let outbreak = self.moves.iter().position(|m| {
                let captured = m.unwrap().captured;
                captured != NO_PIECE
                    && !matches!(
                        piece_code(captured).base(),
                        PieceCode::Pawn | PieceCode::Bishop
                    )
            });
            let ply = outbreak.map_or(self.ply(), |i| i + 1);
            for &def in &naive.order {
                let formation = naive.formation(def).unwrap();
                if formation.evaluate != Evaluate::GameEnd {
                    continue;
                }
                for side in [0, 1] {
                    let castled = (0..naive.len()).any(|other| {
                        naive.kind(other) == CatalogKind::Castle
                            && self.established[other][usize::from(side)]
                            && !naive.formation(other).unwrap().role.is_fallback()
                    });
                    if !(formation.role.is_fallback() && castled) {
                        self.try_establish(def, side, ply);
                    }
                }
            }
        }
        let of = |kind: CatalogKind| {
            let mut events: Vec<DetectionEvent> = self
                .events
                .iter()
                .filter(|e| naive.kind(e.def_id as usize) == kind)
                .copied()
                .collect();
            events.sort_by(|a, b| naive.event_order(a, b));
            CatalogScan {
                main_tags: [0, 1].map(|side| naive.main_tag(&events, side)),
                events,
            }
        };
        GameScan {
            legal_plies: self.ply() as u16,
            castles: of(CatalogKind::Castle),
            strategies: of(CatalogKind::Strategy),
        }
    }

    pub fn gates_open(&self, def: usize, side: u8) -> bool {
        self.naive
            .references(def)
            .into_iter()
            .all(|(target, scope, excluded)| {
                let [black, white] = self.established[target];
                let (own, opponent) = if side == 0 {
                    (black, white)
                } else {
                    (white, black)
                };
                let hit = match scope {
                    SideScope::Own => own,
                    SideScope::Opponent => opponent,
                    SideScope::Any => own || opponent,
                };
                hit != excluded
            })
    }

    /// 定義の升に居る駒を `side` から見る
    fn at(&self, square: Square, side: u8) -> Option<(PieceOwner, PieceCode)> {
        let (file, rank) = turned(square, side);
        let c = self.position().cells[usize::from((rank - 1) * 9 + (9 - file))];
        (c != 0).then(|| (owner_of(cell_color(c), side), piece_code(cell_type(c))))
    }

    /// 定義の升に居る駒が、打たれてから動いていないか
    fn dropped_at(&self, square: Square, side: u8) -> bool {
        let square = turned(square, side);
        self.moves
            .iter()
            .flatten()
            .rfind(|m| (file_of(m.to), rank_of(m.to)) == square)
            .is_some_and(Move::is_drop)
    }

    pub fn variant_holds(&self, formation: &FormationIR, index: usize, side: u8) -> bool {
        let variant = &formation.variants[index];
        let sets = [&formation.shared, &variant.constraints];
        let no_drop = sets.iter().any(|set| set.no_drop);
        let finish: Vec<&FinishMoveIR> = sets.iter().flat_map(|set| &set.finish_moves).collect();
        let stands = |square: Square, owner: PieceOwner, pieces: Option<PieceSet>| {
            self.at(square, side).is_some_and(|(o, piece)| {
                o == owner
                    && pieces.is_none_or(|pieces| pieces.contains(piece))
                    && !(no_drop && owner == PieceOwner::Own && self.dropped_at(square, side))
            })
        };
        sets.iter().all(|set| self.set_holds(set, side, &stands))
            && (finish.is_empty() || finish.iter().any(|f| self.finished_by(f, side)))
            && variant.cells.iter().all(|cell| {
                let square = place(cell.square);
                match cell.matcher {
                    CellMatcher::Empty => self.at(square, side).is_none(),
                    CellMatcher::AnyPiece { owner } => stands(square, owner, None),
                    CellMatcher::Pieces {
                        owner,
                        pieces,
                        negated: false,
                    } => stands(square, owner, Some(pieces)),
                    CellMatcher::Pieces { owner, pieces, .. } => !self
                        .at(square, side)
                        .is_some_and(|(o, piece)| o == owner && pieces.contains(piece)),
                }
            })
            && variant.grid_or_groups.iter().all(|group| {
                group
                    .squares
                    .iter()
                    .any(|&square| stands(place(square), group.owner, group.pieces))
            })
    }

    fn set_holds(
        &self,
        set: &ConstraintSetIR,
        side: u8,
        stands: &dyn Fn(Square, PieceOwner, Option<PieceSet>) -> bool,
    ) -> bool {
        let ply = self.ply() as u32;
        set.ply.is_none_or(|window| {
            window.min.is_none_or(|min| ply >= min) && window.max.is_none_or(|max| ply <= max)
        }) && set.regions.iter().all(|region| {
            (region.files.0..=region.files.1).any(|file| {
                (region.ranks.0..=region.ranks.1)
                    .any(|rank| stands((file, rank), region.owner, Some(region.pieces)))
            })
        }) && set.hands.iter().all(|hand| {
            let color = if hand.owner == PieceOwner::Own {
                side
            } else {
                1 - side
            };
            let held = self.position().hands[usize::from(color)][hand.piece as usize];
            u32::from(held) >= hand.min_count
        }) && set.unmoved.iter().all(|u| {
            let square = turned(place(u.square), side);
            self.at(place(u.square), side) == Some((u.owner, u.piece))
                && !self.moves.iter().flatten().any(|m| {
                    (file_of(m.to), rank_of(m.to)) == square
                        || !m.is_drop() && (file_of(m.from), rank_of(m.from)) == square
                })
        }) && set.paths.iter().all(|path| self.walked(path, side))
            && set.igyoku.is_none_or(|want| self.igyoku(side) == want)
            && set
                .bishop_exchange
                .is_none_or(|rule| self.exchanged(&rule, side))
    }

    fn finished_by(&self, finish: &FinishMoveIR, side: u8) -> bool {
        let Some(Some(m)) = self.moves.last() else {
            return false;
        };
        if m.color != side || turned((file_of(m.to), rank_of(m.to)), side) != place(finish.to) {
            return false;
        }
        if finish.drop && !m.is_drop() || finish.promote && !m.promote {
            return false;
        }
        if let Some(from) = finish.from
            && (m.is_drop() || turned((file_of(m.from), rank_of(m.from)), side) != place(from))
        {
            return false;
        }
        let taken = (m.captured != NO_PIECE).then(|| piece_code(m.captured));
        match (finish.capture, taken) {
            (None, _) | (Some(CaptureIR::Any), Some(_)) | (Some(CaptureIR::None), None) => true,
            (Some(CaptureIR::Pieces { pieces, negated }), Some(taken)) => {
                pieces.contains(taken) != negated
            }
            _ => false,
        }
    }

    fn walked(&self, path: &PathIR, side: u8) -> bool {
        fn follows(
            stops: &[Stop],
            steps: &[PathStepIR],
            fits: &dyn Fn(&Stop, &PathStepIR) -> bool,
        ) -> bool {
            let Some((step, rest)) = steps.split_first() else {
                return true;
            };
            (0..stops.len()).any(|i| fits(&stops[i], step) && follows(&stops[i + 1..], rest, fits))
        }
        let fits = |stop: &Stop, step: &PathStepIR| {
            turned(stop.square, side) == place(step.square)
                && if step.promoted {
                    path.pieces
                        .iter()
                        .any(|piece| promoted_form(piece) == stop.after)
                } else {
                    path.pieces.contains(stop.before) || path.pieces.contains(stop.after)
                }
        };
        self.trails.iter().any(|(_, trail)| {
            owner_of(trail[0].color, side) == path.owner && follows(trail, &path.steps, &fits)
        })
    }

    fn igyoku(&self, side: u8) -> bool {
        // 先に戦端が開けば居玉、先に玉が動けば居玉でない
        for m in self.moves.iter().flatten() {
            if m.captured != NO_PIECE
                && !matches!(
                    piece_code(m.captured).base(),
                    PieceCode::Pawn | PieceCode::Bishop
                )
            {
                return true;
            }
            if m.color == side && !m.is_drop() && piece_code(m.piece_type) == PieceCode::King {
                return false;
            }
        }
        true
    }

    fn exchanged(&self, rule: &BishopExchangeIR, side: u8) -> bool {
        let captures: Vec<(u32, u8)> = (1..)
            .zip(&self.moves)
            .filter_map(|(ply, m)| m.map(|m| (ply, m)))
            .filter(|(_, m)| {
                m.captured != NO_PIECE && piece_code(m.captured).base() == PieceCode::Bishop
            })
            .map(|(ply, m)| (ply, m.color))
            .collect();
        let mut pairs = Vec::new();
        for &(t1, c1) in &captures {
            for &(t2, c2) in &captures {
                if t1 < t2
                    && c1 != c2
                    && rule.max_ply.is_none_or(|max| t2 <= max)
                    && rule.recapture_within.is_none_or(|n| t2 - t1 <= n)
                {
                    pairs.push((t2, t1, c1));
                }
            }
        }
        let first = pairs.iter().min().map(|&(_, _, starter)| starter);
        match rule.initiator {
            BishopInitiator::Never => first.is_none(),
            BishopInitiator::Any => first.is_some(),
            BishopInitiator::Own => first == Some(side),
            BishopInitiator::Opponent => first.is_some_and(|starter| starter != side),
        }
    }
}
