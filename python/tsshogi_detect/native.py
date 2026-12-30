"""``ctypes`` binding of the v2 C ABI exported by ``rust/src/v2/wasm_api.rs``.

All matching happens in Rust; this module only moves UTF-8 text, JSON and move
bytes across the boundary.

The library keeps both its engines and its output buffer in thread-local
storage. The module functions can therefore be called from any thread, but a
:class:`V2Engine` must be used and closed on the thread that created it: the same
handle number names a different engine on another thread.
"""

from __future__ import annotations

import ctypes
import json
import os
import struct
import sys
import threading
from collections.abc import Iterable, Iterator, Sequence
from contextlib import contextmanager
from functools import cache
from pathlib import Path
from types import TracebackType
from typing import Any, Self

from .types import (
    CatalogIR,
    CatalogKind,
    Definition,
    Diagnostic,
    EntryIR,
    GameResult,
    MigrationResult,
    ParseResult,
    ProgressReport,
    ScanResult,
    Side,
)

LIBRARY_ENV = "TSSHOGI_DETECT_LIB"
MOVE_BYTES = 5
# Games per native call, so that one output JSON does not grow without bound.
CHUNK_GAMES = 1000

_KIND_CODE: dict[str, int] = {"castle": 1, "strategy": 2}
_SIDE_CODE: dict[str, int] = {"black": 0, "white": 1}
_MAX_PLY = 0xFFFF


class V2Error(Exception):
    """A failed call (a misuse, not a mistake in a definition text)."""


class V2LibraryError(V2Error):
    """The native library was not found or is not usable."""


class V2CompileError(V2Error):
    """The catalogs did not compile. ``diagnostics`` includes the warnings."""

    def __init__(self, diagnostics: list[Diagnostic]) -> None:
        errors = [d for d in diagnostics if d["severity"] == "error"]
        message = f"failed to compile the v2 catalogs with {len(errors)} error(s)"
        if errors:
            first = errors[0]
            message += f": {first['code']} {first['definition'] or ''} {first['message']}"
        super().__init__(message)
        self.diagnostics = diagnostics


# --- library ---------------------------------------------------------------


def _library_names() -> tuple[str, ...]:
    if sys.platform == "darwin":
        return ("libtsshogi_detect_scan.dylib",)
    if sys.platform == "win32":
        return ("tsshogi_detect_scan.dll",)
    return ("libtsshogi_detect_scan.so",)


def find_library() -> Path:
    """``TSSHOGI_DETECT_LIB``, then the package directory, then the cargo build."""
    override = os.environ.get(LIBRARY_ENV)
    if override:
        path = Path(override).expanduser().resolve()
        if not path.is_file():
            raise V2LibraryError(f"{LIBRARY_ENV} points to a missing file: {path}")
        return path
    package = Path(__file__).resolve().parent
    directories = (package, package.parents[1] / "rust" / "target" / "release")
    candidates = [directory / name for directory in directories for name in _library_names()]
    for path in candidates:
        if path.is_file():
            return path
    searched = ", ".join(str(path) for path in candidates)
    raise V2LibraryError(
        f"the native library was not found (looked at {searched}); run "
        f"`cargo build --release --manifest-path rust/Cargo.toml` or set {LIBRARY_ENV}"
    )


@cache
def _library() -> ctypes.CDLL:
    """Load once. ``const u8 *`` inputs take ``bytes``; the length is passed with them."""
    path = find_library()
    text, size, u32 = ctypes.c_char_p, ctypes.c_size_t, ctypes.c_uint32
    signatures: dict[str, tuple[list[Any], Any]] = {
        "v2_parse_and_validate": ([text, size, u32], u32),
        "v2_format": ([text, size], u32),
        "v2_parse_v1_to_ir": ([text, size, u32], u32),
        "v2_compile_engine": ([text, size, text, size], u32),
        "v2_free_engine": ([u32], None),
        "v2_scan_games": ([u32, text, size, text, size, text, size], u32),
        "v2_inspect_progress": ([u32, text, size, u32, u32, text, size], u32),
        "v2_out_ptr": ([], ctypes.c_void_p),
        "v2_out_len": ([], size),
    }
    try:
        library = ctypes.CDLL(str(path))
        for name, (argtypes, restype) in signatures.items():
            function = getattr(library, name)
            function.argtypes = argtypes
            function.restype = restype
    except (OSError, AttributeError) as error:
        raise V2LibraryError(f"cannot use the native library {path}: {error}") from error
    return library


_thread_state = threading.local()


@contextmanager
def _exclusive() -> Iterator[ctypes.CDLL]:
    """Hold the library for one call and the copy of its output.

    Python can run other code on the same thread between the two (a signal handler,
    a finalizer, a trace function). A native call made there would replace the
    output buffer, so it is refused.
    """
    library = _library()
    if getattr(_thread_state, "busy", False):
        raise V2Error("the native library was re-entered on the same thread during a call")
    try:
        _thread_state.busy = True
        yield library
    finally:
        _thread_state.busy = False


def _call(name: str, *args: object) -> tuple[int, str]:
    """Call ``name`` and copy the output before any other call can replace it."""
    with _exclusive() as library:
        result = getattr(library, name)(*args)
        out = ctypes.string_at(library.v2_out_ptr(), library.v2_out_len())
    return result, out.decode("utf-8")


def _free(handle: int) -> None:
    """Free an engine. This clears the output buffer too, so it is guarded as well."""
    with _exclusive() as library:
        library.v2_free_engine(handle)


def _unwrap(status: int, out: str) -> Any:
    value = json.loads(out)
    if status != 0:
        raise V2Error(value["error"])
    return value


# --- encoding --------------------------------------------------------------


def _utf8(text: str) -> bytes:
    try:
        return text.encode("utf-8")
    except UnicodeEncodeError as error:
        raise V2Error(f"input is not valid Unicode: {error}") from error


def _json_bytes(value: object) -> bytes:
    return _utf8(json.dumps(value, ensure_ascii=False, separators=(",", ":")))


def _source_bytes(source: CatalogIR | str) -> bytes:
    return _utf8(source) if isinstance(source, str) else _json_bytes(source)


def _kind_code(kind: str) -> int:
    code = _KIND_CODE.get(kind)
    if code is None:
        raise V2Error(f"unknown catalog kind {kind!r}")
    return code


def _move_bytes(usi: str) -> bytes:
    """The first 5 UTF-16 units, 0-padded, >= 128 clamped to 0x7f (``encode.ts``)."""
    if usi.isascii():
        return usi[:MOVE_BYTES].encode("ascii").ljust(MOVE_BYTES, b"\0")
    wide = usi.encode("utf-16-le", "surrogatepass")
    units = struct.unpack(f"<{len(wide) // 2}H", wide)[:MOVE_BYTES]
    return bytes(min(unit, 0x7F) for unit in units).ljust(MOVE_BYTES, b"\0")


def encode_games(games: Sequence[Sequence[str]]) -> tuple[bytes, bytes]:
    """Return the move bytes and the little-endian ``u32`` game lengths."""
    moves: list[bytes] = []
    lengths: list[int] = []
    for game in games:
        if isinstance(game, str):
            raise TypeError("a game must be a sequence of USI moves, not a single string")
        before = len(moves)
        moves.extend(_move_bytes(usi) for usi in game)
        lengths.append(len(moves) - before)
    return b"".join(moves), struct.pack(f"<{len(lengths)}I", *lengths)


# --- texts and IR ----------------------------------------------------------


def _parse(dsl: str, kind: int) -> ParseResult:
    data = _utf8(dsl)
    return _unwrap(*_call("v2_parse_and_validate", data, len(data), kind))


def parse_and_validate_v2_catalog(dsl: str) -> ParseResult:
    """Read a catalog (v2 text or IR JSON). Mistakes come back as diagnostics."""
    return _parse(dsl, 0)


def parse_and_validate_v2_single(dsl: str, kind: CatalogKind) -> ParseResult:
    """Read one definition; relations to other definitions are not checked."""
    return _parse(dsl, _kind_code(kind))


def format_v2(ir: CatalogIR | EntryIR) -> str:
    """Write a catalog IR or a single entry IR as canonical v2 text."""
    data = _json_bytes(ir)
    status, out = _call("v2_format", data, len(data))
    if status != 0:  # on success the output is the text itself, not JSON
        _unwrap(status, out)
    return out


def parse_v1_to_ir(v1_dsl: str, kind: CatalogKind) -> MigrationResult:
    """Convert a v1 catalog text into v2 IR, with advisories for manual review."""
    code = _kind_code(kind)
    data = _utf8(v1_dsl)
    return _unwrap(*_call("v2_parse_v1_to_ir", data, len(data), code))


def _compile(castles: CatalogIR | str, strategies: CatalogIR | str) -> tuple[int, Any]:
    a, b = _source_bytes(castles), _source_bytes(strategies)
    handle, out = _call("v2_compile_engine", a, len(a), b, len(b))
    return handle, json.loads(out)


def validate_linked_ir(castles: CatalogIR, strategies: CatalogIR) -> list[Diagnostic]:
    """Validate both catalogs together (cross-catalog references and cycles)."""
    handle, out = _compile(castles, strategies)
    if handle != 0:
        _free(handle)
    return out["diagnostics"]


# --- engine ----------------------------------------------------------------


def _thread_token() -> object:
    """An object unique to the current thread (thread idents are reused)."""
    token = getattr(_thread_state, "token", None)
    if token is None:
        token = _thread_state.token = object()
    return token


class V2Engine:
    """A scanner linking a castle and a strategy catalog.

    Use it as a context manager, or call :meth:`close`. It belongs to the thread
    that created it; give each thread its own engine.
    """

    def __init__(self, castles: CatalogIR | str, strategies: CatalogIR | str) -> None:
        self._owner = _thread_token()
        self._handle = 0
        self._definitions: tuple[Definition, ...] = ()
        self._warnings: tuple[Diagnostic, ...] = ()
        self._closed = False
        self.compile(castles, strategies)

    def compile(self, castles: CatalogIR | str, strategies: CatalogIR | str) -> list[Diagnostic]:
        """Replace the catalogs and return the warnings.

        On :class:`V2CompileError` the previous catalogs stay loaded.
        """
        self._assert_usable()
        handle, out = _compile(castles, strategies)
        if handle == 0:
            raise V2CompileError(out["diagnostics"])
        if self._handle:
            _free(self._handle)
        self._handle = handle
        self._definitions = tuple(out["definitions"])
        self._warnings = tuple(out["diagnostics"])
        return list(self._warnings)

    @property
    def definitions(self) -> tuple[Definition, ...]:
        """The definitions in ``defId`` order: castles first, then strategies."""
        return self._definitions

    @property
    def warnings(self) -> tuple[Diagnostic, ...]:
        return self._warnings

    @property
    def closed(self) -> bool:
        return self._closed

    def scan_games(
        self,
        games: Iterable[Sequence[str]],
        mover_only: bool = True,
        ranked: bool = False,
    ) -> ScanResult:
        """Scan games of USI moves, each starting from the even-game position."""
        self._assert_usable()
        if isinstance(games, str):
            raise TypeError("games must be a sequence of games, not a string")
        games = list(games)
        options = _json_bytes({"moverOnly": mover_only, "ranked": ranked})
        results: list[GameResult] = []
        # Even with no game, call once so that bad options are still reported.
        for start in range(0, max(len(games), 1), CHUNK_GAMES):
            chunk = games[start : start + CHUNK_GAMES]
            moves, lengths = encode_games(chunk)
            out = _call(
                "v2_scan_games",
                self._handle,
                moves,
                len(moves),
                lengths,
                len(chunk),
                options,
                len(options),
            )
            results.extend(_unwrap(*out)["games"])
        return {"games": results}

    def scan_game(
        self,
        moves: Sequence[str],
        mover_only: bool = True,
        ranked: bool = False,
    ) -> GameResult:
        return self.scan_games([moves], mover_only=mover_only, ranked=ranked)["games"][0]

    def inspect_progress(
        self,
        moves: Sequence[str],
        ply: int,
        side: Side,
        mover_only: bool = True,
        exclude: Iterable[int] | None = None,
    ) -> list[ProgressReport]:
        """Report how far every variant is, seen by ``side`` after ``ply`` moves.

        ``exclude`` lists ``defId`` values to skip.
        """
        self._assert_usable()
        code = _SIDE_CODE.get(side)
        if code is None:
            raise V2Error(f'side must be "black" or "white", got {side!r}')
        # ctypes would silently truncate an out-of-range integer.
        if not isinstance(ply, int) or isinstance(ply, bool) or not 0 <= ply <= _MAX_PLY:
            raise V2Error(f"ply {ply!r} is out of range")
        encoded, _ = encode_games([moves])
        options = _json_bytes({"moverOnly": mover_only, "exclude": list(exclude or ())})
        return _unwrap(
            *_call(
                "v2_inspect_progress",
                self._handle,
                encoded,
                len(encoded),
                ply,
                code,
                options,
                len(options),
            )
        )

    def close(self) -> None:
        """Free the native engine. Safe to call more than once."""
        if self._closed:
            return
        self._assert_thread()
        _free(self._handle)
        self._handle = 0
        self._definitions = ()
        self._warnings = ()
        self._closed = True

    def __enter__(self) -> Self:
        self._assert_usable()
        return self

    def __exit__(
        self,
        exc_type: type[BaseException] | None,
        exc: BaseException | None,
        traceback: TracebackType | None,
    ) -> None:
        self.close()

    def _assert_thread(self) -> None:
        if self._owner is not _thread_token():
            raise V2Error("a V2Engine can only be used on the thread that created it")

    def _assert_usable(self) -> None:
        if self._closed:
            raise V2Error("this V2Engine was closed")
        self._assert_thread()
