//! 盤面に関わる検査 (E001 E002 E003 E009 E013 E014 E015 W004)。

use std::collections::BTreeMap;

use super::cells::compatible;
use super::diagnostic::{Code, Field};
use super::ir::{
    CellMatcher, ConstraintSetIR, FinishMoveIR, FormationIR, HandIR, PieceCode, PieceOwner,
    PieceSet, RegionIR, SquareIR, UnmovedIR, VariantIR,
};
use super::validate::{Report, effective, scopes};

impl HandIR {
    /// 持駒になる駒か
    pub(super) const fn is_holdable(&self) -> bool {
        !self.piece.is_promoted() && !matches!(self.piece, PieceCode::King)
    }
}

pub(super) fn check_boards(formation: &FormationIR, report: &mut Report<'_>) {
    for (variant, set) in scopes(formation) {
        check_dead_ends(variant, set, report);
        for (i, region) in set.regions.iter().enumerate() {
            // 共通の領域が要らないと言えるのは、どの変化の盤面からも従うとき
            let shadowed = match variant {
                Some(variant) => implies(&formation.variants[variant], region),
                None => formation.variants.iter().all(|v| implies(v, region)),
            };
            if shadowed {
                let message = "a piece on the grid already implies this region".to_string();
                report.add(Code::W004, variant, Field::Where, i, message);
            }
        }
    }
    let effective: Vec<ConstraintSetIR> = (0..formation.variants.len())
        .map(|i| effective(formation, i))
        .collect();
    for (i, variant) in formation.variants.iter().enumerate() {
        check_groups(i, variant, report);
        let demands = Demands::new(i, variant, &effective[i], report);
        demands.check_supply(i, &effective[i], report);
        demands.check_two_pawns(i, report);
    }
    check_finish(formation, &effective, report);
}

fn implies(variant: &VariantIR, region: &RegionIR) -> bool {
    variant.cells.iter().any(|cell| match cell.matcher {
        CellMatcher::Pieces {
            owner,
            pieces,
            negated: false,
        } => {
            owner == region.owner && pieces.is_subset(region.pieces) && region.contains(cell.square)
        }
        _ => false,
    })
}

/// その段に居られない駒か (行き所が無い)
fn is_dead_end(owner: PieceOwner, piece: PieceCode, rank: u8) -> bool {
    let from_top = match owner {
        PieceOwner::Own => rank,
        PieceOwner::Opponent => 10 - rank,
    };
    match piece {
        PieceCode::Pawn | PieceCode::Lance => from_top == 1,
        PieceCode::Knight => from_top <= 2,
        _ => false,
    }
}

/// 求める駒のどれも、どの段にも居られないか
fn is_dead(owner: PieceOwner, pieces: PieceSet, ranks: impl Iterator<Item = u8> + Clone) -> bool {
    pieces
        .iter()
        .all(|piece| ranks.clone().all(|rank| is_dead_end(owner, piece, rank)))
}

const DEAD_END: &str = "has no legal move from there and can never stand there";

fn check_dead_ends(variant: Option<usize>, set: &ConstraintSetIR, report: &mut Report<'_>) {
    for (i, region) in set.regions.iter().enumerate() {
        if is_dead(region.owner, region.pieces, region.ranks.0..=region.ranks.1) {
            let message = format!("the required piece {DEAD_END}");
            report.add(Code::E003, variant, Field::Where, i, message);
        }
    }
    for (i, unmoved) in set.unmoved.iter().enumerate() {
        if is_dead_end(unmoved.owner, unmoved.piece, unmoved.square.rank()) {
            let message = format!("\"{}\" {DEAD_END}", unmoved.piece.as_str());
            report.add(Code::E003, variant, Field::Unmoved, i, message);
        }
    }
}

fn row_of(square: SquareIR) -> usize {
    usize::from(square.rank()) - 1
}

fn check_groups(i: usize, variant: &VariantIR, report: &mut Report<'_>) {
    for cell in &variant.cells {
        if let CellMatcher::Pieces {
            owner,
            pieces,
            negated: false,
        } = cell.matcher
            && is_dead(owner, pieces, std::iter::once(cell.square.rank()))
        {
            let message = format!("the piece required on {} {DEAD_END}", cell.square);
            report.add(
                Code::E003,
                Some(i),
                Field::Grid,
                row_of(cell.square),
                message,
            );
        }
    }
    for (at, group) in variant.grid_or_groups.iter().enumerate() {
        let id = group.group_id;
        let Some(&first) = group.squares.first() else {
            continue;
        };
        let row = row_of(first);
        if variant.grid_or_groups[..at]
            .iter()
            .any(|other| other.group_id == id)
        {
            let message = format!("OR group ?{id} is used with different pieces");
            report.add(Code::E013, Some(i), Field::Grid, row, message);
        }
        if group.squares.len() == 1 {
            let message =
                format!("OR group ?{id} has only one square ({first}): write the piece directly");
            report.add(Code::E014, Some(i), Field::Grid, row, message);
        }
        if let Some(pieces) = group.pieces
            && is_dead(
                group.owner,
                pieces,
                group.squares.iter().map(|sq| sq.rank()),
            )
        {
            let message = format!("the piece of OR group ?{id} {DEAD_END}");
            report.add(Code::E003, Some(i), Field::Grid, row, message);
        }
    }
}

/// 1 つの変化が、升ごとに必ず求める駒
struct Demands(BTreeMap<usize, (SquareIR, PieceOwner, PieceSet)>);

/// 駒の供給の単位。玉だけは陣営ごとに 1 枚なので分ける
const OPPONENT_KING: u16 = 1 << 8;

fn supply_bit(owner: PieceOwner, piece: PieceCode) -> u16 {
    match (owner, piece) {
        (PieceOwner::Opponent, PieceCode::King) => OPPONENT_KING,
        _ => 1 << piece.base() as u8,
    }
}

impl Demands {
    /// 盤面と `unmoved:` を合わせる。両立しない `unmoved:` は E015
    fn new(
        i: usize,
        variant: &VariantIR,
        set: &ConstraintSetIR,
        report: &mut Report<'_>,
    ) -> Demands {
        let mut demands = BTreeMap::new();
        for cell in &variant.cells {
            if let CellMatcher::Pieces {
                owner,
                pieces,
                negated: false,
            } = cell.matcher
            {
                demands.insert(cell.square.index(), (cell.square, owner, pieces));
            }
        }
        for (at, unmoved) in set.unmoved.iter().enumerate() {
            let UnmovedIR {
                owner,
                piece,
                square,
            } = *unmoved;
            let pieces = PieceSet::only(piece);
            let wanted = CellMatcher::Pieces {
                owner,
                pieces,
                negated: false,
            };
            let on_grid = variant.cells.iter().find(|cell| cell.square == square);
            let earlier = set.unmoved[..at].iter().any(|other| {
                other.square == square && (other.owner, other.piece) != (owner, piece)
            });
            if earlier || on_grid.is_some_and(|cell| !compatible(cell.matcher, wanted)) {
                let message = format!(
                    "unmoved \"{}\" on {square} contradicts another condition on that square",
                    piece.as_str()
                );
                report.add(Code::E015, Some(i), Field::Unmoved, at, message);
                continue;
            }
            demands.insert(square.index(), (square, owner, pieces));
        }
        Demands(demands)
    }

    /// 駒の種類のどの組についても、その組だけで満たす要求の数が枚数を超えないか (E001)
    fn check_supply(&self, i: usize, set: &ConstraintSetIR, report: &mut Report<'_>) {
        let mut needs: BTreeMap<u16, u32> = BTreeMap::new();
        for (_, owner, pieces) in self.0.values() {
            let mask = pieces
                .iter()
                .fold(0, |mask, piece| mask | supply_bit(*owner, piece));
            *needs.entry(mask).or_default() += 1;
        }
        // `hand:` は「何枚以上」なので、同じ駒を 2 度書いても多いほうだけを数える
        let mut hands: BTreeMap<(PieceOwner, PieceCode), u32> = BTreeMap::new();
        for hand in &set.hands {
            // それだけで枚数を超えるものは E005 が言う
            if hand.is_holdable() && hand.min_count <= hand.piece.supply() {
                let count = hands.entry((hand.owner, hand.piece)).or_default();
                *count = (*count).max(hand.min_count);
            }
        }
        for ((owner, piece), count) in hands {
            *needs.entry(supply_bit(owner, piece)).or_default() += count;
        }

        let mut masks: Vec<u16> = needs.keys().copied().collect();
        masks.sort_by_key(|mask| mask.count_ones());
        let mut failed: Vec<u16> = Vec::new();
        for mask in masks {
            if failed.iter().any(|known| known & !mask == 0) {
                continue;
            }
            let need: u32 = needs
                .iter()
                .filter(|(other, _)| *other & !mask == 0)
                .map(|(_, count)| count)
                .sum();
            let kinds: Vec<PieceCode> = PieceCode::ALL
                .into_iter()
                .filter(|piece| {
                    let own = supply_bit(PieceOwner::Own, *piece) & mask != 0;
                    let king = *piece == PieceCode::King && mask & OPPONENT_KING != 0;
                    !piece.is_promoted() && (own || king)
                })
                .collect();
            let have: u32 = PieceCode::ALL
                .into_iter()
                .filter(|piece| !piece.is_promoted() && mask & (1 << *piece as u8) != 0)
                .map(PieceCode::supply)
                .sum::<u32>()
                + u32::from(mask & OPPONENT_KING != 0);
            if need > have {
                failed.push(mask);
                let names: Vec<&str> = kinds.iter().map(|piece| piece.as_str()).collect();
                let message = format!(
                    "requires {need} of \"{}\" at once, but only {have} exist",
                    names.join("/")
                );
                let row = self
                    .0
                    .values()
                    .find(|(_, owner, pieces)| {
                        pieces
                            .iter()
                            .all(|piece| supply_bit(*owner, piece) & !mask == 0)
                    })
                    .map_or(0, |(square, ..)| row_of(*square));
                report.add(Code::E001, Some(i), Field::Grid, row, message);
            }
        }
    }

    /// 二歩 (E002)
    fn check_two_pawns(&self, i: usize, report: &mut Report<'_>) {
        let mut files: BTreeMap<(PieceOwner, u8), Vec<SquareIR>> = BTreeMap::new();
        for (square, owner, pieces) in self.0.values() {
            if *pieces == PieceSet::only(PieceCode::Pawn) {
                let key = (*owner, square.file());
                files.entry(key).or_default().push(*square);
            }
        }
        for ((owner, file), squares) in files {
            if let [_, second, ..] = squares.as_slice() {
                let message = format!(
                    "{} unpromoted pawns of {} on file {file}",
                    squares.len(),
                    owner.as_str()
                );
                report.add(Code::E002, Some(i), Field::Grid, row_of(*second), message);
            }
        }
    }
}

/// 最終手と盤面の矛盾 (E009)。
///
/// `finish:` は「どれか」なので、1 手ごとには、その手が掛かる変化のすべてで矛盾するときに
/// 言う。加えて、手が全部つぶれて成立しようの無い変化も言う。
fn check_finish(formation: &FormationIR, sets: &[ConstraintSetIR], report: &mut Report<'_>) {
    let clash =
        |finish: &FinishMoveIR, i: usize| finish_clash(finish, &formation.variants[i], &sets[i]);
    let mut dead = Vec::new();
    for (scope, set) in scopes(formation) {
        let variants = scope.map_or(0..sets.len(), |i| i..i + 1);
        for (at, finish) in set.finish_moves.iter().enumerate() {
            let clashes: Option<Vec<String>> = variants.clone().map(|i| clash(finish, i)).collect();
            if let Some(reason) = clashes.and_then(|reasons| reasons.into_iter().next()) {
                dead.push(*finish);
                report.add(Code::E009, scope, Field::Finish, at, reason);
            }
        }
    }
    for (i, set) in sets.iter().enumerate() {
        let hopeless = !set.finish_moves.is_empty()
            && set
                .finish_moves
                .iter()
                .all(|finish| clash(finish, i).is_some());
        // 手ごとに言い終えたものは繰り返さない
        if hopeless && set.finish_moves.iter().any(|finish| !dead.contains(finish)) {
            let message = "every finish move contradicts this variant".to_string();
            report.add(Code::E009, Some(i), Field::Finish, 0, message);
        }
    }
}

/// その手を指した直後に、変化の盤面が成り立ちえない理由
fn finish_clash(
    finish: &FinishMoveIR,
    variant: &VariantIR,
    set: &ConstraintSetIR,
) -> Option<String> {
    let to = finish.to;
    if finish.drop && (finish.from.is_some() || finish.promote || finish.capture.is_some()) {
        return Some(format!(
            "a drop on {to} takes no origin, promotion or capture"
        ));
    }
    if finish.from == Some(to) {
        return Some(format!("finish starts and ends on {to}"));
    }
    if let Some(touched) = set
        .unmoved
        .iter()
        .find(|unmoved| unmoved.square == to || Some(unmoved.square) == finish.from)
    {
        return Some(format!(
            "finish touches {}, which must stay unmoved",
            touched.square
        ));
    }
    let at = |square: SquareIR| {
        variant
            .cells
            .iter()
            .find(|cell| cell.square == square)
            .map(|cell| cell.matcher)
    };
    // 動いた後の移動元は必ず空く
    if let Some(from) = finish.from
        && at(from).is_some_and(|matcher| !compatible(matcher, CellMatcher::Empty))
    {
        return Some(format!(
            "finish leaves {from} empty, but the grid requires a piece there"
        ));
    }
    let matcher = at(to)?;
    let own_piece = match matcher {
        CellMatcher::Empty => false,
        CellMatcher::AnyPiece { owner } => owner == PieceOwner::Own,
        CellMatcher::Pieces { owner, negated, .. } => negated || owner == PieceOwner::Own,
    };
    if !own_piece {
        return Some(format!(
            "finish puts an own piece on {to}, but the grid requires otherwise"
        ));
    }
    if let CellMatcher::Pieces {
        owner: PieceOwner::Own,
        pieces,
        negated: false,
    } = matcher
    {
        if finish.promote && !pieces.iter().any(PieceCode::is_promoted) {
            return Some(format!(
                "finish promotes on {to}, but the grid requires an unpromoted piece"
            ));
        }
        if finish.drop && pieces.iter().all(PieceCode::is_promoted) {
            return Some(format!(
                "a piece dropped on {to} is unpromoted, but the grid requires a promoted one"
            ));
        }
    }
    let required = !matches!(matcher, CellMatcher::Pieces { negated: true, .. });
    if finish.drop && set.no_drop && required {
        return Some(format!(
            "finish drops the piece required on {to}, but \"no_drop: true\" forbids it"
        ));
    }
    None
}
