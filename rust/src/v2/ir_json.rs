//! IR と JSON の行き来。項目名と並びは docs/dsl-v2.md §4.1 のとおり。

use super::ir::{
    BishopExchangeIR, BishopInitiator, BoardCellIR, CaptureIR, CatalogIR, CatalogKind, CellMatcher,
    ConstraintSetIR, EntryIR, Evaluate, FinishMoveIR, FormationIR, FormationRole, GridOrGroupIR,
    GroupIR, HandIR, PathIR, PathStepIR, PieceCode, PieceOwner, PieceSet, PlyWindowIR,
    RefPredicateIR, RegionIR, SCHEMA_VERSION, SideScope, SquareIR, UnmovedIR, VariantIR,
};
use super::json::Json;

impl CatalogIR {
    /// 正規形にしてから、空白の無い JSON に書く。同じ意味の IR は同じバイト列になる
    pub fn to_canonical_json(&self) -> String {
        catalog_json(self).write()
    }

    /// 知らない項目・足りない項目・範囲の外の値は断る。返すのは正規形
    pub fn from_json(json: &str) -> Result<CatalogIR, String> {
        let root = Json::parse(json)?;
        let mut node = Node::object(&root, "$")?;
        let version = node.get("schemaVersion")?.int()?;
        if version != SCHEMA_VERSION {
            return Err(format!("$.schemaVersion: expected 2, got {version}"));
        }
        let catalog = CatalogIR {
            kind: node.get("kind")?.keyword(CatalogKind::parse)?,
            entries: node.get("entries")?.list(read_entry)?,
        };
        node.finish()?;
        Ok(catalog)
    }
}

impl EntryIR {
    /// 1 定義だけの JSON (D1 の `ir_json`)
    pub fn to_canonical_json(&self) -> String {
        entry_json(self).write()
    }

    pub fn from_json(json: &str) -> Result<EntryIR, String> {
        read_entry(&Value {
            json: &Json::parse(json)?,
            path: "$".to_string(),
        })
    }
}

pub(super) fn catalog_json(catalog: &CatalogIR) -> Json {
    object([
        ("schemaVersion", Json::Int(SCHEMA_VERSION)),
        ("kind", text(catalog.kind.as_str())),
        ("entries", array(&catalog.entries, entry_json)),
    ])
}

pub(super) fn object<const N: usize>(members: [(&str, Json); N]) -> Json {
    Json::Object(
        members
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

/// 書いた形の順に並べ替えた配列 (並びに意味の無い列のハッシュ用)
pub(super) fn sorted_array(items: impl IntoIterator<Item = Json>) -> Json {
    let mut items: Vec<Json> = items.into_iter().collect();
    items.sort_by_cached_key(Json::write);
    Json::Array(items)
}

pub(super) fn text(value: &str) -> Json {
    Json::Str(value.to_string())
}

pub(super) fn array<T>(items: &[T], write: impl Fn(&T) -> Json) -> Json {
    Json::Array(items.iter().map(write).collect())
}

fn names(items: &[String]) -> Json {
    array(items, |item| text(item))
}

pub(super) fn nullable<T>(value: Option<T>, write: impl FnOnce(T) -> Json) -> Json {
    value.map_or(Json::Null, write)
}

pub(super) fn entry_json(entry: &EntryIR) -> Json {
    let mut entry = entry.clone();
    entry.normalize();
    match &entry {
        EntryIR::Group(group) => object([
            ("entryType", text("group")),
            ("id", text(&group.id)),
            ("name", text(&group.name)),
            ("aliases", names(&group.aliases)),
            ("belongsTo", names(&group.belongs_to)),
            ("note", nullable(group.note.as_deref(), text)),
        ]),
        EntryIR::Formation(formation) => object([
            ("entryType", text("formation")),
            ("id", text(&formation.id)),
            ("name", text(&formation.name)),
            ("aliases", names(&formation.aliases)),
            ("note", nullable(formation.note.as_deref(), text)),
            ("belongsTo", names(&formation.belongs_to)),
            ("role", text(formation.role.as_str())),
            ("refines", names(&formation.refines)),
            ("requires", array(&formation.requires, ref_json)),
            ("excludes", array(&formation.excludes, ref_json)),
            ("evaluate", text(formation.evaluate.as_str())),
            ("shared", constraints_json(&formation.shared)),
            ("variants", array(&formation.variants, variant_json)),
        ]),
    }
}

pub(super) fn ref_json(reference: &RefPredicateIR) -> Json {
    object([
        ("side", text(reference.side.as_str())),
        ("kind", text(reference.kind.as_str())),
        ("target", text(&reference.target)),
    ])
}

fn variant_json(variant: &VariantIR) -> Json {
    object([
        ("label", nullable(variant.label.as_deref(), text)),
        ("constraints", constraints_json(&variant.constraints)),
        ("cells", array(&variant.cells, cell_json)),
        (
            "gridOrGroups",
            array(&variant.grid_or_groups, |group| {
                let Json::Object(mut members) = group_squares_json(group) else {
                    return Json::Null;
                };
                members.insert(0, ("groupId".to_string(), Json::Int(group.group_id.into())));
                Json::Object(members)
            }),
        ),
    ])
}

/// OR 群から番号を除いたもの
pub(super) fn group_squares_json(group: &GridOrGroupIR) -> Json {
    object([
        ("owner", text(group.owner.as_str())),
        ("pieces", group.pieces.map_or(text("any"), pieces_json)),
        ("squares", array(&group.squares, |sq| square_json(*sq))),
    ])
}

pub(super) fn square_json(square: SquareIR) -> Json {
    object([
        ("file", Json::Int(square.file().into())),
        ("rank", Json::Int(square.rank().into())),
    ])
}

fn pieces_json(pieces: PieceSet) -> Json {
    Json::Array(pieces.iter().map(|piece| text(piece.as_str())).collect())
}

pub(super) fn cell_json(cell: &BoardCellIR) -> Json {
    let square = ("square", square_json(cell.square));
    match cell.matcher {
        CellMatcher::Empty => object([square, ("kind", text("empty"))]),
        CellMatcher::AnyPiece { owner } => object([
            square,
            ("kind", text("any_piece")),
            ("owner", text(owner.as_str())),
        ]),
        CellMatcher::Pieces {
            owner,
            pieces,
            negated,
        } => object([
            square,
            ("kind", text("pieces")),
            ("owner", text(owner.as_str())),
            ("pieces", pieces_json(pieces)),
            ("negated", Json::Bool(negated)),
        ]),
    }
}

pub(super) fn constraints_json(set: &ConstraintSetIR) -> Json {
    let range = |(lo, hi): (u8, u8)| Json::Array(vec![Json::Int(lo.into()), Json::Int(hi.into())]);
    object([
        (
            "ply",
            nullable(set.ply, |ply| {
                object([
                    ("min", nullable(ply.min, Json::Int)),
                    ("max", nullable(ply.max, Json::Int)),
                ])
            }),
        ),
        ("noDrop", Json::Bool(set.no_drop)),
        (
            "bishopExchange",
            nullable(set.bishop_exchange, |bishop| {
                object([
                    ("initiator", text(bishop.initiator.as_str())),
                    (
                        "recaptureWithin",
                        nullable(bishop.recapture_within, Json::Int),
                    ),
                    ("maxPly", nullable(bishop.max_ply, Json::Int)),
                ])
            }),
        ),
        ("igyoku", nullable(set.igyoku, Json::Bool)),
        (
            "regions",
            array(&set.regions, |region| {
                object([
                    ("owner", text(region.owner.as_str())),
                    ("pieces", pieces_json(region.pieces)),
                    ("files", range(region.files)),
                    ("ranks", range(region.ranks)),
                ])
            }),
        ),
        (
            "hands",
            array(&set.hands, |hand| {
                object([
                    ("owner", text(hand.owner.as_str())),
                    ("piece", text(hand.piece.as_str())),
                    ("minCount", Json::Int(hand.min_count)),
                ])
            }),
        ),
        (
            "unmoved",
            array(&set.unmoved, |unmoved| {
                object([
                    ("owner", text(unmoved.owner.as_str())),
                    ("piece", text(unmoved.piece.as_str())),
                    ("square", square_json(unmoved.square)),
                ])
            }),
        ),
        (
            "paths",
            array(&set.paths, |path| {
                object([
                    ("owner", text(path.owner.as_str())),
                    ("pieces", pieces_json(path.pieces)),
                    (
                        "steps",
                        array(&path.steps, |step| {
                            object([
                                ("square", square_json(step.square)),
                                ("promoted", Json::Bool(step.promoted)),
                            ])
                        }),
                    ),
                ])
            }),
        ),
        ("finishMoves", array(&set.finish_moves, finish_json)),
    ])
}

fn finish_json(finish: &FinishMoveIR) -> Json {
    object([
        ("from", nullable(finish.from, square_json)),
        ("to", square_json(finish.to)),
        ("drop", Json::Bool(finish.drop)),
        ("promote", Json::Bool(finish.promote)),
        (
            "capture",
            nullable(finish.capture, |capture| match capture {
                CaptureIR::Any => object([("kind", text("any"))]),
                CaptureIR::None => object([("kind", text("none"))]),
                CaptureIR::Pieces { pieces, negated } => object([
                    ("kind", text("pieces")),
                    ("pieces", pieces_json(pieces)),
                    ("negated", Json::Bool(negated)),
                ]),
            }),
        ),
    ])
}

/// 読んでいる値と、誤りに出すための場所 (`$.entries[3].shared`)
struct Value<'a> {
    json: &'a Json,
    path: String,
}

impl<'a> Value<'a> {
    fn error<T>(&self, message: impl std::fmt::Display) -> Result<T, String> {
        Err(format!("{}: {message}", self.path))
    }

    fn int(&self) -> Result<u32, String> {
        match self.json {
            Json::Int(value) => Ok(*value),
            _ => self.error("expected a non-negative integer"),
        }
    }

    /// 1..=9
    fn digit(&self) -> Result<u8, String> {
        match self.int()? {
            value @ 1..=9 => Ok(value as u8),
            value => self.error(format_args!("expected 1..9, got {value}")),
        }
    }

    fn bool(&self) -> Result<bool, String> {
        match self.json {
            Json::Bool(value) => Ok(*value),
            _ => self.error("expected a boolean"),
        }
    }

    fn str(&self) -> Result<&'a str, String> {
        match self.json {
            Json::Str(value) => Ok(value),
            _ => self.error("expected a string"),
        }
    }

    fn string(&self) -> Result<String, String> {
        self.str().map(str::to_string)
    }

    fn keyword<T>(&self, parse: impl Fn(&str) -> Option<T>) -> Result<T, String> {
        let value = self.str()?;
        match parse(value) {
            Some(parsed) => Ok(parsed),
            None => self.error(format_args!("unexpected value \"{value}\"")),
        }
    }

    fn nullable<T>(
        &self,
        read: impl FnOnce(&Self) -> Result<T, String>,
    ) -> Result<Option<T>, String> {
        match self.json {
            Json::Null => Ok(None),
            _ => read(self).map(Some),
        }
    }

    fn list<T>(&self, read: impl Fn(&Value<'a>) -> Result<T, String>) -> Result<Vec<T>, String> {
        let Json::Array(items) = self.json else {
            return self.error("expected an array");
        };
        items
            .iter()
            .enumerate()
            .map(|(i, json)| {
                read(&Value {
                    json,
                    path: format!("{}[{i}]", self.path),
                })
            })
            .collect()
    }

    fn object(&self) -> Result<Node<'a>, String> {
        Node::object(self.json, &self.path)
    }
}

/// 読んだ項目を数えながらオブジェクトを読む。`finish` が読み残しを断る
struct Node<'a> {
    members: &'a [(String, Json)],
    seen: Vec<&'static str>,
    path: String,
}

impl<'a> Node<'a> {
    fn object(json: &'a Json, path: &str) -> Result<Self, String> {
        match json {
            Json::Object(members) => Ok(Node {
                members,
                seen: Vec::new(),
                path: path.to_string(),
            }),
            _ => Err(format!("{path}: expected an object")),
        }
    }

    fn get(&mut self, key: &'static str) -> Result<Value<'a>, String> {
        self.seen.push(key);
        match self.members.iter().find(|(name, _)| name == key) {
            Some((_, json)) => Ok(Value {
                json,
                path: format!("{}.{key}", self.path),
            }),
            None => Err(format!("{}: missing \"{key}\"", self.path)),
        }
    }

    fn finish(self) -> Result<(), String> {
        match self
            .members
            .iter()
            .find(|(name, _)| !self.seen.contains(&name.as_str()))
        {
            Some((name, _)) => Err(format!("{}: unknown key \"{name}\"", self.path)),
            None => Ok(()),
        }
    }
}

fn read_entry(value: &Value<'_>) -> Result<EntryIR, String> {
    let mut node = value.object()?;
    let kind = node.get("entryType")?;
    let mut entry = match kind.str()? {
        "group" => EntryIR::Group(GroupIR {
            id: node.get("id")?.string()?,
            name: node.get("name")?.string()?,
            aliases: node.get("aliases")?.list(Value::string)?,
            belongs_to: node.get("belongsTo")?.list(Value::string)?,
            note: node.get("note")?.nullable(Value::string)?,
        }),
        "formation" => {
            let formation = FormationIR {
                id: node.get("id")?.string()?,
                name: node.get("name")?.string()?,
                aliases: node.get("aliases")?.list(Value::string)?,
                note: node.get("note")?.nullable(Value::string)?,
                belongs_to: node.get("belongsTo")?.list(Value::string)?,
                role: node.get("role")?.keyword(FormationRole::parse)?,
                refines: node.get("refines")?.list(Value::string)?,
                requires: node.get("requires")?.list(read_ref)?,
                excludes: node.get("excludes")?.list(read_ref)?,
                evaluate: node.get("evaluate")?.keyword(Evaluate::parse)?,
                shared: read_constraints(&node.get("shared")?)?,
                variants: node.get("variants")?.list(read_variant)?,
            };
            if formation.variants.is_empty() {
                return value.error("\"variants\" must not be empty");
            }
            EntryIR::Formation(Box::new(formation))
        }
        other => return kind.error(format_args!("unexpected value \"{other}\"")),
    };
    node.finish()?;
    entry.normalize();
    Ok(entry)
}

fn read_ref(value: &Value<'_>) -> Result<RefPredicateIR, String> {
    let mut node = value.object()?;
    let reference = RefPredicateIR {
        side: node.get("side")?.keyword(SideScope::parse)?,
        kind: node.get("kind")?.keyword(CatalogKind::parse)?,
        target: node.get("target")?.string()?,
    };
    node.finish()?;
    Ok(reference)
}

fn read_variant(value: &Value<'_>) -> Result<VariantIR, String> {
    let mut node = value.object()?;
    let variant = VariantIR {
        label: node.get("label")?.nullable(Value::string)?,
        constraints: read_constraints(&node.get("constraints")?)?,
        cells: node.get("cells")?.list(read_cell)?,
        grid_or_groups: node.get("gridOrGroups")?.list(read_group)?,
    };
    node.finish()?;
    Ok(variant)
}

fn read_square(value: &Value<'_>) -> Result<SquareIR, String> {
    let mut node = value.object()?;
    let (file, rank) = (node.get("file")?.digit()?, node.get("rank")?.digit()?);
    node.finish()?;
    match SquareIR::new(file, rank) {
        Some(square) => Ok(square),
        None => value.error("square out of range"),
    }
}

fn read_pieces(value: &Value<'_>) -> Result<PieceSet, String> {
    let pieces: PieceSet = value.list(read_piece)?.into_iter().collect();
    if pieces.is_empty() {
        return value.error("piece list must not be empty");
    }
    Ok(pieces)
}

fn read_piece(value: &Value<'_>) -> Result<PieceCode, String> {
    value.keyword(PieceCode::parse)
}

fn read_owner(value: &Value<'_>) -> Result<PieceOwner, String> {
    value.keyword(PieceOwner::parse)
}

fn read_cell(value: &Value<'_>) -> Result<BoardCellIR, String> {
    let mut node = value.object()?;
    let square = read_square(&node.get("square")?)?;
    let kind = node.get("kind")?;
    let matcher = match kind.str()? {
        "empty" => CellMatcher::Empty,
        "any_piece" => CellMatcher::AnyPiece {
            owner: read_owner(&node.get("owner")?)?,
        },
        "pieces" => CellMatcher::Pieces {
            owner: read_owner(&node.get("owner")?)?,
            pieces: read_pieces(&node.get("pieces")?)?,
            negated: node.get("negated")?.bool()?,
        },
        other => return kind.error(format_args!("unexpected value \"{other}\"")),
    };
    node.finish()?;
    Ok(BoardCellIR { square, matcher })
}

fn read_group(value: &Value<'_>) -> Result<GridOrGroupIR, String> {
    let mut node = value.object()?;
    let group_id = node.get("groupId")?.digit()?;
    let owner = read_owner(&node.get("owner")?)?;
    let pieces = node.get("pieces")?;
    let group = GridOrGroupIR {
        group_id,
        owner,
        pieces: match pieces.json {
            Json::Str(any) if any == "any" => None,
            _ => Some(read_pieces(&pieces)?),
        },
        squares: node.get("squares")?.list(read_square)?,
    };
    node.finish()?;
    if group.squares.is_empty() {
        return value.error("\"squares\" must not be empty");
    }
    Ok(group)
}

fn read_range(value: &Value<'_>) -> Result<(u8, u8), String> {
    match value.list(Value::digit)?.as_slice() {
        &[lo, hi] if lo <= hi => Ok((lo, hi)),
        _ => value.error("expected [lo, hi] with lo <= hi"),
    }
}

fn read_constraints(value: &Value<'_>) -> Result<ConstraintSetIR, String> {
    let mut node = value.object()?;
    let set = ConstraintSetIR {
        ply: node.get("ply")?.nullable(|ply| {
            let mut node = ply.object()?;
            let window = PlyWindowIR {
                min: node.get("min")?.nullable(Value::int)?,
                max: node.get("max")?.nullable(Value::int)?,
            };
            node.finish()?;
            if window.min.is_none() && window.max.is_none() {
                return ply.error("\"min\" and \"max\" must not both be null");
            }
            Ok(window)
        })?,
        no_drop: node.get("noDrop")?.bool()?,
        bishop_exchange: node.get("bishopExchange")?.nullable(|bishop| {
            let mut node = bishop.object()?;
            let positive = |value: &Value<'_>| match value.int()? {
                0 => value.error("must be at least 1"),
                n => Ok(n),
            };
            let exchange = BishopExchangeIR {
                initiator: node.get("initiator")?.keyword(BishopInitiator::parse)?,
                recapture_within: node.get("recaptureWithin")?.nullable(positive)?,
                max_ply: node.get("maxPly")?.nullable(positive)?,
            };
            node.finish()?;
            Ok(exchange)
        })?,
        igyoku: node.get("igyoku")?.nullable(Value::bool)?,
        regions: node.get("regions")?.list(|region| {
            let mut node = region.object()?;
            let parsed = RegionIR {
                owner: read_owner(&node.get("owner")?)?,
                pieces: read_pieces(&node.get("pieces")?)?,
                files: read_range(&node.get("files")?)?,
                ranks: read_range(&node.get("ranks")?)?,
            };
            node.finish()?;
            Ok(parsed)
        })?,
        hands: node.get("hands")?.list(|hand| {
            let mut node = hand.object()?;
            let parsed = HandIR {
                owner: read_owner(&node.get("owner")?)?,
                piece: read_piece(&node.get("piece")?)?,
                min_count: node.get("minCount")?.int()?,
            };
            node.finish()?;
            Ok(parsed)
        })?,
        unmoved: node.get("unmoved")?.list(|unmoved| {
            let mut node = unmoved.object()?;
            let parsed = UnmovedIR {
                owner: read_owner(&node.get("owner")?)?,
                piece: read_piece(&node.get("piece")?)?,
                square: read_square(&node.get("square")?)?,
            };
            node.finish()?;
            Ok(parsed)
        })?,
        paths: node.get("paths")?.list(read_path)?,
        finish_moves: node.get("finishMoves")?.list(read_finish)?,
    };
    node.finish()?;
    Ok(set)
}

fn read_path(value: &Value<'_>) -> Result<PathIR, String> {
    let mut node = value.object()?;
    let path = PathIR {
        owner: read_owner(&node.get("owner")?)?,
        pieces: read_pieces(&node.get("pieces")?)?,
        steps: node.get("steps")?.list(|step| {
            let mut node = step.object()?;
            let parsed = PathStepIR {
                square: read_square(&node.get("square")?)?,
                promoted: node.get("promoted")?.bool()?,
            };
            node.finish()?;
            Ok(parsed)
        })?,
    };
    node.finish()?;
    if path.steps.is_empty() {
        return value.error("\"steps\" must not be empty");
    }
    Ok(path)
}

fn read_finish(value: &Value<'_>) -> Result<FinishMoveIR, String> {
    let mut node = value.object()?;
    let finish = FinishMoveIR {
        from: node.get("from")?.nullable(read_square)?,
        to: read_square(&node.get("to")?)?,
        drop: node.get("drop")?.bool()?,
        promote: node.get("promote")?.bool()?,
        capture: node.get("capture")?.nullable(|capture| {
            let mut node = capture.object()?;
            let kind = node.get("kind")?;
            let parsed = match kind.str()? {
                "any" => CaptureIR::Any,
                "none" => CaptureIR::None,
                "pieces" => CaptureIR::Pieces {
                    pieces: read_pieces(&node.get("pieces")?)?,
                    negated: node.get("negated")?.bool()?,
                },
                other => return kind.error(format_args!("unexpected value \"{other}\"")),
            };
            node.finish()?;
            Ok(parsed)
        })?,
    };
    node.finish()?;
    Ok(finish)
}
