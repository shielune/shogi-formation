//! IR を唯一の正規の本文にする (docs/dsl-v2.md §4.2)。
//!
//! 正規形の IR について `parse(format(ir)) == ir`、正規の本文について
//! `format(parse(text)) == text` が成り立つ。本文に書けない IR は、黙って崩さずに断る。

use std::fmt::Write;

use super::ir::{
    BishopExchangeIR, CaptureIR, CatalogIR, CatalogKind, CellMatcher, ConstraintSetIR, EntryIR,
    Evaluate, FinishMoveIR, FormationIR, PathIR, PieceCode, PieceOwner, PieceSet, PlyWindowIR,
    RefPredicateIR, RegionIR, SideScope, SquareIR, VariantIR,
};
use super::parser_values::is_slug;

/// 本文に書けない IR。検証器を通った IR では起きない
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatError(pub String);

impl std::fmt::Display for FormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cannot be written as DSL v2: {}", self.0)
    }
}

impl std::error::Error for FormatError {}

fn fail<T>(message: impl Into<String>) -> Result<T, FormatError> {
    Err(FormatError(message.into()))
}

/// カタログのファイル
pub fn format_v2_catalog(catalog: &CatalogIR) -> Result<String, FormatError> {
    format_v2_catalog_with_comments(catalog, &[])
}

/// 先頭にコメント (`#` か `//` で始まる行か空行) を付けたカタログのファイル
pub fn format_v2_catalog_with_comments(
    catalog: &CatalogIR,
    comments: &[String],
) -> Result<String, FormatError> {
    if catalog.entries.is_empty() {
        return fail("a catalog needs at least one entry");
    }
    let mut out = String::new();
    for comment in comments {
        let is_comment = comment.starts_with('#') || comment.starts_with("//");
        if !(comment.is_empty() || is_comment && is_one_line(comment)) {
            return fail(format!("\"{comment}\" is not a comment line"));
        }
        out.push_str(comment);
        out.push('\n');
    }
    if !comments.is_empty() {
        out.push('\n');
    }
    let _ = writeln!(out, "version: 2\nkind: {}", catalog.kind.as_str());
    for entry in &catalog.entries {
        out.push('\n');
        out.push_str(&format_v2_entry(entry, catalog.kind)?);
    }
    Ok(out)
}

/// 1 定義だけの本文 (D1 の `dsl`)。先頭に `version: 2` が付く
pub fn format_v2_single(entry: &EntryIR, kind: CatalogKind) -> Result<String, FormatError> {
    Ok(format!("version: 2\n{}", format_v2_entry(entry, kind)?))
}

/// `=== name:` から始まる 1 定義
pub fn format_v2_entry(entry: &EntryIR, kind: CatalogKind) -> Result<String, FormatError> {
    let mut entry = entry.clone();
    entry.normalize();
    let mut out = Writer::default();
    let name = entry.name();
    check_name(name)?;
    out.text.push_str("=== ");
    out.header("name", name);
    if entry.id() != name {
        if !is_slug(entry.id()) {
            return fail(format!("id \"{}\" is not a slug", entry.id()));
        }
        out.header("id", entry.id());
    }
    let formation = entry.formation();
    match formation {
        None => out.header("group", "true"),
        Some(formation) if formation.role.kind() != kind => {
            return fail(format!(
                "role \"{}\" does not belong to a {} catalog",
                formation.role.as_str(),
                kind.as_str()
            ));
        }
        Some(formation) if formation.role != kind.default_role() => {
            out.header("role", formation.role.as_str());
        }
        Some(_) => {}
    }
    out.names("aliases", entry.aliases())?;
    out.names("belongs_to", entry.belongs_to())?;
    if let Some(formation) = formation {
        out.names("refines", &formation.refines)?;
        out.refs("requires", &formation.requires, kind)?;
        out.refs("excludes", &formation.excludes, kind)?;
        if formation.evaluate != Evaluate::OnMove {
            out.header("evaluate", formation.evaluate.as_str());
        }
        out.constraints(&formation.shared)?;
    }
    if let Some(note) = entry.note() {
        if !is_one_line(note) || note.trim() != note {
            return fail("a note must be one trimmed line");
        }
        out.header("note", note);
    }
    if let Some(formation) = formation {
        out.variants(formation)?;
    }
    Ok(out.text)
}

fn is_one_line(text: &str) -> bool {
    !text.contains(['\n', '\r'])
}

/// 名前と別名と変化の名札に使える文字列か
fn check_name(name: &str) -> Result<(), FormatError> {
    if name.is_empty() || name.trim() != name || !is_one_line(name) {
        return fail(format!("name {name:?} must be one trimmed, non-empty line"));
    }
    if name.contains(['#', ',']) || name.contains("//") {
        return fail(format!("name \"{name}\" contains \"#\", \"//\" or \",\""));
    }
    Ok(())
}

#[derive(Default)]
struct Writer {
    text: String,
}

impl Writer {
    fn header(&mut self, key: &str, value: impl std::fmt::Display) {
        let _ = writeln!(self.text, "{key}: {value}");
    }

    fn list(&mut self, key: &str, items: &[String], separator: &str) {
        if !items.is_empty() {
            self.header(key, items.join(separator));
        }
    }

    fn names(&mut self, key: &str, names: &[String]) -> Result<(), FormatError> {
        for name in names {
            check_name(name)?;
        }
        self.list(key, names, ", ");
        Ok(())
    }

    fn refs(
        &mut self,
        key: &str,
        refs: &[RefPredicateIR],
        kind: CatalogKind,
    ) -> Result<(), FormatError> {
        let items = refs
            .iter()
            .map(|reference| {
                check_name(&reference.target)?;
                Ok(reference_text(reference, kind))
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.list(key, &items, ", ");
        Ok(())
    }

    fn constraints(&mut self, set: &ConstraintSetIR) -> Result<(), FormatError> {
        if let Some(ply) = set.ply {
            self.header("ply", ply_text(ply)?);
        }
        if set.no_drop {
            self.header("no_drop", "true");
        }
        if let Some(bishop) = set.bishop_exchange {
            self.header("bishop_exchange", bishop_text(bishop)?);
        }
        if let Some(igyoku) = set.igyoku {
            self.header("igyoku", igyoku);
        }
        for region in &set.regions {
            self.header("where", region_text(region)?);
        }
        let hands: Vec<String> = set
            .hands
            .iter()
            .map(|hand| {
                let piece = piece_text(hand.owner, hand.piece);
                match hand.min_count {
                    1 => piece,
                    count => format!("{piece}*{count}"),
                }
            })
            .collect();
        self.list("hand", &hands, " ");
        for unmoved in &set.unmoved {
            let piece = piece_text(unmoved.owner, unmoved.piece);
            self.header("unmoved", format_args!("{piece} {}", unmoved.square));
        }
        for path in &set.paths {
            self.header("path", path_text(path)?);
        }
        let finish = set
            .finish_moves
            .iter()
            .map(finish_text)
            .collect::<Result<Vec<_>, _>>()?;
        self.list("finish", &finish, ", ");
        Ok(())
    }

    fn variants(&mut self, formation: &FormationIR) -> Result<(), FormatError> {
        match formation.variants.as_slice() {
            [] => fail("a formation needs at least one variant"),
            [only] => {
                if only.label.is_some() || !only.constraints.is_empty() {
                    return fail("the only variant conflicts with the shared constraints");
                }
                if only.has_grid() {
                    self.text.push('\n');
                    self.grid(only)?;
                }
                Ok(())
            }
            variants => {
                for variant in variants {
                    let Some(label) = &variant.label else {
                        return fail("every one of several variants needs a label");
                    };
                    check_name(label)?;
                    self.text.push_str("\n--- ");
                    self.header("variant", label);
                    self.constraints(&variant.constraints)?;
                    if variant.has_grid() {
                        self.grid(variant)?;
                    }
                }
                Ok(())
            }
        }
    }

    fn grid(&mut self, variant: &VariantIR) -> Result<(), FormatError> {
        let mut tokens: [Option<String>; 81] = std::array::from_fn(|_| None);
        let mut put = |square: SquareIR, token: String| match tokens[square.index()].replace(token)
        {
            Some(_) => fail(format!("square {square} is constrained twice in one grid")),
            None => Ok(()),
        };
        for cell in &variant.cells {
            put(cell.square, matcher_text(cell.matcher)?)?;
        }
        for (i, group) in variant.grid_or_groups.iter().enumerate() {
            let known = &variant.grid_or_groups[..i];
            if known.iter().any(|other| other.group_id == group.group_id) {
                return fail(format!("OR group ?{} appears twice", group.group_id));
            }
            if !(1..=9).contains(&group.group_id) || group.squares.is_empty() {
                return fail("an OR group needs an id in 1..9 and at least one square");
            }
            let matcher = match group.pieces {
                None => CellMatcher::AnyPiece { owner: group.owner },
                Some(pieces) => CellMatcher::Pieces {
                    owner: group.owner,
                    pieces,
                    negated: false,
                },
            };
            let token = format!("?{}:{}", group.group_id, matcher_text(matcher)?);
            for square in &group.squares {
                put(*square, token.clone())?;
            }
        }
        for row in tokens.chunks(9) {
            let row: Vec<&str> = row
                .iter()
                .map(|token| token.as_deref().unwrap_or("."))
                .collect();
            let _ = writeln!(self.text, "{}", row.join(" "));
        }
        Ok(())
    }
}

/// 既定の陣営と種別は省く。名前の頭が印と紛れるときだけ、省かずに書いて区切る
fn reference_text(reference: &RefPredicateIR, kind: CatalogKind) -> String {
    let target = &reference.target;
    let looks_namespaced = [CatalogKind::Castle, CatalogKind::Strategy]
        .iter()
        .any(|kind| target.starts_with(&format!("{}:", kind.as_str())));
    let mut text = target.clone();
    if reference.kind != kind || looks_namespaced {
        text = format!("{}:{text}", reference.kind.as_str());
    }
    let looks_scoped = SideScope::ALL
        .iter()
        .any(|side| text.starts_with(&format!("{}.", side.as_str())));
    if reference.side != SideScope::Own || looks_scoped {
        text = format!("{}.{text}", reference.side.as_str());
    }
    text
}

fn ply_text(ply: PlyWindowIR) -> Result<String, FormatError> {
    Ok(match (ply.min, ply.max) {
        (Some(min), Some(max)) if min == max => min.to_string(),
        (Some(min), Some(max)) => format!("min {min}, max {max}"),
        (Some(min), None) => format!("min {min}"),
        (None, Some(max)) => format!("max {max}"),
        (None, None) => return fail("a ply window needs a bound"),
    })
}

fn bishop_text(bishop: BishopExchangeIR) -> Result<String, FormatError> {
    if bishop.recapture_within == Some(0) || bishop.max_ply == Some(0) {
        return fail("bishop_exchange limits must be at least 1");
    }
    let mut text = bishop.initiator.as_str().to_string();
    if bishop.recapture_within != bishop.initiator.default_recapture_within() {
        match bishop.recapture_within {
            Some(plies) => _ = write!(text, ", recapture_within {plies}"),
            None => text.push_str(", recapture_within any"),
        }
    }
    if let Some(max) = bishop.max_ply {
        let _ = write!(text, ", max_ply {max}");
    }
    Ok(text)
}

fn piece_text(owner: PieceOwner, piece: PieceCode) -> String {
    match owner {
        PieceOwner::Own => piece.as_str().to_string(),
        PieceOwner::Opponent => piece.as_str().to_ascii_lowercase(),
    }
}

/// 1 種なら駒だけ、2 種以上か打ち消しなら括弧。盤面では空白が升の区切りなので詰め、
/// ヘッダでは成駒の前に空白を入れる (`[R +R]`)
fn set_text(
    owner: PieceOwner,
    pieces: PieceSet,
    negated: bool,
    in_grid: bool,
) -> Result<String, FormatError> {
    if pieces.is_empty() {
        return fail("empty piece set");
    }
    let mut text = String::new();
    for piece in pieces.iter() {
        if piece.is_promoted() && !in_grid && !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&piece_text(owner, piece));
    }
    Ok(match (negated, pieces.len()) {
        (true, _) => format!("[!{text}]"),
        (false, 1) => text,
        (false, _) => format!("[{text}]"),
    })
}

fn matcher_text(matcher: CellMatcher) -> Result<String, FormatError> {
    Ok(match matcher {
        CellMatcher::Empty => "_".to_string(),
        CellMatcher::AnyPiece {
            owner: PieceOwner::Own,
        } => "*".to_string(),
        CellMatcher::AnyPiece {
            owner: PieceOwner::Opponent,
        } => "~".to_string(),
        CellMatcher::Pieces {
            owner,
            pieces,
            negated,
        } => set_text(owner, pieces, negated, true)?,
    })
}

fn region_text(region: &RegionIR) -> Result<String, FormatError> {
    let valid = |(lo, hi): (u8, u8)| (1..=9).contains(&lo) && lo <= hi && hi <= 9;
    if !valid(region.files) || !valid(region.ranks) {
        return fail("a region range must be lo..hi within 1..9");
    }
    let spec = set_text(region.owner, region.pieces, false, false)?;
    let range = |name: &str, (lo, hi): (u8, u8)| {
        if lo == hi {
            format!("{name} {lo}")
        } else {
            format!("{name}s {lo}..{hi}")
        }
    };
    let area = match (region.files, region.ranks) {
        ((1, 9), (1, 9)) => "board".to_string(),
        (files, (1, 9)) => range("file", files),
        ((1, 9), ranks) => range("rank", ranks),
        // 文法は `file 2, rank 8` を持たないので、1 升だけは `ranks 8..8` と書く
        (files, (lo, hi)) if files.0 == files.1 => format!("file {}, ranks {lo}..{hi}", files.0),
        (files, ranks) => format!("{}, {}", range("file", files), range("rank", ranks)),
    };
    Ok(format!("{spec} in {area}"))
}

fn path_text(path: &PathIR) -> Result<String, FormatError> {
    if path.steps.is_empty() {
        return fail("a path needs at least one step");
    }
    let steps: Vec<String> = path
        .steps
        .iter()
        .map(|step| format!("{}{}", step.square, if step.promoted { "+" } else { "" }))
        .collect();
    let spec = set_text(path.owner, path.pieces, false, false)?;
    Ok(format!("{spec} {}", steps.join(" -> ")))
}

fn finish_text(finish: &FinishMoveIR) -> Result<String, FormatError> {
    if finish.drop {
        if finish.from.is_some() || finish.promote || finish.capture.is_some() {
            return fail("a dropped finish move takes no origin, promotion or capture");
        }
        return Ok(format!("{} drop", finish.to));
    }
    let mut text = match finish.from {
        Some(from) => format!("{from} > {}", finish.to),
        None => finish.to.to_string(),
    };
    if finish.promote {
        text.push_str(" +");
    }
    match finish.capture {
        None => {}
        Some(CaptureIR::Any) => text.push_str(" x *"),
        Some(CaptureIR::None) => text.push_str(" x _"),
        Some(CaptureIR::Pieces { pieces, negated }) => {
            text.push_str(" x ");
            text.push_str(&set_text(PieceOwner::Own, pieces, negated, false)?);
        }
    }
    Ok(text)
}
