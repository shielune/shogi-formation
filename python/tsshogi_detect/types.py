"""Shapes of the JSON written by ``rust/src/v2/wasm_api.rs``.

The keys stay camelCase, exactly as in the TS SDK (``src/v2/types.ts``). The IR
and the missing conditions are tagged unions described in ``docs/dsl-v2.md``
§4.1, so they are left as plain dictionaries.
"""

from __future__ import annotations

from typing import Any, Literal, NotRequired, TypedDict

CatalogKind = Literal["castle", "strategy"]
Side = Literal["black", "white"]

CatalogIR = dict[str, Any]
EntryIR = dict[str, Any]
MissingCondition = dict[str, Any]


class DiagnosticSpan(TypedDict):
    line: int
    column: int
    length: int


class Diagnostic(TypedDict):
    code: str
    severity: Literal["error", "warning"]
    catalog: CatalogKind | None
    definition: str | None
    variant: str | None
    span: DiagnosticSpan | None
    message: str


class ParseResult(TypedDict):
    ir: dict[str, Any] | None
    diagnostics: list[Diagnostic]


class Advisory(TypedDict):
    kind: str
    definition: str
    line: int
    message: str


class MigrationResult(TypedDict):
    ir: CatalogIR | None
    advisories: list[Advisory]
    diagnostics: list[Diagnostic]


class Definition(TypedDict):
    defId: int
    kind: CatalogKind
    id: str
    name: str


class DetectionEvent(Definition):
    side: Side
    ply: int
    variantIndex: int


class CatalogScan(TypedDict):
    events: list[DetectionEvent]
    mainTags: dict[Side, DetectionEvent | None]
    rankedTags: NotRequired[dict[Side, list[DetectionEvent]]]


class GameResult(TypedDict):
    legalPlies: int
    castles: CatalogScan
    strategies: CatalogScan


class ScanResult(TypedDict):
    games: list[GameResult]


class ProgressReport(Definition):
    variantIndex: int
    matchedCount: int
    totalCount: int
    oneAway: bool
    missing: list[MissingCondition]
