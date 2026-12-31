"""Conformance of the Python binding with docs/dsl-v2.md, through the native library.

Games use legal moves from the even-game position, and every scan asserts that all
of them were read. Squares are written "file rank" from the definition's side
(76 = 7六), so USI 7g7f moves 77 -> 76.
"""

from __future__ import annotations

import copy
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import threading
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import pytest

import shogi_formation as td
from shogi_formation import V2CompileError, V2Engine, V2Error, V2LibraryError, native

PACKAGE_ROOT = Path(__file__).resolve().parents[1]
DATA = PACKAGE_ROOT.parent / "data"


def moves(text: str) -> list[str]:
    return text.split()


def grid(cells: dict[str, str]) -> str:
    rows = (
        " ".join(cells.get(f"{file}{rank}", ".") for file in range(9, 0, -1))
        for rank in range(1, 10)
    )
    return "".join(f"{row}\n" for row in rows)


def define(name: str, *headers: str, cells: dict[str, str] | None = None) -> str:
    head = "\n".join([f"=== name: {name}", *headers])
    return f"{head}\n" if cells is None else f"{head}\n\n{grid(cells)}"


def source(kind: str, definitions: list[str]) -> str | dict:
    if not definitions:
        return {"schemaVersion": 2, "kind": kind, "entries": []}
    return f"version: 2\nkind: {kind}\n\n" + "\n".join(definitions)


def engine_for(strategies: list[str], castles: list[str] | None = None) -> V2Engine:
    return V2Engine(source("castle", castles or []), source("strategy", strategies))


def scan(engine: V2Engine, game: str, **options: bool) -> td.GameResult:
    result = engine.scan_game(moves(game), **options)
    assert result["legalPlies"] == len(moves(game))
    return result


def hits(result: td.GameResult) -> list[tuple[str, str, int]]:
    events = result["strategies"]["events"] + result["castles"]["events"]
    return [(e["name"], e["side"], e["ply"]) for e in events]


def run(strategies: list[str], game: str, **options: bool) -> list[tuple[str, str, int]]:
    with engine_for(strategies) as engine:
        return hits(scan(engine, game, **options))


def when(headers: list[str], game: str, cells: dict[str, str] | None = None) -> list[str]:
    """The detections of one definition as sorted ``side@ply``."""
    return sorted(
        f"{side}@{ply}" for _, side, ply in run([define("甲", *headers, cells=cells)], game)
    )


def catalog_ir(text: str) -> dict:
    parsed = td.parse_and_validate_v2_catalog(text)
    assert [d for d in parsed["diagnostics"] if d["severity"] == "error"] == []
    assert parsed["ir"] is not None
    return parsed["ir"]


RANGING = source("strategy", [define("四間飛車", "where: R in file 6")])
BOXED = source("castle", [define("左の玉", "where: K in files 6..9")])
R6 = "where: R in file 6"


# --- library discovery and move encoding -----------------------------------


def test_default_discovery_finds_the_cargo_build(monkeypatch):
    monkeypatch.delenv(native.LIBRARY_ENV, raising=False)
    assert td.find_library().parent == PACKAGE_ROOT.parent / "rust" / "target" / "release"


def test_the_environment_variable_wins(monkeypatch, tmp_path):
    copied = tmp_path / td.find_library().name
    shutil.copy(td.find_library(), copied)
    monkeypatch.setenv(native.LIBRARY_ENV, str(copied))
    assert td.find_library() == copied.resolve()
    code = (
        "import shogi_formation as t; from shogi_formation import native; "
        "t.parse_and_validate_v2_catalog(''); print(native._library()._name)"
    )
    env = {**os.environ, "PYTHONPATH": str(PACKAGE_ROOT), "PYTHONDONTWRITEBYTECODE": "1"}
    done = subprocess.run(
        [sys.executable, "-c", code], env=env, capture_output=True, text=True, check=True
    )
    assert done.stdout.strip() == str(copied.resolve())


def test_a_missing_library_override_is_an_error(monkeypatch, tmp_path):
    monkeypatch.setenv(native.LIBRARY_ENV, str(tmp_path / "nothing.dylib"))
    with pytest.raises(V2LibraryError, match="missing file"):
        td.find_library()


def test_moves_are_encoded_like_encode_ts():
    packed, lengths = td.encode_games([["7g7f", "8h2b+"], [], ["é", "toolong", "😀"]])
    expected = [b"7g7f\0", b"8h2b+", b"\x7f\0\0\0\0", b"toolo", b"\x7f\x7f\0\0\0"]
    assert packed == b"".join(expected)
    assert lengths == struct.pack("<3I", 2, 0, 3)


def test_a_string_is_not_a_game():
    with pytest.raises(TypeError):
        td.encode_games(["7g7f"])
    with engine_for([define("甲", R6)]) as engine:
        with pytest.raises(TypeError):
            engine.scan_game("7g7f")
        with pytest.raises(TypeError):
            engine.scan_games("7g7f")


# --- parsing and formatting ------------------------------------------------

CANONICAL = {
    "bare region": RANGING,
    "metadata and group": source(
        "strategy",
        [
            define("振り飛車", "group: true", "aliases: 振飛車", "note: 飛車を振る # 本文"),
            define(
                "四間飛車",
                "id: shiken",
                "role: motif",
                "aliases: 四間, 4間",
                "belongs_to: 振り飛車",
                R6,
            ),
        ],
    ),
    "gating headers": source(
        "strategy",
        [
            define("親", "where: R in files 5..9"),
            define(
                "子",
                "refines: 親",
                "requires: 親, any.親",
                "excludes: opponent.親",
                "evaluate: game_end",
                "ply: min 3, max 40",
                "no_drop: true",
                "igyoku: false",
                R6,
            ),
        ],
    ),
    "history headers": source(
        "strategy",
        [
            define(
                "履歴",
                "bishop_exchange: any, recapture_within 5, max_ply 30",
                "hand: B*2 p",
                "unmoved: S 79",
                "unmoved: r 82",
                "path: R 28 -> 68 -> 78",
                "path: B 88 -> 22+",
                "path: [R +R] 28 -> 22",
                "finish: 88 > 22 + x B, 33 drop, 28 > 68 x _, 77 x [!P]",
            )
        ],
    ),
    "grid tokens": source(
        "strategy",
        [
            "=== name: 盤面\n\n"
            ". . . . . . . . .\n"
            ". . . . . . . . .\n"
            ". . [sg] . [!sg] . ~ . .\n"
            ". . . . . . . . .\n"
            ". . . . . . . . .\n"
            ". . . . . . . . .\n"
            ". ?1:G . ?1:G . . ?2:[SG] . ?2:[SG]\n"
            ". _ * . [SG] . [!SG] . .\n"
            ". . . . . . . . +R\n"
        ],
    ),
    "variants": source(
        "strategy",
        [
            "=== name: 変化\nwhere: R in files 1..4\n\n--- variant: 甲\nply: max 20\n"
            + grid({"76": "P"})
            + "\n--- variant: 乙\npath: S 79 -> 68\n"
        ],
    ),
    "castle roles": source(
        "castle",
        [
            define("完成", "where: K in files 1..3"),
            define("途中", "role: transitional", "where: K in files 4..6"),
            define("居玉", "role: fallback", "evaluate: game_end", "igyoku: true"),
        ],
    ),
}


@pytest.mark.parametrize("text", CANONICAL.values(), ids=CANONICAL.keys())
def test_canonical_text_and_ir_round_trip(text):
    first = td.parse_and_validate_v2_catalog(text)
    assert [d for d in first["diagnostics"] if d["severity"] == "error"] == []
    formatted = td.format_v2(first["ir"])
    assert formatted == text
    assert td.parse_and_validate_v2_catalog(formatted)["ir"] == first["ir"]


def test_messy_text_is_normalized_and_stays_stable():
    messy = source("strategy", ["# 覚え\n=== name: 甲\nwhere:  [+R R]  in  files 5..9 // 注\n"])
    once = td.format_v2(catalog_ir(messy))
    assert once == source("strategy", [define("甲", "where: [R +R] in files 5..9")])
    assert td.format_v2(catalog_ir(once)) == once


def test_a_single_definition_is_written_with_version_2():
    parsed = td.parse_and_validate_v2_single(define("単独", R6), "strategy")
    assert parsed["diagnostics"] == []
    text = td.format_v2(parsed["ir"])
    assert text == "version: 2\n=== name: 単独\nwhere: R in file 6\n"
    assert td.parse_and_validate_v2_single(text, "strategy")["ir"] == parsed["ir"]


def test_the_default_role_follows_the_requested_kind():
    text = define("甲", "where: K in file 2")
    assert td.parse_and_validate_v2_single(text, "castle")["ir"]["role"] == "complete"
    assert td.parse_and_validate_v2_single(text, "strategy")["ir"]["role"] == "opening"


def test_the_ir_has_the_documented_shape():
    ir = catalog_ir(RANGING)
    assert (ir["schemaVersion"], ir["kind"]) == (2, "strategy")
    [entry] = ir["entries"]
    assert entry["entryType"] == "formation"
    assert entry["shared"]["regions"] == [
        {"owner": "self", "pieces": ["R"], "files": [6, 6], "ranks": [1, 9]}
    ]
    assert entry["variants"][0]["label"] is None


def test_recapture_window_defaults():
    ir = catalog_ir(
        source(
            "strategy",
            [
                define("甲", "bishop_exchange: any"),
                define("乙", "bishop_exchange: never", "where: B in board"),
            ],
        )
    )
    rules = [entry["shared"]["bishopExchange"] for entry in ir["entries"]]
    assert [rule["recaptureWithin"] for rule in rules] == [3, None]


@pytest.mark.parametrize(
    ("ir", "needle"),
    [
        ({}, None),
        ({"schemaVersion": 2, "kind": "castle", "entries": []}, None),
        ({"schemaVersion": 2, "kind": "castle", "entries": [{"entryType": "formation"}]}, "$."),
    ],
    ids=["empty object", "empty catalog", "broken entry"],
)
def test_formatting_an_unwritable_ir_raises(ir, needle):
    with pytest.raises(V2Error, match=needle and re.escape(needle)):
        td.format_v2(ir)


def test_unknown_kinds_and_bad_unicode_are_rejected():
    for call in (td.parse_and_validate_v2_single, td.parse_v1_to_ir):
        with pytest.raises(V2Error, match="unknown catalog kind"):
            call("", "other")
    with pytest.raises(V2Error, match="valid Unicode"):
        td.parse_and_validate_v2_catalog("\ud800")


def test_empty_input_and_embedded_nul_are_diagnostics():
    for text in ("", "version: 2\0kind: castle"):
        parsed = td.parse_and_validate_v2_catalog(text)
        assert parsed["ir"] is None
        assert "E000" in [d["code"] for d in parsed["diagnostics"]]


# --- diagnostics -----------------------------------------------------------

CASES = {
    "E000": [define("甲", "nonsense: 1", R6)],
    "E001": [define("甲", cells={"28": "R", "38": "R", "48": "R"})],
    "E002": [define("甲", cells={"75": "P", "76": "P"})],
    "E003": [define("甲", cells={"71": "P"})],
    "E004": [define("甲", "ply: min 5, max 3", R6)],
    "E005": [define("甲", "hand: K")],
    "E006": [define("甲", "refines: 居ない", R6)],
    "E007": [define("甲", "refines: 乙", R6), define("乙", "refines: 甲", R6)],
    "E008": [define("分", "group: true"), define("甲", "requires: 分", R6)],
    "E009": [define("甲", "finish: 28 > 68", cells={"28": "R"})],
    "E010": [define("甲", R6, cells={})],
    "E011": [define("分", "group: true", R6)],
    "E012": [define("甲", "ply: 3", "ply: 4", R6)],
    "E013": [define("甲", cells={"78": "?1:G", "68": "?1:S"})],
    "E014": [define("甲", cells={"78": "?1:G"})],
    "E015": [define("甲", cells={"78": "[Gs]"})],
    "E016": [define("親", "ply: min 12", R6), define("子", "ply: max 10", "requires: 親", R6)],
    "W001": [define("甲", "path: R 28")],
    "W002": [define("甲", "unmoved: R 55")],
    "W003": [f"=== name: 甲\n\n--- variant: 唯一\n{R6}\n"],
    "W004": [define("甲", R6, cells={"68": "R"})],
    "W005": [define("甲")],
}


@pytest.mark.parametrize("code", CASES.keys())
def test_every_diagnostic_code(code):
    parsed = td.parse_and_validate_v2_catalog(source("strategy", CASES[code]))
    matching = [d for d in parsed["diagnostics"] if d["code"] == code]
    assert matching, parsed["diagnostics"]
    severity = "warning" if code.startswith("W") else "error"
    for diagnostic in matching:
        assert diagnostic["severity"] == severity
        assert diagnostic["message"]
        assert diagnostic["definition"] is not None
        assert diagnostic["span"]["line"] > 3
    if severity == "warning":
        with engine_for(CASES[code]) as engine:
            # W003 is about how the text is written: compiling keeps only the
            # warnings that can be told from the IR.
            assert (code in [d["code"] for d in engine.warnings]) == (code != "W003")
    else:
        with pytest.raises(V2CompileError, match=code) as caught:
            engine_for(CASES[code])
        assert code in [d["code"] for d in caught.value.diagnostics]


def test_spans_variants_and_ir_input():
    text = source("strategy", [define("甲", R6, "ply: min 5, max 3")])
    [found] = td.parse_and_validate_v2_catalog(text)["diagnostics"]
    assert found["span"] == {"line": 6, "column": 6, "length": 12}
    assert (found["catalog"], found["variant"]) == ("strategy", None)

    variants = f"=== name: 甲\n\n--- variant: 良\n{R6}\n--- variant: 悪\nply: min 5, max 3\n"
    reported = td.parse_and_validate_v2_catalog(source("strategy", [variants]))["diagnostics"]
    assert [d["variant"] for d in reported if d["code"] == "E004"] == ["悪"]

    ir = td.parse_and_validate_v2_catalog(text)["ir"]
    again = td.parse_and_validate_v2_catalog(json.dumps(ir))
    assert [(d["code"], d["span"]) for d in again["diagnostics"]] == [("E004", None)]
    assert again["ir"] == ir


@pytest.mark.parametrize("header", ["parent: 甲", "side: ibisha", "visited: R 2 8", "priority: 1"])
def test_v1_headers_are_refused_with_a_hint(header):
    parsed = td.parse_and_validate_v2_catalog(source("strategy", [define("甲", header, R6)]))
    assert parsed["ir"] is None
    assert "removed in v2" in parsed["diagnostics"][0]["message"]


def test_linked_validation_sees_across_catalogs():
    requiring = catalog_ir(source("strategy", [define("甲", "requires: castle:美濃", R6)]))
    missing = td.validate_linked_ir(catalog_ir(BOXED), requiring)
    assert [(d["code"], d["catalog"], d["span"]) for d in missing] == [("E006", "strategy", None)]
    looping = catalog_ir(
        source("castle", [define("美濃", "requires: strategy:甲", "where: K in file 2")])
    )
    assert [d["code"] for d in td.validate_linked_ir(looping, requiring)] == ["E007"]
    assert [d["code"] for d in td.validate_linked_ir(requiring, catalog_ir(BOXED))] == ["E000"]
    assert td.validate_linked_ir(catalog_ir(BOXED), catalog_ir(RANGING)) == []


# --- v1 adapter on the real catalogs ---------------------------------------

# Broken definitions that are due to be fixed; fixing them only removes errors.
KNOWN_BROKEN = {"E001 陽動振り飛車", "E006 新型雁木", "E016 戸辺流4→3戦法"}
FILES = {"castle": "castles.txt", "strategy": "strategies.txt"}


@pytest.fixture(scope="module")
def migrated() -> dict[str, td.MigrationResult]:
    return {
        kind: td.parse_v1_to_ir((DATA / file).read_text(encoding="utf-8"), kind)
        for kind, file in FILES.items()
    }


def stripped(ir: dict) -> dict:
    """The catalog without the broken definitions and the references to them."""
    broken = {error.split(" ", 1)[1] for error in KNOWN_BROKEN}
    out = copy.deepcopy(ir)
    out["entries"] = [e for e in out["entries"] if e["name"] not in broken]
    for entry in out["entries"]:
        entry["belongsTo"] = [n for n in entry["belongsTo"] if n not in broken]
        if entry["entryType"] == "formation":
            entry["refines"] = [n for n in entry["refines"] if n not in broken]
            entry["requires"] = [r for r in entry["requires"] if r["target"] not in broken]
    return out


@pytest.mark.parametrize("kind", FILES)
def test_v1_carries_over_every_definition(migrated, kind):
    result = migrated[kind]
    text = (DATA / FILES[kind]).read_text(encoding="utf-8")
    assert result["ir"]["kind"] == kind
    assert len(result["ir"]["entries"]) == len(re.findall(r"^=== name:", text, re.M)) > 50


@pytest.mark.parametrize("kind", FILES)
def test_v1_reports_only_the_known_broken_definitions(migrated, kind):
    result = migrated[kind]
    errors = {
        f"{d['code']} {d['definition']}" for d in result["diagnostics"] if d["severity"] == "error"
    }
    assert errors <= KNOWN_BROKEN
    assert all(d["span"]["line"] > 0 for d in result["diagnostics"])
    assert all(a["definition"] and a["line"] > 0 and a["message"] for a in result["advisories"])


@pytest.mark.parametrize("kind", FILES)
def test_v1_catalogs_round_trip_as_canonical_text(migrated, kind):
    ir = migrated[kind]["ir"]
    text = td.format_v2(ir)
    reparsed = td.parse_and_validate_v2_catalog(text)["ir"]
    assert reparsed == ir
    assert td.format_v2(reparsed) == text


@pytest.mark.parametrize("kind", FILES)
def test_every_v1_definition_round_trips_on_its_own(migrated, kind):
    for entry in migrated[kind]["ir"]["entries"]:
        text = td.format_v2(entry)
        assert text.startswith("version: 2\n=== name: ")
        assert td.parse_and_validate_v2_single(text, kind)["ir"] == entry


def test_the_migrated_catalogs_link_and_scan(migrated):
    castles, strategies = (stripped(migrated[kind]["ir"]) for kind in FILES)
    game = (
        "7g7f 3c3d 2g2f 5c5d 3i4h 5d5e 5i6h 8b5b 6h7h 5a6b 7i6h 6b7b 4i5h 7b8b 2f2e 2b3c "
        "6h7g 5e5f 5g5f 5b5f 6g6f 5f5a 6f6e 3a4b 7g6f 4b5c 4h5g 7a7b 5h6g 5c5d"
    )
    with V2Engine(castles, strategies) as engine:
        assert ("片美濃囲い", "white", 28) in hits(scan(engine, game))


def test_a_broken_v1_text_returns_no_ir():
    result = td.parse_v1_to_ir("=== name: 甲\nnonsense: 1\n", "castle")
    assert result["ir"] is None
    assert result["advisories"] == []
    assert any(d["severity"] == "error" for d in result["diagnostics"])


# --- scanning: where, OR groups, hands, history ----------------------------


@pytest.mark.parametrize(
    ("headers", "game", "expected"),
    [
        (["where: R in files 1..4"], "7g7f 3c3d", ["black@1", "white@2"]),
        (["where: R in files 5..9"], "7g7f 8b4b", ["white@2"]),
        (["where: r in files 1..5"], "7g7f 8b4b 2g2f", ["black@3"]),
        (["where: R in files 5..8, rank 8"], "2h6h", ["black@1"]),
        (["where: R in files 5..8, rank 8"], "2h3h", []),
        (["where: +B in board"], "7g7f 3c3d 8h2b+", ["black@3"]),
        (["where: R in files 5..9", "where: K in files 1..4"], "2h6h 3c3d 5i4h", ["black@3"]),
        (["unmoved: S 79"], "7i6h 3c3d 6h7i", ["white@2"]),
        (["path: R 28 -> 68 -> 78"], "2h6h 3c3d 6h2h 8c8d 2h7h", ["black@5"]),
        (["path: R 28 -> 68 -> 78"], "2h7h 3c3d 7h6h", []),
        (["path: B 88 -> 22+"], "7g7f 3c3d 8h2b+", ["black@3"]),
        (["path: B 88 -> 22+"], "7g7f 3c3d 8h2b", []),
        (["path: B 88 -> 55"], "7g7f 3c3d 8h2b+ 3a2b B*5e", []),
        (["hand: B b"], "7g7f 3c3d 8h2b+ 3a2b 2g2f", ["black@5", "white@4"]),
        (["igyoku: false"], "5i5h 3c3d", ["black@1"]),
        (["finish: 88 > 22 + x B"], "7g7f 3c3d 8h2b+", ["black@3"]),
        (["finish: 55 drop"], "7g7f 3c3d 8h5e", []),
    ],
)
def test_conditions(headers, game, expected):
    assert when(headers, game) == expected


def test_mover_only_false_sees_the_opponent_move_at_once():
    definition = define("甲", "where: r in files 1..5")
    assert run([definition], "7g7f 8b4b", mover_only=False) == [("甲", "black", 2)]


@pytest.mark.parametrize(
    ("game", "expected"),
    [("6i7h", ["black@1"]), ("4i5h", ["black@1"]), ("7g7f", []), ("7g7f 4a3b", ["white@2"])],
)
def test_named_or_group(game, expected):
    assert when([], game, {"78": "?1:G", "58": "?1:G"}) == expected


def test_separate_or_groups_are_all_required():
    cells = {"78": "?1:G", "58": "?1:G", "68": "?9:S", "48": "?9:S"}
    assert when([], "6i7h 3c3d 7i6h", cells) == ["black@3"]


def test_no_drop_needs_an_undropped_witness():
    drop = "7g7f 3c3d 8h2b+ 3a2b B*5e"
    pawns = "2g2f 8c8d 2f2e 8d8e 6i7h 4a3b 2e2d 2c2d 2h2d 8e8f P*2e"
    assert when([], drop, {"55": "B"}) == ["black@5"]
    assert when(["no_drop: true"], drop, {"55": "B"}) == []
    assert when(["no_drop: true"], "7g7f 3c3d 8h5e", {"55": "B"}) == ["black@3"]
    assert when(["no_drop: true"], drop, {"55": "?1:B", "45": "?1:B"}) == []
    only = ["ply: min 11", "no_drop: true"]
    assert when([*only, "where: P in rank 5"], pawns) == []
    assert when([*only, "where: P in ranks 5..7"], pawns) == ["black@11"]


@pytest.mark.parametrize(
    ("rule", "game", "expected"),
    [
        ("self", "7g7f 3c3d 8h2b+ 3a2b 2g2f", ["black@5"]),
        ("opponent", "7g7f 3c3d 8h2b+ 3a2b 2g2f", ["white@4"]),
        ("any", "7g7f 3c3d 8h2b+ 8c8d 2g2f 8d8e 2f2e 3a2b", []),
        ("any, recapture_within 5", "7g7f 3c3d 8h2b+ 8c8d 2g2f 8d8e 2f2e 3a2b", ["white@8"]),
        ("any, max_ply 3", "7g7f 3c3d 8h2b+ 3a2b 2g2f", []),
    ],
)
def test_scoped_bishop_exchange(rule, game, expected):
    assert when([f"bishop_exchange: {rule}"], game) == expected


def test_igyoku_at_game_end():
    outbreak = "7g7f 3c3d 8h2b+ 8c8d 2b1a 5a5b 5i5h"
    king_first = "5i5h 3c3d 7g7f 8c8d 8h2b+ 8d8e 2b1a"
    end = "evaluate: game_end"
    assert when(["igyoku: true", end], outbreak) == ["black@5", "white@5"]
    assert when(["igyoku: true", end], king_first) == ["white@7"]
    assert when(["igyoku: false", end], king_first) == ["black@7"]
    assert when([end, "where: R in files 5..9"], "2h6h 3c3d 6h2h") == []


def test_a_fallback_castle_is_suppressed_by_another_castle():
    fallback = define("居玉", "role: fallback", "evaluate: game_end", "igyoku: true")
    real = define("右囲い", "where: G in file 7")
    with engine_for([], [fallback, real]) as engine:
        assert hits(scan(engine, "6i7h 3c3d")) == [("右囲い", "black", 1), ("居玉", "white", 2)]


def test_variants_report_the_first_that_holds():
    two = (
        "=== name: 甲\n\n--- variant: 四間\nwhere: R in file 6\n"
        "--- variant: 中飛車\nwhere: R in file 5\n"
    )
    with engine_for([two]) as engine:
        for game, expected in [("2h6h", [0]), ("2h5h", [1]), ("2h3h", []), ("2h6h 3c3d 6h5h", [0])]:
            events = scan(engine, game)["strategies"]["events"]
            assert [e["variantIndex"] for e in events] == expected


# --- live gating -----------------------------------------------------------

PARENT = define("親", "where: R in files 5..9")


def test_a_shape_waits_for_its_prerequisite():
    child = define("子", "requires: 親", cells={"76": "P"})
    assert run([child, PARENT], "7g7f 3c3d 2h6h") == [("子", "black", 3), ("親", "black", 3)]
    assert run([child, PARENT], "7g7f 3c3d 2g2f") == []


def test_a_prerequisite_stays_established():
    late = define("子", "requires: 親", "ply: min 5", cells={"76": "P"})
    game = "2h6h 3c3d 6h2h 8c8d 7g7f"
    assert run([PARENT, late], game) == [("親", "black", 1), ("子", "black", 5)]


def test_a_reversed_chain_establishes_within_one_ply():
    chain = [define("丙", "requires: 乙"), define("乙", "requires: 甲"), define("甲", R6)]
    assert sorted(run(chain, "2h6h")) == sorted([(n, "black", 1) for n in "甲乙丙"])


def test_opponent_and_any_scopes():
    counter = define("対", "requires: opponent.親", "where: R in files 1..4")
    assert run([PARENT, counter], "7g7f 8b4b 2g2f") == [("親", "white", 2), ("対", "black", 3)]
    found = run([PARENT, define("両", "requires: any.親")], "7g7f 8b4b 2g2f")
    assert {("両", "black", 3), ("両", "white", 2)} <= set(found)


def test_cross_catalog_requires():
    guarded = define("戦", "requires: castle:囲", "where: R in files 5..9")
    with engine_for([guarded], [define("囲", "where: G in file 7")]) as engine:
        assert hits(scan(engine, "2h6h 3c3d")) == []
        assert hits(scan(engine, "2h6h 3c3d 6i7h")) == [("戦", "black", 3), ("囲", "black", 3)]
    wall = define("対振り", "requires: opponent.strategy:親", "where: K in file 5")
    with engine_for([PARENT], [wall]) as engine:
        assert hits(scan(engine, "7g7f 8b4b 2g2f")) == [("親", "white", 2), ("対振り", "black", 3)]


def test_cross_catalog_excludes():
    strategy = define("戦", "excludes: castle:囲", R6)
    with engine_for([strategy], [define("囲", "where: G in file 7")]) as engine:
        assert ("戦", "black", 1) in hits(scan(engine, "2h6h"))
        assert [n for n, _, _ in hits(scan(engine, "6i7h 3c3d 2h6h"))] == ["囲"]


def test_excludes_blocks_the_same_ply_but_not_the_past():
    same = define("非", "excludes: 親", R6)
    assert run([same, PARENT], "2h6h") == [("親", "black", 1)]
    other = define("非", "excludes: 親", cells={"76": "P"})
    assert run([other, PARENT], "7g7f 3c3d 2h6h") == [
        ("非", "black", 1),
        ("非", "white", 2),
        ("親", "black", 3),
    ]


# --- selectMainTag ---------------------------------------------------------


def tags(definitions: list[str], game: str, kind: str = "strategy"):
    args = (definitions,) if kind == "strategy" else ([], definitions)
    with engine_for(*args) as engine:
        result = scan(engine, game, ranked=True)
    catalog = result["strategies" if kind == "strategy" else "castles"]
    return (
        catalog["mainTags"]["black"]["name"],
        [e["name"] for e in catalog["events"] if e["side"] == "black"],
        [e["name"] for e in catalog["rankedTags"]["black"]],
    )


def test_a_refinement_supersedes_its_target():
    definitions = [define("A", R6), define("B", R6, "refines: A")]
    assert tags(definitions, "2h6h") == ("B", ["B", "A"], ["B"])


def test_role_beats_refines_depth():
    definitions = [
        define("基", "role: motif", R6),
        define("深", "role: motif", "refines: 基", R6),
        define("戦", R6),
    ]
    assert tags(definitions, "2h6h")[2] == ["戦", "深"]


def test_an_earlier_ply_wins_and_the_id_breaks_ties():
    late_first = [define("後", R6), define("先", cells={"76": "P"})]
    assert tags(late_first, "7g7f 3c3d 2h6h")[0] == "先"
    tied = [define("一", "id: b-second", R6), define("二", "id: a-first", R6)]
    assert tags(tied, "2h6h")[2] == ["二", "一"]


def test_castle_roles_are_ranked():
    wall = "where: G in file 7"
    definitions = [
        define("代", "role: fallback", wall),
        define("途", "role: transitional", wall),
        define("完", wall),
    ]
    assert tags(definitions, "6i7h", "castle")[2] == ["完", "途", "代"]


def test_groups_never_establish():
    definitions = [define("分類", "group: true"), define("A", R6, "belongs_to: 分類")]
    assert tags(definitions, "2h6h")[1] == ["A"]


# --- inspect_progress ------------------------------------------------------


def inspect(definitions, game="", side="black", ply=None, **options):
    with engine_for(definitions) as engine:
        played = moves(game)
        at = len(played) if ply is None else ply
        return engine.inspect_progress(played, at, side, **options)


def test_one_away_report():
    assert inspect([define("甲", R6)]) == [
        {
            "defId": 0,
            "kind": "strategy",
            "id": "甲",
            "name": "甲",
            "variantIndex": 0,
            "matchedCount": 0,
            "totalCount": 1,
            "oneAway": True,
            "missing": [{"kind": "region", "regionIndex": 0}],
        }
    ]


def test_a_satisfied_or_distant_variant_is_not_one_away():
    [done] = inspect([define("甲", R6)], "2h6h")
    assert (done["matchedCount"], done["oneAway"], done["missing"]) == (1, False, [])
    [far] = inspect([define("甲", cells={"76": "P", "26": "P"})])
    assert (far["totalCount"], far["oneAway"], len(far["missing"])) == (2, False, 2)


def test_a_missing_cell_is_rotated_for_white():
    definition = define("甲", cells={"76": "P"})
    [black] = inspect([definition])
    assert black["missing"] == [
        {
            "kind": "cell",
            "square": {"file": 7, "rank": 6},
            "expected": {"kind": "pieces", "owner": "self", "pieces": ["P"], "negated": False},
            "notDropped": False,
        }
    ]
    [white] = inspect([definition], "7g7f", "white")
    assert white["missing"][0]["square"] == {"file": 3, "rank": 4}


def test_missing_hand_prerequisite_and_history():
    [hand] = inspect([define("甲", "hand: P*2")])
    needed = {"kind": "hand", "owner": "self", "piece": "P", "need": 2, "have": 0}
    assert hand["missing"] == [needed]
    child = define("子", "requires: 親, opponent.親, any.親")
    reports = inspect([define("親", R6), child])
    assert [(m["kind"], m["side"]) for m in reports[1]["missing"]] == [
        ("prerequisite", "black"),
        ("prerequisite", "white"),
        ("prerequisite", "any"),
    ]
    history = define(
        "甲",
        "ply: min 9",
        "igyoku: false",
        "bishop_exchange: any",
        "unmoved: R 28",
        "path: R 58",
        "finish: 58 > 68",
    )
    [report] = inspect([history], "2h6h")
    assert [m["kind"] for m in report["missing"]] == [
        "ply",
        "finish",
        "unmoved",
        "path",
        "igyoku",
        "bishop_exchange",
    ]


def test_exclude_and_earlier_plies():
    definitions = [define("甲", R6), define("乙", "where: R in file 5")]
    assert [r["name"] for r in inspect(definitions, exclude=[0])] == ["乙"]
    assert inspect(definitions, exclude=(0, 1)) == []
    assert inspect(definitions, "2h6h 3c3d", ply=0)[0]["matchedCount"] == 0
    assert inspect(definitions, "2h6h 3c3d", ply=1)[0]["matchedCount"] == 1


@pytest.mark.parametrize("ply", [-1, 1.5, 0x10000, 0x100000000, True, None, "1"])
def test_a_bad_ply_is_refused_before_ctypes_truncates_it(ply):
    with engine_for([define("甲", R6)]) as engine, pytest.raises(V2Error, match="out of range"):
        engine.inspect_progress(["2h6h"], ply, "black")


def test_bad_side_exclude_and_unreachable_ply():
    with engine_for([define("甲", R6)]) as engine:
        with pytest.raises(V2Error, match="side must be"):
            engine.inspect_progress([], 0, "gote")
        with pytest.raises(V2Error):
            engine.inspect_progress([], 0, "black", exclude=[-1])
        with pytest.raises(V2Error, match="only 1 legal plies"):
            engine.inspect_progress(["2h6h"], 2, "black")
        with pytest.raises(V2Error, match="wrong type"):
            engine.scan_games([], mover_only="yes")


# --- engine lifecycle, batches, threads ------------------------------------


@pytest.mark.parametrize("as_ir", [False, True], ids=["text", "ir"])
def test_definitions_number_castles_before_strategies(as_ir):
    castles, strategies = (catalog_ir(BOXED), catalog_ir(RANGING)) if as_ir else (BOXED, RANGING)
    with V2Engine(castles, strategies) as engine:
        assert engine.definitions == (
            {"defId": 0, "kind": "castle", "id": "左の玉", "name": "左の玉"},
            {"defId": 1, "kind": "strategy", "id": "四間飛車", "name": "四間飛車"},
        )
        assert engine.scan_game(["2h6h"])["strategies"]["events"][0]["defId"] == 1


def test_the_context_manager_closes_even_on_error():
    with pytest.raises(RuntimeError, match="boom"), V2Engine(BOXED, RANGING) as engine:
        raise RuntimeError("boom")
    assert engine.closed
    engine.close()
    assert engine.definitions == ()
    for call in (
        lambda: engine.scan_games([]),
        lambda: engine.scan_game(["2h6h"]),
        lambda: engine.inspect_progress([], 0, "black"),
        lambda: engine.compile(BOXED, RANGING),
        engine.__enter__,
    ):
        with pytest.raises(V2Error, match="closed"):
            call()


def test_recompile_replaces_only_on_success():
    with V2Engine(BOXED, RANGING) as engine:
        with pytest.raises(V2CompileError):
            engine.compile("nonsense", RANGING)
        assert len(engine.scan_game(["2h6h"])["strategies"]["events"]) == 1
        engine.compile(BOXED, source("strategy", [define("中飛車", "where: R in file 5")]))
        assert engine.scan_game(["2h6h"])["strategies"]["events"] == []
        assert engine.scan_game(["2h5h"])["strategies"]["events"][0]["name"] == "中飛車"


def test_errors_in_both_catalogs_are_reported_together():
    with pytest.raises(V2CompileError) as caught:
        V2Engine("nonsense", "nonsense")
    assert len([d for d in caught.value.diagnostics if d["code"] == "E000"]) >= 2


def test_a_closed_engine_never_reaches_a_reused_handle():
    old = V2Engine(BOXED, RANGING)
    old.close()
    with V2Engine(BOXED, source("strategy", [define("中飛車", "where: R in file 5")])) as fresh:
        with pytest.raises(V2Error, match="closed"):
            old.scan_game(["2h5h"])
        old.close()
        assert len(fresh.scan_game(["2h5h"])["strategies"]["events"]) == 1


BATCH = [
    moves("2h6h 3c3d 7g7f"),
    moves("7g7f 8b4b 2g2f"),
    moves("5i6h 3c3d"),
    [],
    moves("7g7f 7g7f 2h6h"),
]


@pytest.mark.parametrize("count", [0, 1, 10, 1000, 2501])
def test_batches_match_single_scans(count):
    with V2Engine(BOXED, RANGING) as engine:
        single = [engine.scan_game(game) for game in BATCH]
        found = engine.scan_games(BATCH[i % len(BATCH)] for i in range(count))["games"]
        assert found == [single[i % len(BATCH)] for i in range(count)]


def test_illegal_moves_empty_games_and_optional_ranking():
    with V2Engine(BOXED, RANGING) as engine:
        games = [BATCH[4], moves("2h6h xx 3c3d"), ["9z9z"]]
        assert [g["legalPlies"] for g in engine.scan_games(games)["games"]] == [1, 1, 0]
        empty = {"events": [], "mainTags": {"black": None, "white": None}}
        assert engine.scan_game([]) == {"legalPlies": 0, "castles": empty, "strategies": empty}
        assert "rankedTags" not in engine.scan_game(["2h6h"])["strategies"]


def test_an_engine_is_bound_to_its_thread():
    """The same handle number exists on every thread, so sharing must fail loudly."""
    with V2Engine(BOXED, RANGING) as engine, ThreadPoolExecutor(max_workers=1) as pool:
        other = pool.submit(V2Engine, BOXED, RANGING).result()
        for call in (lambda: engine.scan_game(["2h6h"]), engine.close):
            with pytest.raises(V2Error, match="thread"):
                pool.submit(call).result()
        with pytest.raises(V2Error, match="thread"):
            other.scan_game(["2h6h"])
        pool.submit(other.close).result()
        assert not engine.closed
        assert len(engine.scan_game(["2h6h"])["strategies"]["events"]) == 1


def test_concurrent_threads_keep_their_own_engines_and_output():
    barrier = threading.Barrier(4)

    def work(file: int) -> None:
        definition = define(f"筋{file}", f"where: R in file {file}")
        barrier.wait(timeout=30)
        for _ in range(50):
            with engine_for([definition]) as engine:
                events = engine.scan_game([f"2h{file}h"])["strategies"]["events"]
                assert [e["name"] for e in events] == [f"筋{file}"]
            text = source("strategy", [definition])
            assert td.format_v2(catalog_ir(text)) == text

    with ThreadPoolExecutor(max_workers=4) as pool:
        list(pool.map(work, [3, 4, 5, 6]))


class Interrupted:
    """The library, running ``inside`` between a call and the copy of its output."""

    def __init__(self, inside) -> None:
        self._library = native._library()
        self._inside = inside

    def __getattr__(self, name: str):
        if name == "v2_out_ptr":
            self._inside()
        return getattr(self._library, name)


def test_a_same_thread_reentry_is_refused(monkeypatch):
    refused: list[str] = []
    ir = catalog_ir(source("strategy", [define("甲", R6)]))

    with V2Engine(BOXED, RANGING) as engine:
        expected = engine.scan_game(["2h6h"])

        def reenter() -> None:
            for call in (lambda: td.format_v2(ir), lambda: engine.scan_game([]), engine.close):
                with pytest.raises(V2Error, match="re-entered") as caught:
                    call()
                refused.append(str(caught.value))

        library = Interrupted(reenter)
        monkeypatch.setattr(native, "_library", lambda: library)
        assert engine.scan_game(["2h6h"]) == expected
        assert len(refused) == 3
        monkeypatch.undo()
        assert not engine.closed
        assert engine.scan_game(["2h6h"]) == expected


def test_an_interrupted_call_releases_the_thread(monkeypatch):
    def fail() -> None:
        raise KeyboardInterrupt

    library = Interrupted(fail)
    with V2Engine(BOXED, RANGING) as engine:
        monkeypatch.setattr(native, "_library", lambda: library)
        with pytest.raises(KeyboardInterrupt):
            engine.scan_game(["2h6h"])
        monkeypatch.undo()
        assert len(engine.scan_game(["2h6h"])["strategies"]["events"]) == 1


def test_another_thread_may_call_during_a_call(monkeypatch):
    text = source("strategy", [define("甲", R6)])
    ir = catalog_ir(text)
    found: list[str] = []
    real = native._library()

    def elsewhere() -> None:
        monkeypatch.setattr(native, "_library", lambda: real)
        with ThreadPoolExecutor(max_workers=1) as pool:
            found.append(pool.submit(td.format_v2, ir).result(timeout=30))

    with V2Engine(BOXED, RANGING) as engine:
        library = Interrupted(elsewhere)
        monkeypatch.setattr(native, "_library", lambda: library)
        assert len(engine.scan_game(["2h6h"])["strategies"]["events"]) == 1
    assert found == [text]
