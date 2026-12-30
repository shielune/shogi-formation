//! 走査器と素朴な照らし方を、でたらめな棋譜と、その棋譜に現れた局面から作った定義で
//! 突き合わせる。定義は局面を写して作るので成り立つことが多く、少しずつ崩すので
//! 成り立たないことも多い。

use super::super::naive_ref::Naive;
use super::super::progress::legal_moves;
use super::super::*;
use super::scan_support::{Linked, encode, position};
use crate::board::{
    BLACK, HAND_TYPES, KING, Move, NO_PIECE, NO_SQUARE, Position, WHITE, cell_color, cell_type,
    file_of, promoted, rank_of,
};
use crate::defs::rotate;

/// xorshift64*
pub struct Rng(pub u64);

impl Rng {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        ((self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 32) as usize) % n
    }

    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    pub fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

/// 駒の足跡の 1 つ `(升, 着く前の駒種, 着いた後の駒種)`
type Step = (u8, u8, u8);

/// 棋譜に現れた局面 1 つ
#[derive(Clone)]
struct Snapshot {
    pos: Position,
    ply: u32,
    last: Move,
    /// 升に居る駒の足跡
    trails: Vec<Vec<Step>>,
}

#[derive(Clone)]
pub struct Game {
    pub initial: Position,
    pub usis: Vec<u8>,
}

fn usi_of(m: &Move) -> [u8; 5] {
    let square = |sq: u8| [b'0' + file_of(sq), b'a' + rank_of(sq) - 1];
    let [a, b] = if m.is_drop() {
        [b"PLNSGBRK"[usize::from(m.piece_type)], b'*']
    } else {
        square(m.from)
    };
    let [c, d] = square(m.to);
    [a, b, c, d, if m.promote { b'+' } else { 0 }]
}

/// 合法手を 1 つ。取る手・打つ手・元の升へ戻る手を多めにする
fn random_move(rng: &mut Rng, pos: &Position, recent: &[Move]) -> Option<Move> {
    let make = |from: u8, to: u8, piece_type: u8, promote: bool| {
        let captured = match pos.cells[usize::from(to)] {
            0 => NO_PIECE,
            c => cell_type(c),
        };
        let m = Move {
            from,
            to,
            piece_type,
            color: pos.turn,
            promote,
            captured,
        };
        (captured != KING && pos.is_valid_move(&m)).then_some(m)
    };
    if rng.chance(12)
        && let Some(back) = recent.iter().rev().find(|m| m.color == pos.turn)
        && !back.is_drop()
        && pos.cells[usize::from(back.to)] != 0
        && let Some(m) = make(
            back.to,
            back.from,
            cell_type(pos.cells[usize::from(back.to)]),
            false,
        )
    {
        return Some(m);
    }
    let held: Vec<u8> = (0..HAND_TYPES as u8)
        .filter(|&t| pos.hands[usize::from(pos.turn)][usize::from(t)] > 0)
        .collect();
    let own: Vec<u8> = (0..81u8)
        .filter(|&sq| {
            let c = pos.cells[usize::from(sq)];
            c != 0 && cell_color(c) == pos.turn
        })
        .collect();
    let drops = !held.is_empty() && rng.chance(25);
    let wants_capture = rng.chance(30);
    let mut spare = None;
    for _ in 0..500 {
        let to = rng.below(81) as u8;
        let found = if drops {
            make(NO_SQUARE, to, rng.pick(&held), false)
        } else {
            let from = rng.pick(&own);
            let piece = cell_type(pos.cells[usize::from(from)]);
            make(from, to, piece, true)
                .filter(|_| rng.chance(80))
                .or_else(|| make(from, to, piece, false))
        };
        if let Some(m) = found {
            if !wants_capture || m.captured != NO_PIECE {
                return Some(m);
            }
            spare.get_or_insert(m);
        }
    }
    spare.or_else(|| {
        let all = legal_moves(pos);
        (!all.is_empty()).then(|| rng.pick(&all))
    })
}

const OPENINGS: [&str; 6] = [
    "7g7f 3c3d 8h2b+ 3a2b",
    "7g7f 3c3d 2g2f 2b8h+ 7i8h B*4e",
    "2g2f 8c8d 2f2e 8d8e 2e2d 2c2d 2h2d P*2c 2d2h",
    "7g7f 8c8d 2h6h 3c3d 6g6f 7a6b 7i7h 5a4b 5i4h 4b3b",
    "7g7f 3c3d 2h7h 8b4b 5i4h 5a6b 4h3h 6b7b 3h2h 7b8b",
    "7g7f 3c3d 6g6f 8c8d 7i6h 8d8e 6h7g 7a6b 2g2f",
];

fn random_game(rng: &mut Rng, plies: usize, snapshots: &mut Vec<Snapshot>) -> Game {
    let mut pos = Position::hirate();
    let mut initial = pos.clone();
    // 平手でない始まり。駒落ちのように、後手番から始まることもある
    if rng.chance(10) {
        for _ in 0..rng.below(5) {
            let sq = rng.below(81);
            if pos.cells[sq] != 0 && cell_type(pos.cells[sq]) != KING {
                pos.cells[sq] = 0;
            }
        }
        pos = Position::from_parts(pos.cells, pos.hands, rng.pick(&[BLACK, WHITE]));
        initial = pos.clone();
    } else if rng.chance(8) {
        // 駒の少ない、持駒の多い局面
        pos = position(
            &[
                (1, ". . . . k . . . ."),
                (2, ". r . . . . g . ."),
                (4, ". . p . +P . . . ."),
                (6, ". . . B . s . . ."),
                (8, ". . G . . . . R ."),
                (9, ". . . . K . . . ."),
            ],
            "P*3 S G N p*4 b s g",
            BLACK,
        );
        initial = pos.clone();
    }
    let mut trails: Vec<Vec<Step>> = (0u8..)
        .zip(&pos.cells)
        .map(|(sq, &c)| match c {
            0 => Vec::new(),
            c => vec![(sq, cell_type(c), cell_type(c))],
        })
        .collect();
    let opening = if rng.chance(50) {
        encode(rng.pick(&OPENINGS))
    } else {
        Vec::new()
    };
    let mut usis = Vec::new();
    let mut played: Vec<Move> = Vec::new();
    for ply in 1..=1 + rng.below(plies) {
        let book = opening
            .get((ply - 1) * 5..ply * 5)
            .and_then(|usi| pos.move_from_usi(usi))
            .filter(|m| pos.is_valid_move(m));
        let Some(m) = book.or_else(|| random_move(rng, &pos, &played)) else {
            break;
        };
        usis.extend(usi_of(&m));
        let mut trail = if m.is_drop() {
            Vec::new()
        } else {
            std::mem::take(&mut trails[usize::from(m.from)])
        };
        let after = if m.promote {
            promoted(m.piece_type)
        } else {
            m.piece_type
        };
        trail.push((m.to, m.piece_type, after));
        trails[usize::from(m.to)] = trail;
        pos.do_move(&m);
        played.push(m);
        if rng.chance(12) {
            snapshots.push(Snapshot {
                pos: pos.clone(),
                ply: ply as u32,
                last: m,
                trails: trails.clone(),
            });
        }
    }
    if rng.chance(8) {
        // 不正な手。そこで止まり、後ろは読まない
        usis.extend(*b"5e5d\0");
        usis.extend(*b"7g7f\0");
    }
    Game { initial, usis }
}

/// 局面を片方の陣営から見て、成り立つ (ことの多い) 条件を作る
struct Maker<'a> {
    rng: &'a mut Rng,
    snap: &'a Snapshot,
    side: u8,
}

impl Maker<'_> {
    fn square(&self, sq: u8) -> SquareIR {
        SquareIR::from_index(usize::from(rotate(sq, self.side))).unwrap()
    }

    fn owner(&self, color: u8) -> PieceOwner {
        if color == self.side {
            PieceOwner::Own
        } else {
            PieceOwner::Opponent
        }
    }

    fn random_owner(&mut self) -> PieceOwner {
        self.rng.pick(&[PieceOwner::Own, PieceOwner::Opponent])
    }

    /// 盤の駒 1 つ
    fn piece(&mut self) -> (u8, PieceOwner, PieceCode) {
        let mut taken: Vec<u8> = (0..81u8)
            .filter(|&sq| self.snap.pos.cells[usize::from(sq)] != 0)
            .collect();
        // 動いた駒と打った駒の近くを多めに見る
        if self.rng.chance(35) {
            taken = vec![self.snap.last.to];
        }
        let sq = self.rng.pick(&taken);
        let c = self.snap.pos.cells[usize::from(sq)];
        let piece = PieceCode::ALL[usize::from(cell_type(c))];
        (sq, self.owner(cell_color(c)), piece)
    }

    fn set_with(&mut self, piece: PieceCode) -> PieceSet {
        let extra = self.rng.below(3);
        let mut set = PieceSet::only(piece);
        for _ in 0..extra {
            set.insert(self.rng.pick(&PieceCode::ALL));
        }
        set
    }

    fn cell(&mut self) -> BoardCellIR {
        if self.rng.chance(25) {
            let sq = self.rng.below(81) as u8;
            let content = self.snap.pos.cells[usize::from(sq)];
            let owner = self.random_owner();
            let mut pieces: PieceSet = (0..1 + self.rng.below(3))
                .map(|_| self.rng.pick(&PieceCode::ALL))
                .collect();
            if content != 0 && self.owner(cell_color(content)) == owner && self.rng.chance(90) {
                let present = PieceCode::ALL[usize::from(cell_type(content))];
                pieces = pieces.iter().filter(|&p| p != present).collect();
            }
            let matcher = if content == 0 && self.rng.chance(60) || pieces.is_empty() {
                CellMatcher::Empty
            } else {
                CellMatcher::Pieces {
                    owner,
                    pieces,
                    negated: true,
                }
            };
            let square = self.square(sq);
            return BoardCellIR { square, matcher };
        }
        let (sq, owner, piece) = self.piece();
        let matcher = match self.rng.below(10) {
            0 => CellMatcher::AnyPiece { owner },
            1 | 2 => CellMatcher::Pieces {
                owner,
                pieces: self.set_with(piece),
                negated: false,
            },
            _ => CellMatcher::Pieces {
                owner,
                pieces: PieceSet::only(piece),
                negated: false,
            },
        };
        BoardCellIR {
            square: self.square(sq),
            matcher,
        }
    }

    fn cells(&mut self) -> Vec<BoardCellIR> {
        let mut cells: Vec<BoardCellIR> = Vec::new();
        for _ in 0..self.rng.below(6) {
            let cell = self.cell();
            if cells.iter().all(|c| c.square != cell.square) {
                cells.push(cell);
            }
        }
        cells
    }

    fn group(&mut self, group_id: u8, taken: &[BoardCellIR]) -> Option<GridOrGroupIR> {
        let (sq, owner, piece) = self.piece();
        let mut squares = vec![self.square(sq)];
        for _ in 0..1 + self.rng.below(4) {
            let square = SquareIR::from_index(self.rng.below(81)).unwrap();
            if !squares.contains(&square) {
                squares.push(square);
            }
        }
        squares.retain(|square| taken.iter().all(|cell| cell.square != *square));
        let pieces = (!self.rng.chance(20)).then(|| self.set_with(piece));
        (squares.len() >= 2).then_some(GridOrGroupIR {
            group_id,
            owner,
            pieces,
            squares,
        })
    }

    fn region(&mut self) -> RegionIR {
        let (sq, owner, piece) = self.piece();
        let square = self.square(sq);
        let mut range = |at: u8| {
            let lo = at.saturating_sub(self.rng.below(5) as u8).max(1);
            (lo, (at + self.rng.below(5) as u8).min(9))
        };
        let (files, ranks) = (range(square.file()), range(square.rank()));
        RegionIR {
            owner,
            pieces: self.set_with(piece),
            files,
            ranks,
        }
    }

    fn hand(&mut self) -> Option<HandIR> {
        let owner = self.random_owner();
        let color = if owner == PieceOwner::Own {
            self.side
        } else {
            self.side ^ 1
        };
        let piece = self.rng.below(HAND_TYPES);
        let held = u32::from(self.snap.pos.hands[usize::from(color)][piece]);
        (held > 0 || self.rng.chance(10)).then(|| HandIR {
            owner,
            piece: PieceCode::ALL[piece],
            min_count: (held + self.rng.below(3) as u32).saturating_sub(1).max(1),
        })
    }

    fn unmoved(&mut self) -> UnmovedIR {
        let hirate = Position::hirate();
        loop {
            let sq = self.rng.below(81) as u8;
            let c = hirate.cells[usize::from(sq)];
            if c != 0 {
                return UnmovedIR {
                    owner: self.owner(cell_color(c)),
                    piece: PieceCode::ALL[usize::from(cell_type(c))],
                    square: self.square(sq),
                };
            }
        }
    }

    fn path(&mut self) -> PathIR {
        let (mut sq, mut owner, _) = self.piece();
        // 長く歩いた駒を選ぶ
        for _ in 0..4 {
            let (other, other_owner, _) = self.piece();
            let length = |sq: u8| self.snap.trails[usize::from(sq)].len();
            if length(other) > length(sq) {
                (sq, owner) = (other, other_owner);
            }
        }
        // 成った駒は少ないので、居れば半分はそちらにする
        let promoted: Vec<u8> = (0..81u8)
            .filter(|&sq| {
                let c = self.snap.pos.cells[usize::from(sq)];
                c != 0 && PieceCode::ALL[usize::from(cell_type(c))].is_promoted()
            })
            .collect();
        if !promoted.is_empty() && self.rng.chance(50) {
            sq = self.rng.pick(&promoted);
            owner = self.owner(cell_color(self.snap.pos.cells[usize::from(sq)]));
        }
        let trail = &self.snap.trails[usize::from(sq)];
        let base = PieceCode::ALL[usize::from(trail[0].1)].base();
        let mut pieces = PieceSet::only(base);
        let mut steps = Vec::new();
        for &(sq, _, after) in trail {
            if !steps.is_empty() && self.rng.chance(35) {
                continue;
            }
            let after = PieceCode::ALL[usize::from(after)];
            steps.push(PathStepIR {
                square: self.square(sq),
                promoted: after.is_promoted() && base.can_promote() && self.rng.chance(60),
            });
        }
        if steps.iter().all(|step| !step.promoted) && self.rng.chance(30) {
            pieces = self.set_with(base);
        }
        if self.rng.chance(12) {
            let i = self.rng.below(steps.len());
            steps[i].square = SquareIR::from_index(self.rng.below(81)).unwrap();
        }
        PathIR {
            owner,
            pieces,
            steps,
        }
    }

    fn finish(&mut self) -> FinishMoveIR {
        let m = self.snap.last;
        let capture = match self.rng.below(6) {
            0 => Some(CaptureIR::Any),
            1 => Some(CaptureIR::None),
            2 | 3 => {
                let piece = if m.captured == NO_PIECE {
                    self.rng.pick(&PieceCode::ALL)
                } else {
                    PieceCode::ALL[usize::from(m.captured)]
                };
                let negated = self.rng.chance(30);
                Some(CaptureIR::Pieces {
                    pieces: self.set_with(piece),
                    negated,
                })
            }
            _ => None,
        };
        let drop = m.is_drop() && self.rng.chance(60);
        FinishMoveIR {
            from: (!m.is_drop() && self.rng.chance(60)).then(|| self.square(m.from)),
            to: self.square(m.to),
            drop,
            promote: m.promote && self.rng.chance(60),
            capture: capture.filter(|_| !drop),
        }
    }

    fn near(&mut self, ply: u32, spread: usize) -> u32 {
        (ply + self.rng.below(spread) as u32)
            .saturating_sub(spread as u32 / 2)
            .max(1)
    }

    fn constraints(&mut self, dense: usize) -> ConstraintSetIR {
        let ply = self.snap.ply;
        let mut set = ConstraintSetIR::default();
        if self.rng.chance(dense) {
            let min = self.near(ply, 12).saturating_sub(4);
            let max = self.near(ply, 12) + 6;
            set.ply = Some(PlyWindowIR {
                min: (min > 0 && self.rng.chance(60)).then_some(min),
                max: Some(max.max(min)),
            });
        }
        set.no_drop = self.rng.chance(dense * 2);
        if self.rng.chance(dense) {
            let initiator = self.rng.pick(&BishopInitiator::ALL);
            set.bishop_exchange = Some(BishopExchangeIR {
                initiator,
                recapture_within: self.rng.chance(70).then(|| 1 + self.rng.below(6) as u32),
                max_ply: self.rng.chance(40).then(|| self.near(ply, 30)),
            });
        }
        if self.rng.chance(dense) {
            set.igyoku = Some(self.rng.chance(50));
        }
        for _ in 0..2 {
            if self.rng.chance(dense * 2) {
                set.regions.push(self.region());
            }
        }
        if self.rng.chance(dense * 2) {
            set.hands.extend(self.hand());
        }
        if self.rng.chance(dense) {
            set.unmoved.push(self.unmoved());
        }
        if self.rng.chance(dense * 2) {
            set.paths.push(self.path());
        }
        if self.rng.chance(dense) {
            for _ in 0..1 + self.rng.below(2) {
                set.finish_moves.push(self.finish());
            }
        }
        set
    }
}

/// 1 定義で閉じる検査を通るものができるまで作り直す
fn random_formation(
    rng: &mut Rng,
    snapshots: &[Snapshot],
    kind: CatalogKind,
    serial: usize,
) -> FormationIR {
    loop {
        let snap = &snapshots[rng.below(snapshots.len())];
        let side = if rng.chance(75) {
            snap.last.color
        } else {
            snap.last.color ^ 1
        };
        let shared = Maker { rng, snap, side }.constraints(5);
        let count = if rng.chance(30) { 2 + rng.below(2) } else { 1 };
        let variants = (0..count)
            .map(|i| {
                // 変化ごとに別の局面から作ることもある
                let snap = if i > 0 && rng.chance(60) {
                    &snapshots[rng.below(snapshots.len())]
                } else {
                    snap
                };
                let mut maker = Maker { rng, snap, side };
                let cells = maker.cells();
                let mut groups = Vec::new();
                for id in 1..=2 {
                    if maker.rng.chance(15) {
                        let mut used = cells.clone();
                        for group in &groups {
                            let group: &GridOrGroupIR = group;
                            used.extend(group.squares.iter().map(|&square| BoardCellIR {
                                square,
                                matcher: CellMatcher::Empty,
                            }));
                        }
                        groups.extend(maker.group(id, &used));
                    }
                }
                let mut constraints = maker.constraints(12);
                if shared.igyoku.is_some() {
                    constraints.igyoku = None;
                }
                if shared.bishop_exchange.is_some() {
                    constraints.bishop_exchange = None;
                }
                VariantIR {
                    label: Some(format!("v{i}")),
                    constraints,
                    cells,
                    grid_or_groups: groups,
                }
            })
            .collect();
        let roles: Vec<FormationRole> = FormationRole::ALL
            .into_iter()
            .filter(|role| role.kind() == kind)
            .collect();
        let mut entry = EntryIR::Formation(Box::new(FormationIR {
            // 名前の順と id の順をずらす
            id: format!("{}-{serial}", rng.pick(&["a", "k", "z", "0"])),
            name: format!("{}{serial}", kind.as_str()),
            aliases: vec![format!("alias-{}{serial}", kind.as_str())],
            note: None,
            belongs_to: Vec::new(),
            role: rng.pick(&roles),
            refines: Vec::new(),
            requires: Vec::new(),
            excludes: Vec::new(),
            evaluate: if rng.chance(12) {
                Evaluate::GameEnd
            } else {
                Evaluate::OnMove
            },
            shared,
            variants,
        }));
        entry.normalize();
        let found = validate_entry(&entry, kind, None);
        let EntryIR::Formation(formation) = entry else {
            unreachable!()
        };
        if !found.iter().any(Diagnostic::is_error) {
            return *formation;
        }
    }
}

fn random_catalogs(rng: &mut Rng, snapshots: &[Snapshot]) -> Linked {
    let mut made: Vec<(CatalogKind, FormationIR)> = Vec::new();
    for serial in 0..16 + rng.below(16) {
        let kind = rng.pick(&[CatalogKind::Castle, CatalogKind::Strategy]);
        let mut formation = random_formation(rng, snapshots, kind, serial);
        // 先に作ったものだけを指すので、循環しない
        let name = |rng: &mut Rng, f: &FormationIR| {
            let names = [&f.name, &f.id, &f.aliases[0]];
            names[rng.below(3)].clone()
        };
        for _ in 0..rng.below(3) {
            if made.is_empty() {
                break;
            }
            let (kind, target) = &made[rng.below(made.len())];
            let reference = RefPredicateIR {
                side: rng.pick(&SideScope::ALL),
                kind: *kind,
                target: name(rng, target),
            };
            if rng.chance(70) {
                formation.requires.push(reference);
            } else {
                formation.excludes.push(reference);
            }
        }
        for _ in 0..rng.below(3) {
            let peers: Vec<&FormationIR> = made
                .iter()
                .filter(|(other, _)| *other == kind)
                .map(|(_, f)| f)
                .collect();
            if !peers.is_empty() {
                let target = peers[rng.below(peers.len())];
                formation.refines.push(name(rng, target));
            }
        }
        made.push((kind, formation));
    }
    // 依存の順とカタログの順をずらす
    for i in (1..made.len()).rev() {
        made.swap(i, rng.below(i + 1));
    }
    let mut catalogs = [CatalogKind::Castle, CatalogKind::Strategy].map(|kind| {
        let mut entries: Vec<EntryIR> = made
            .iter()
            .filter(|(other, _)| *other == kind)
            .map(|(_, f)| EntryIR::Formation(Box::new(f.clone())))
            .collect();
        // 分類の節が番号をずらしても構わないこと
        entries.insert(
            entries.len() / 2,
            EntryIR::Group(GroupIR {
                id: "group".to_string(),
                name: "group".to_string(),
                aliases: Vec::new(),
                belongs_to: Vec::new(),
                note: None,
            }),
        );
        CatalogIR { kind, entries }
    });
    // 前提が手数の窓に間に合わないもの (E016) と、終局時の代替の囲いを待つ終局時の囲い (E007)
    // は、前提を外す
    loop {
        let found = validate_linked(&catalogs[0], &catalogs[1], None);
        let broken: Vec<&str> = found
            .iter()
            .filter(|d| d.is_error())
            .map(|d| {
                assert!(matches!(d.code, Code::E007 | Code::E016), "{d}");
                d.definition.as_deref().unwrap()
            })
            .collect();
        if broken.is_empty() {
            break;
        }
        for entry in catalogs.iter_mut().flat_map(|c| &mut c.entries) {
            if let EntryIR::Formation(formation) = entry
                && broken.contains(&formation.name.as_str())
            {
                formation.requires.clear();
                formation.excludes.clear();
            }
        }
    }
    let [castles, strategies] = catalogs;
    Linked::new(castles, strategies)
}

/// 成立した変化が使っていた条件ごとの数。突き合わせが空回りしていないかを見る
#[derive(Debug, Default)]
struct Coverage {
    games: usize,
    events: usize,
    items: std::collections::BTreeMap<&'static str, usize>,
}

impl Coverage {
    fn add(&mut self, linked: &Linked, scan: &GameScan) {
        let naive = linked.naive();
        self.games += 1;
        for event in scan.castles.events.iter().chain(&scan.strategies.events) {
            self.events += 1;
            let formation = naive.formation(event.def_id as usize).unwrap();
            let variant = &formation.variants[usize::from(event.variant_index)];
            let sets = [&formation.shared, &variant.constraints];
            let any = |test: &dyn Fn(&ConstraintSetIR) -> bool| sets.iter().any(|set| test(set));
            for (name, used) in [
                ("requires", !formation.requires.is_empty()),
                ("excludes", !formation.excludes.is_empty()),
                ("game_end", formation.evaluate == Evaluate::GameEnd),
                ("fallback", formation.role.is_fallback()),
                ("later variant", event.variant_index > 0),
                ("cells", !variant.cells.is_empty()),
                ("or group", !variant.grid_or_groups.is_empty()),
                ("region", any(&|s| !s.regions.is_empty())),
                ("hand", any(&|s| !s.hands.is_empty())),
                ("unmoved", any(&|s| !s.unmoved.is_empty())),
                ("path", any(&|s| !s.paths.is_empty())),
                (
                    "long path",
                    any(&|s| s.paths.iter().any(|p| p.steps.len() > 2)),
                ),
                (
                    "promoted path",
                    any(&|s| s.paths.iter().any(|p| p.steps.iter().any(|s| s.promoted))),
                ),
                ("finish", any(&|s| !s.finish_moves.is_empty())),
                ("igyoku true", any(&|s| s.igyoku == Some(true))),
                ("igyoku false", any(&|s| s.igyoku == Some(false))),
                ("no_drop", any(&|s| s.no_drop)),
                ("ply", any(&|s| s.ply.is_some())),
                (
                    "exchange",
                    any(&|s| {
                        s.bishop_exchange
                            .is_some_and(|b| b.initiator != BishopInitiator::Never)
                    }),
                ),
                ("white", event.side == WHITE),
            ] {
                *self.items.entry(name).or_default() += usize::from(used);
            }
        }
    }

    fn assert_dense(&self) {
        assert!(self.events > self.games * 3, "{self:#?}");
        for (name, count) in &self.items {
            assert!(*count >= 10, "\"{name}\" barely established: {self:#?}");
        }
    }
}

/// 1 本で 60 組 x 5 局。両方の `mover_only` で突き合わせる
fn fuzz(seed: u64) {
    let mut rng = Rng(seed);
    let mut coverage = Coverage::default();
    for _ in 0..60 {
        let mut snapshots = Vec::new();
        let mut games = Vec::new();
        while games.len() < 5 || snapshots.is_empty() {
            games.push(random_game(&mut rng, 100, &mut snapshots));
        }
        let linked = random_catalogs(&mut rng, &snapshots);
        for game in &games {
            for mover_only in [true, false] {
                let scan = linked.scan_from(&game.initial, &game.usis, mover_only);
                coverage.add(&linked, &scan);
            }
        }
    }
    assert!(coverage.games >= 600);
    coverage.assert_dense();
}

macro_rules! fuzz_tests {
    ($($name:ident: $seed:expr),+ $(,)?) => {
        $(#[test]
        fn $name() {
            fuzz($seed);
        })+
    };
}

// 種ごとに 300 局以上。分けておけば試験のスレッドに散る
fuzz_tests! {
    fuzz_1: 0x9e37_79b9_7f4a_7c15,
    fuzz_2: 0x1234_5678_9abc_def1,
    fuzz_3: 0xdead_beef_cafe_f00d,
    fuzz_4: 0x0f0f_1e1e_2d2d_3c3c,
    fuzz_5: 0x7777_0001_0002_0003,
    fuzz_6: 0x5555_aaaa_1111_2222,
    fuzz_7: 0xc0ff_ee00_1357_2468,
    fuzz_8: 0x3141_5926_5358_9793,
}

/// 進み具合の答え合わせ。揃っているかも、あと 1 手かも、素朴な照らし方で実際に
/// 全部の合法手を指して確かめる
pub fn check_progress(
    linked: &Linked,
    game: &Game,
    ply: usize,
    side: u8,
    mover_only: bool,
) -> (usize, usize) {
    let options = ScanOptions { mover_only };
    let reports = linked
        .engine
        .inspect_progress_from(&game.initial, &game.usis, ply as u16, side, &[], options)
        .unwrap();
    let naive: Naive<'_> = linked.naive();
    let mut now = naive.start(&game.initial);
    now.play_all(&game.usis, mover_only, ply);
    let mut before = now.clone();
    if before.position().turn != side {
        before.pass();
    }
    let futures: Vec<_> = legal_moves(before.position())
        .into_iter()
        .map(|m| {
            let mut after = before.clone();
            after.play(m);
            after.evaluate(mover_only);
            after
        })
        .collect();
    let (mut matched, mut away) = (0, 0);
    for report in &reports {
        let def = report.def_id as usize;
        let index = usize::from(report.variant_index);
        let formation = naive.formation(def).unwrap();
        let holds = |session: &super::super::naive_ref::Session<'_>| {
            session.gates_open(def, side) && session.variant_holds(formation, index, side)
        };
        let context = || {
            format!(
                "{} #{index} at {ply} for {side}: {report:?}",
                formation.name
            )
        };
        assert_eq!(report.missing.is_empty(), holds(&now), "{}", context());
        assert_eq!(
            usize::from(report.total_count - report.matched_count),
            report.missing.len(),
            "{}",
            context()
        );
        let reachable =
            !holds(&now) && formation.evaluate == Evaluate::OnMove && futures.iter().any(holds);
        assert_eq!(report.one_away, reachable, "{}", context());
        matched += usize::from(report.missing.is_empty());
        away += usize::from(report.one_away);
    }
    (matched, away)
}

fn fuzz_progress(seed: u64) {
    let mut rng = Rng(seed);
    let (mut matched, mut away) = (0, 0);
    for _ in 0..25 {
        let mut snapshots = Vec::new();
        let mut games = Vec::new();
        while games.len() < 3 || snapshots.is_empty() {
            games.push(random_game(&mut rng, 50, &mut snapshots));
        }
        let linked = random_catalogs(&mut rng, &snapshots);
        for game in &games {
            let hirate =
                linked
                    .engine
                    .scan_game_from(&game.initial, &game.usis, ScanOptions::default());
            let ply = rng.below(usize::from(hirate.legal_plies) + 1);
            let side = rng.pick(&[BLACK, WHITE]);
            let mover_only = rng.chance(70);
            let (a, b) = check_progress(&linked, game, ply, side, mover_only);
            matched += a;
            away += b;
        }
    }
    assert!(matched > 50 && away > 50, "{matched} matched, {away} away");
}

#[test]
fn fuzz_progress_1() {
    fuzz_progress(0xabcd_ef01_2345_6789);
}

#[test]
fn fuzz_progress_2() {
    fuzz_progress(0x2468_1357_9753_8642);
}

#[test]
fn fuzz_progress_3() {
    fuzz_progress(0x1111_2222_3333_4445);
}

#[test]
fn fuzz_progress_4() {
    fuzz_progress(0x8080_7070_6060_5051);
}
