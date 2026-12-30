//! v2 のヘッダの値の解析 (docs/dsl-v2.md §3.5)。

use super::cells::{parse_brackets, parse_piece, parse_piece_spec};
use super::diagnostic::{Code, Diagnostic};
use super::ir::{
    BishopExchangeIR, BishopInitiator, CaptureIR, CatalogKind, FinishMoveIR, HandIR, PathIR,
    PathStepIR, PieceSet, PlyWindowIR, RefPredicateIR, RegionIR, SideScope, SquareIR, UnmovedIR,
};
use super::source::Text;

type Parsed<T> = Result<T, Diagnostic>;

pub(super) fn parse_bool(value: Text<'_>) -> Parsed<bool> {
    match value.text {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(value.syntax(format!("expected \"true\" or \"false\", got \"{other}\""))),
    }
}

/// `a, b`。空の項目は断る
pub(super) fn parse_names(value: Text<'_>) -> Parsed<Vec<Text<'_>>> {
    let names = value.split(",");
    match names.iter().find(|name| name.is_empty()) {
        Some(_) => Err(value.syntax("empty name in the list")),
        None => Ok(names),
    }
}

/// `[a-z0-9][a-z0-9_-]*`
pub(super) fn is_slug(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && text
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}

/// `opponent.castle:居飛車穴熊`
pub(super) fn parse_ref(value: Text<'_>, catalog: CatalogKind) -> Parsed<RefPredicateIR> {
    let mut rest = value;
    let mut side = SideScope::Own;
    for scope in SideScope::ALL {
        if let Some(after) = value
            .strip_prefix(scope.as_str())
            .and_then(|after| after.strip_prefix("."))
        {
            (side, rest) = (scope, after.trim());
        }
    }
    let mut kind = catalog;
    for namespace in [CatalogKind::Castle, CatalogKind::Strategy] {
        if let Some(after) = rest
            .strip_prefix(namespace.as_str())
            .and_then(|after| after.strip_prefix(":"))
        {
            (kind, rest) = (namespace, after.trim());
            break;
        }
    }
    if rest.is_empty() {
        return Err(value.syntax(format!("missing name in \"{}\"", value.text)));
    }
    Ok(RefPredicateIR {
        side,
        kind,
        target: rest.text.to_string(),
    })
}

/// `12` / `min 3` / `max 10` / `min 5, max 10`
pub(super) fn parse_ply(value: Text<'_>) -> Parsed<PlyWindowIR> {
    let error = || {
        value.syntax(format!(
            "expected \"N\", \"min N\", \"max N\" or \"min A, max B\", got \"{}\"",
            value.text
        ))
    };
    if let Some(exact) = value.number() {
        return Ok(PlyWindowIR {
            min: Some(exact),
            max: Some(exact),
        });
    }
    let mut window = PlyWindowIR {
        min: None,
        max: None,
    };
    for part in value.split(",") {
        let (slot, number) = match part.words().as_slice() {
            [key, number] if key.text == "min" => (&mut window.min, *number),
            [key, number] if key.text == "max" => (&mut window.max, *number),
            _ => return Err(error()),
        };
        if slot.is_some() {
            return Err(error());
        }
        *slot = Some(number.number().ok_or_else(error)?);
    }
    Ok(window)
}

/// `any, recapture_within 3, max_ply 30`
pub(super) fn parse_bishop_exchange(value: Text<'_>) -> Parsed<BishopExchangeIR> {
    let parts = value.split(",");
    let initiator = BishopInitiator::parse(parts[0].text).ok_or_else(|| {
        parts[0].syntax(format!(
            "bishop_exchange must start with self|opponent|any|never, got \"{}\"",
            parts[0].text
        ))
    })?;
    let (mut recapture, mut max_ply) = (None, None);
    for part in &parts[1..] {
        let error = || {
            part.syntax(format!(
                "expected \"recapture_within <N|any>\" or \"max_ply <N>\" once each, got \"{}\"",
                part.text
            ))
        };
        let words = part.words();
        let [key, number] = words.as_slice() else {
            return Err(error());
        };
        let positive = number.number().filter(|&n| n >= 1);
        match key.text {
            "recapture_within" if recapture.is_none() => {
                recapture = Some(match number.text {
                    "any" => None,
                    _ => Some(positive.ok_or_else(error)?),
                });
            }
            "max_ply" if max_ply.is_none() => max_ply = Some(positive.ok_or_else(error)?),
            _ => return Err(error()),
        }
    }
    Ok(BishopExchangeIR {
        initiator,
        recapture_within: recapture.unwrap_or(initiator.default_recapture_within()),
        max_ply,
    })
}

/// 先頭の駒の指定と、その後ろ。`[R +R]` は中に空白を持てる
fn split_piece_spec(value: Text<'_>) -> (Text<'_>, Text<'_>) {
    let end = if value.text.starts_with('[') {
        value.text.find(']').map(|at| at + 1)
    } else {
        value.text.find(char::is_whitespace)
    }
    .unwrap_or(value.text.len());
    (value.slice(0..end), value.from(end).trim())
}

/// `R in files 5..8, rank 8`
pub(super) fn parse_where(value: Text<'_>) -> Parsed<RegionIR> {
    let (spec, rest) = split_piece_spec(value);
    let region = rest
        .strip_prefix("in")
        .filter(|region| region.text.starts_with(char::is_whitespace))
        .ok_or_else(|| {
            value.syntax(format!(
                "expected \"<piece> in <region>\", got \"{}\"",
                value.text
            ))
        })?
        .trim();
    let (owner, pieces) = parse_piece_spec(spec)?;
    let (files, ranks) = parse_region(region)?;
    Ok(RegionIR {
        owner,
        pieces,
        files,
        ranks,
    })
}

type Range = (u8, u8);

fn parse_region(region: Text<'_>) -> Parsed<(Range, Range)> {
    const FULL: Range = (1, 9);
    let error = || {
        region.syntax(format!(
            "expected \"board\", \"files a..b\", \"file n\", \"ranks a..b\", \"rank n\" or \
             files followed by ranks, got \"{}\"",
            region.text
        ))
    };
    if region.text == "board" {
        return Ok((FULL, FULL));
    }
    let range = |keyword: &str, name: &str, value: Text<'_>| -> Parsed<Option<Range>> {
        if keyword == name {
            let digit = value.number().filter(|n| (1..=9).contains(n));
            let digit = digit.ok_or_else(error)? as u8;
            return Ok(Some((digit, digit)));
        }
        if keyword.strip_suffix('s') != Some(name) {
            return Ok(None);
        }
        match value.text.as_bytes() {
            &[lo @ b'1'..=b'9', b'.', b'.', hi @ b'1'..=b'9'] if lo <= hi => {
                Ok(Some((lo - b'0', hi - b'0')))
            }
            _ => Err(error()),
        }
    };
    let words = region.words();
    match words.as_slice() {
        [key, value] => {
            if let Some(files) = range(key.text, "file", *value)? {
                Ok((files, FULL))
            } else {
                let ranks = range(key.text, "rank", *value)?;
                Ok((FULL, ranks.ok_or_else(error)?))
            }
        }
        [file_key, file_value, rank_key, rank_value] => {
            let file_value = file_value.strip_suffix(",").unwrap_or(*file_value);
            let files = range(file_key.text, "file", file_value)?;
            let ranks = range(rank_key.text, "rank", *rank_value)?;
            Ok((files.ok_or_else(error)?, ranks.ok_or_else(error)?))
        }
        _ => Err(error()),
    }
}

/// `B*2 r`。持てない駒と枚数は検証器 (E005) が言う
pub(super) fn parse_hand(value: Text<'_>) -> Parsed<Vec<HandIR>> {
    let items = value.words();
    if items.is_empty() {
        return Err(value.syntax("hand needs at least one piece"));
    }
    items
        .into_iter()
        .map(|item| {
            let (piece, min_count) = match item.split_once("*") {
                None => (item, 1),
                Some((piece, count)) => (
                    piece,
                    count.number().ok_or_else(|| {
                        item.syntax(format!("invalid hand count in \"{}\"", item.text))
                    })?,
                ),
            };
            let (owner, piece) = parse_piece(piece)?;
            Ok(HandIR {
                owner,
                piece,
                min_count,
            })
        })
        .collect()
}

/// `76`
fn parse_square(token: Text<'_>) -> Parsed<SquareIR> {
    match token.text.as_bytes() {
        &[file @ b'1'..=b'9', rank @ b'1'..=b'9'] => SquareIR::new(file - b'0', rank - b'0'),
        _ => None,
    }
    .ok_or_else(|| {
        token.syntax(format!(
            "expected a square like \"76\" (file then rank, no space), got \"{}\"",
            token.text
        ))
    })
}

/// `R 28`
pub(super) fn parse_unmoved(value: Text<'_>) -> Parsed<UnmovedIR> {
    let words = value.words();
    let [piece, square] = words.as_slice() else {
        return Err(value.syntax(format!(
            "expected \"<piece> <square>\" like \"R 28\", got \"{}\"",
            value.text
        )));
    };
    let (owner, piece) = parse_piece(*piece)?;
    Ok(UnmovedIR {
        owner,
        piece,
        square: parse_square(*square)?,
    })
}

/// 升と、その右の `+`
fn parse_promotable_square(token: Text<'_>) -> Parsed<(SquareIR, bool)> {
    match token.strip_suffix("+") {
        Some(square) => Ok((parse_square(square.trim())?, true)),
        None => Ok((parse_square(token)?, false)),
    }
}

/// `B 88 -> 22+ -> 33+`
pub(super) fn parse_path(value: Text<'_>) -> Parsed<PathIR> {
    let (spec, rest) = split_piece_spec(value);
    let (owner, pieces) = parse_piece_spec(spec)?;
    let steps = rest
        .split("->")
        .into_iter()
        .map(|step| {
            let (square, promoted) = parse_promotable_square(step)?;
            Ok(PathStepIR { square, promoted })
        })
        .collect::<Parsed<_>>()?;
    Ok(PathIR {
        owner,
        pieces,
        steps,
    })
}

/// `88 > 77, 68 > 78`
pub(super) fn parse_finish(value: Text<'_>) -> Parsed<Vec<FinishMoveIR>> {
    value
        .split(",")
        .into_iter()
        .map(parse_finish_move)
        .collect()
}

fn parse_finish_move(value: Text<'_>) -> Parsed<FinishMoveIR> {
    let (squares, capture) = match value.split_once("x") {
        Some((squares, capture)) => (squares.trim(), Some(parse_capture(capture.trim())?)),
        None => (value, None),
    };
    let (squares, drop) = match squares
        .strip_suffix("drop")
        .or_else(|| squares.strip_suffix("打"))
    {
        Some(squares) => (squares.trim(), true),
        None => (squares, false),
    };
    let (from, to) = match squares.split_once(">") {
        Some((from, to)) => (Some(parse_square(from.trim())?), to.trim()),
        None => (None, squares),
    };
    let (to, promote) = parse_promotable_square(to)?;
    if drop && (from.is_some() || promote || capture.is_some()) {
        return Err(value.error(
            Code::E009,
            "\"drop\" takes no origin, \"+\" or \"x\": a dropped piece has no origin, cannot \
             promote and captures nothing",
        ));
    }
    Ok(FinishMoveIR {
        from,
        to,
        drop,
        promote,
        capture,
    })
}

/// `x` の右。取られるのは必ず相手の駒なので、大文字でも小文字でも同じ意味に読む
pub(super) fn parse_capture(token: Text<'_>) -> Parsed<CaptureIR> {
    match token.text {
        "*" => return Ok(CaptureIR::Any),
        "_" => return Ok(CaptureIR::None),
        _ => {}
    }
    let upper = token.text.to_ascii_uppercase();
    let token = Text {
        text: &upper,
        ..token
    };
    let (negated, pieces) = if upper.starts_with('[') {
        let (negated, _, pieces) = parse_brackets(token)?;
        (negated, pieces)
    } else {
        (false, PieceSet::only(parse_piece(token)?.1))
    };
    Ok(CaptureIR::Pieces { pieces, negated })
}
