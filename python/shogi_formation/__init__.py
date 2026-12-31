"""Definition DSL v2 of ``shogi-formation``, backed by the native Rust core.

::

    from shogi_formation import V2Engine

    with V2Engine(castles, strategies) as engine:
        game = engine.scan_game(["2h6h", "3c3d"])
"""

from .native import (
    V2CompileError,
    V2Engine,
    V2Error,
    V2LibraryError,
    encode_games,
    find_library,
    format_v2,
    parse_and_validate_v2_catalog,
    parse_and_validate_v2_single,
    parse_v1_to_ir,
    validate_linked_ir,
)
from .types import (
    Advisory,
    CatalogIR,
    CatalogKind,
    CatalogScan,
    Definition,
    DetectionEvent,
    Diagnostic,
    DiagnosticSpan,
    EntryIR,
    GameResult,
    MigrationResult,
    MissingCondition,
    ParseResult,
    ProgressReport,
    ScanResult,
    Side,
)

__all__ = [
    "Advisory",
    "CatalogIR",
    "CatalogKind",
    "CatalogScan",
    "Definition",
    "DetectionEvent",
    "Diagnostic",
    "DiagnosticSpan",
    "EntryIR",
    "GameResult",
    "MigrationResult",
    "MissingCondition",
    "ParseResult",
    "ProgressReport",
    "ScanResult",
    "Side",
    "V2CompileError",
    "V2Engine",
    "V2Error",
    "V2LibraryError",
    "encode_games",
    "find_library",
    "format_v2",
    "parse_and_validate_v2_catalog",
    "parse_and_validate_v2_single",
    "parse_v1_to_ir",
    "validate_linked_ir",
]
