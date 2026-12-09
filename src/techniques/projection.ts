import type { PieceType } from 'tsshogi'
import type { CallExpr, Expr, ExprArg } from './ast.ts'
import { DIRECTION_OFFSETS, resolvePieceSetSymbol, SQUARE_OFFSETS } from './symbols.ts'

export interface BoardSquare {
  readonly file: number
  readonly rank: number
}

export type PositionPhase = 'before' | 'after'
export type SideRef = 'self' | 'enemy'

export interface ExprLiteral {
  readonly call: CallExpr
  readonly negated: boolean
}

export const MAX_TERMS = 16

interface Dnf {
  readonly terms: readonly (readonly ExprLiteral[])[]
  readonly truncated: boolean
}

const dnfOf = (expr: Expr, negated: boolean, limit: number): Dnf => {
  if (expr.type === 'call') return { terms: [[{ call: expr, negated }]], truncated: false }
  if (expr.type === 'not') return dnfOf(expr.operand, !negated, limit)

  const asOr = negated ? expr.type === 'and' : expr.type === 'or'
  const parts = expr.operands.map((operand) => dnfOf(operand, negated, limit))
  const inherited = parts.some((part) => part.truncated)

  if (asOr) {
    const terms = parts.flatMap((part) => part.terms)
    if (terms.length > limit) return { terms: terms.slice(0, limit), truncated: true }
    return { terms, truncated: inherited }
  }

  return parts.reduce<Dnf>(
    (left, part) => {
      const product = left.terms.flatMap((first) =>
        part.terms.map((second) => [...first, ...second]),
      )
      const truncated = left.truncated || part.truncated || product.length > limit
      return { terms: product.slice(0, limit), truncated }
    },
    { terms: [[]], truncated: inherited },
  )
}

export const dnfTerms = (expr: Expr, limit: number = MAX_TERMS): Dnf => dnfOf(expr, false, limit)

export type AnchorNote =
  | { readonly kind: 'piece'; readonly pieceSet: string }
  | { readonly kind: 'captured'; readonly pieceSet: string }
  | { readonly kind: 'dropped' }
  | { readonly kind: 'moved' }
  | { readonly kind: 'promoted' }

export type SquareNote =
  | {
      readonly kind: 'piece'
      readonly phase: PositionPhase
      readonly side: SideRef
      readonly pieceSet: string
    }
  | { readonly kind: 'vacant'; readonly phase: PositionPhase }
  | {
      readonly kind: 'attackers'
      readonly phase: PositionPhase
      readonly side: SideRef
      readonly count: number
    }
  | {
      readonly kind: 'attackedBy'
      readonly phase: PositionPhase
      readonly side: SideRef
      readonly pieceSet: string
    }
  | { readonly kind: 'attackWin'; readonly phase: PositionPhase; readonly side: SideRef }
  | { readonly kind: 'see'; readonly phase: PositionPhase; readonly side: SideRef }
  | { readonly kind: 'seeNonNegative'; readonly phase: PositionPhase; readonly side: SideRef }
  | {
      readonly kind: 'seeGainGe'
      readonly phase: PositionPhase
      readonly side: SideRef
      readonly piece: string
    }
  | { readonly kind: 'attackedByMove'; readonly phase: PositionPhase }
  | { readonly kind: 'prevTo'; readonly offset: number }

export interface AnchorPlacement {
  readonly note: AnchorNote
  readonly negated: boolean
}

export interface SquarePlacement {
  readonly square: BoardSquare
  readonly symbol: string
  readonly note: SquareNote
  readonly negated: boolean
}

export interface RayPlacement {
  readonly direction: string
  readonly phase: PositionPhase
  readonly side: SideRef
  readonly pieceSet: string
  readonly minDistance: number | null
  readonly negated: boolean
}

export interface RegionPlacement {
  readonly kind: 'camp' | 'rank' | 'file' | 'fileFull'
  readonly squares: readonly BoardSquare[]
  readonly symbol: string | null
  readonly detail: string | number
  readonly negated: boolean
}

export type GhostPlacement =
  | {
      readonly kind: 'kingOffset'
      readonly squares: readonly BoardSquare[]
      readonly dx: number
      readonly dy: number
      readonly negated: boolean
    }
  | {
      readonly kind: 'kingWithin'
      readonly squares: readonly BoardSquare[]
      readonly distance: number
      readonly negated: boolean
    }

export interface SquareConflict {
  readonly square: BoardSquare
  readonly phase: PositionPhase
  readonly reason: 'vacantAndPiece' | 'disjointPieces' | 'bothSides'
}

export interface TermProjection {
  readonly anchor: BoardSquare
  readonly anchorFixed: { readonly file: boolean; readonly rank: boolean }
  readonly anchorNotes: readonly AnchorPlacement[]
  readonly squares: readonly SquarePlacement[]
  readonly rays: readonly RayPlacement[]
  readonly regions: readonly RegionPlacement[]
  readonly ghosts: readonly GhostPlacement[]
  readonly offBoard: readonly ExprLiteral[]
  readonly outOfBoard: readonly { readonly literal: ExprLiteral; readonly symbol: string }[]
  readonly conflicts: readonly SquareConflict[]
  readonly unsatisfiable: boolean
  readonly literalCount: number
}

export type ProjectionKind = 'anchor' | 'square' | 'ray' | 'region' | 'ghost' | 'offBoard'

export const PROJECTION_KINDS: Record<string, ProjectionKind> = {
  piece: 'anchor',
  dropped: 'anchor',
  moved: 'anchor',
  promoted: 'anchor',
  captured: 'anchor',
  piece_at: 'square',
  vacant: 'square',
  attacks_ge: 'square',
  attacked_by: 'square',
  attacks_win: 'square',
  see_positive: 'square',
  see_non_negative: 'square',
  see_gain_ge: 'square',
  trapped_piece: 'offBoard',
  attacks_from_move: 'square',
  attacks: 'offBoard',
  attacks_piece: 'offBoard',
  prev_to_is: 'square',
  ray_first: 'ray',
  ray_first_far: 'ray',
  ray_first_free: 'ray',
  zone: 'region',
  on_rank: 'region',
  on_file: 'region',
  on_file_rel: 'region',
  file_full: 'region',
  king_offset: 'ghost',
  king_within: 'ghost',
  same_file: 'offBoard',
  hand_ge: 'offBoard',
  board_count_ge: 'offBoard',
  retreated: 'offBoard',
  advanced: 'offBoard',
  checked: 'offBoard',
  technique: 'offBoard',
  prev_by: 'offBoard',
  prev_piece: 'offBoard',
  prev_dropped: 'offBoard',
  prev_captured: 'offBoard',
  prev_to_equals: 'offBoard',
  prev_to_same_file: 'offBoard',
  targets_ge: 'offBoard',
  pins_to_king: 'offBoard',
  skewer_ge: 'offBoard',
  lone_king: 'offBoard',
  king_piece_close: 'offBoard',
  next_knight_check: 'offBoard',
  long_check_gap: 'offBoard',
  blocks_long_check: 'offBoard',
}

const ident = (arg: ExprArg | undefined): string => (typeof arg === 'string' ? arg : '')
const integer = (arg: ExprArg | undefined): number => (typeof arg === 'number' ? arg : 0)
const phaseOf = (arg: ExprArg | undefined): PositionPhase =>
  ident(arg) === 'BEFORE' ? 'before' : 'after'
const sideOf = (arg: ExprArg | undefined): SideRef => (ident(arg) === 'ENEMY' ? 'enemy' : 'self')
const onBoard = (square: BoardSquare): boolean =>
  square.file >= 1 && square.file <= 9 && square.rank >= 1 && square.rank <= 9
const clamp = (value: number): number => Math.min(9, Math.max(1, value))
const RANKS = [1, 2, 3, 4, 5, 6, 7, 8, 9]
const rankSquares = (rank: number): BoardSquare[] => RANKS.map((file) => ({ file, rank }))
const fileSquares = (file: number): BoardSquare[] => RANKS.map((rank) => ({ file, rank }))

type SquareResolution =
  | { readonly kind: 'square'; readonly square: BoardSquare }
  | { readonly kind: 'outOfBoard' }
  | { readonly kind: 'indefinite' }

const resolveSquare = (symbol: string, anchor: BoardSquare): SquareResolution => {
  if (symbol === 'BOTTOM_OF_MOVE') {
    return { kind: 'square', square: { file: anchor.file, rank: 9 } }
  }
  const offset = SQUARE_OFFSETS[symbol]
  if (offset === undefined) return { kind: 'indefinite' }
  const square = { file: anchor.file + offset.left, rank: anchor.rank - offset.forward }
  return onBoard(square) ? { kind: 'square', square } : { kind: 'outOfBoard' }
}

const deriveAnchor = (
  term: readonly ExprLiteral[],
): { anchor: BoardSquare; fixed: { file: boolean; rank: boolean } } => {
  const pinned = term.filter(
    (literal) => !literal.negated && ident(literal.call.args[0]) === 'MOVE_TO',
  )
  const byFile = pinned.find(
    (literal) => literal.call.name === 'on_file' || literal.call.name === 'on_file_rel',
  )
  const byRank = pinned.find((literal) => literal.call.name === 'on_rank')
  const byZone = pinned.find((literal) => literal.call.name === 'zone')

  const file = byFile === undefined ? null : clamp(integer(byFile.call.args[1]))
  const rank =
    byRank !== undefined
      ? clamp(integer(byRank.call.args[1]))
      : byZone === undefined
        ? null
        : ident(byZone.call.args[1]) === 'ENEMY_CAMP'
          ? 3
          : 7

  return {
    anchor: { file: file ?? 5, rank: rank ?? 5 },
    fixed: { file: file !== null, rank: rank !== null },
  }
}

const anchorNoteOf = (call: CallExpr): AnchorNote | null => {
  switch (call.name) {
    case 'piece':
      return { kind: 'piece', pieceSet: ident(call.args[0]) }
    case 'captured':
      return { kind: 'captured', pieceSet: ident(call.args[0]) }
    case 'dropped':
      return { kind: 'dropped' }
    case 'moved':
      return { kind: 'moved' }
    case 'promoted':
      return { kind: 'promoted' }
    default:
      return null
  }
}

const squareNoteOf = (call: CallExpr): { symbol: string; note: SquareNote } | null => {
  const args = call.args
  switch (call.name) {
    case 'piece_at':
      return {
        symbol: ident(args[1]),
        note: {
          kind: 'piece',
          phase: phaseOf(args[0]),
          side: sideOf(args[2]),
          pieceSet: ident(args[3]),
        },
      }
    case 'vacant':
      return { symbol: ident(args[1]), note: { kind: 'vacant', phase: phaseOf(args[0]) } }
    case 'attacks_ge':
      return {
        symbol: ident(args[1]),
        note: {
          kind: 'attackers',
          phase: phaseOf(args[0]),
          side: sideOf(args[2]),
          count: integer(args[3]),
        },
      }
    case 'attacked_by':
      return {
        symbol: ident(args[1]),
        note: {
          kind: 'attackedBy',
          phase: phaseOf(args[0]),
          side: sideOf(args[2]),
          pieceSet: ident(args[3]),
        },
      }
    case 'attacks_win':
      return {
        symbol: ident(args[1]),
        note: { kind: 'attackWin', phase: phaseOf(args[0]), side: sideOf(args[2]) },
      }
    case 'see_positive':
      return {
        symbol: ident(args[1]),
        note: { kind: 'see', phase: phaseOf(args[0]), side: sideOf(args[2]) },
      }
    case 'see_non_negative':
      return {
        symbol: ident(args[1]),
        note: { kind: 'seeNonNegative', phase: phaseOf(args[0]), side: sideOf(args[2]) },
      }
    case 'see_gain_ge':
      return {
        symbol: ident(args[1]),
        note: {
          kind: 'seeGainGe',
          phase: phaseOf(args[0]),
          side: sideOf(args[2]),
          piece: ident(args[3]),
        },
      }
    case 'attacks_from_move':
      return { symbol: ident(args[1]), note: { kind: 'attackedByMove', phase: phaseOf(args[0]) } }
    case 'prev_to_is':
      return { symbol: ident(args[1]), note: { kind: 'prevTo', offset: integer(args[0]) } }
    default:
      return null
  }
}

type Projected =
  | { readonly kind: 'anchor'; readonly placement: AnchorPlacement }
  | { readonly kind: 'square'; readonly placement: SquarePlacement }
  | { readonly kind: 'ray'; readonly placement: RayPlacement }
  | { readonly kind: 'region'; readonly placement: RegionPlacement }
  | { readonly kind: 'ghost'; readonly placement: GhostPlacement }
  | { readonly kind: 'offBoard' }
  | { readonly kind: 'outOfBoard'; readonly symbol: string }

const projectSquareLiteral = (literal: ExprLiteral, anchor: BoardSquare): Projected => {
  const resolved = squareNoteOf(literal.call)
  if (resolved === null) return { kind: 'offBoard' }
  const target = resolveSquare(resolved.symbol, anchor)
  if (target.kind === 'indefinite') return { kind: 'offBoard' }
  if (target.kind === 'outOfBoard') return { kind: 'outOfBoard', symbol: resolved.symbol }
  return {
    kind: 'square',
    placement: {
      square: target.square,
      symbol: resolved.symbol,
      note: resolved.note,
      negated: literal.negated,
    },
  }
}

const projectRegionLiteral = (literal: ExprLiteral, anchor: BoardSquare): Projected => {
  const call = literal.call
  const negated = literal.negated
  if (call.name === 'file_full') {
    return {
      kind: 'region',
      placement: {
        kind: 'fileFull',
        squares: fileSquares(anchor.file),
        symbol: null,
        detail: anchor.file,
        negated,
      },
    }
  }
  const symbol = ident(call.args[0])
  if (call.name === 'zone') {
    const camp = ident(call.args[1])
    const ranks = camp === 'ENEMY_CAMP' ? [1, 2, 3] : [7, 8, 9]
    return {
      kind: 'region',
      placement: {
        kind: 'camp',
        squares: ranks.flatMap(rankSquares),
        symbol,
        detail: camp,
        negated,
      },
    }
  }
  if (call.name === 'on_rank') {
    const rank = clamp(integer(call.args[1]))
    return {
      kind: 'region',
      placement: { kind: 'rank', squares: rankSquares(rank), symbol, detail: rank, negated },
    }
  }
  const file = clamp(integer(call.args[1]))
  return {
    kind: 'region',
    placement: { kind: 'file', squares: fileSquares(file), symbol, detail: file, negated },
  }
}

const projectGhostLiteral = (literal: ExprLiteral, anchor: BoardSquare): Projected => {
  const call = literal.call
  if (call.name === 'king_offset') {
    const dx = integer(call.args[1])
    const dy = integer(call.args[2])
    const rank = anchor.rank - dy
    const files = dx === 0 ? [anchor.file] : [anchor.file - dx, anchor.file + dx]
    const squares = files.map((file) => ({ file, rank })).filter(onBoard)
    if (squares.length === 0) return { kind: 'outOfBoard', symbol: 'ENEMY_KING' }
    return {
      kind: 'ghost',
      placement: { kind: 'kingOffset', squares, dx, dy, negated: literal.negated },
    }
  }
  const distance = integer(call.args[1])
  const squares = RANKS.flatMap((file) =>
    RANKS.map((rank) => ({ file, rank })).filter(
      (square) =>
        Math.max(Math.abs(square.file - anchor.file), Math.abs(square.rank - anchor.rank)) <=
          distance && !(square.file === anchor.file && square.rank === anchor.rank),
    ),
  )
  return {
    kind: 'ghost',
    placement: { kind: 'kingWithin', squares, distance, negated: literal.negated },
  }
}

const projectLiteral = (literal: ExprLiteral, anchor: BoardSquare): Projected => {
  const kind = PROJECTION_KINDS[literal.call.name]
  switch (kind) {
    case 'anchor': {
      const note = anchorNoteOf(literal.call)
      return note === null
        ? { kind: 'offBoard' }
        : { kind: 'anchor', placement: { note, negated: literal.negated } }
    }
    case 'square':
      return projectSquareLiteral(literal, anchor)
    case 'ray': {
      const direction = ident(literal.call.args[1])
      if (DIRECTION_OFFSETS[direction] === undefined) return { kind: 'offBoard' }
      return {
        kind: 'ray',
        placement: {
          direction,
          phase: phaseOf(literal.call.args[0]),
          side: sideOf(literal.call.args[2]),
          pieceSet: ident(literal.call.args[3]),
          minDistance: literal.call.name === 'ray_first_far' ? integer(literal.call.args[4]) : null,
          negated: literal.negated,
        },
      }
    }
    case 'region':
      return projectRegionLiteral(literal, anchor)
    case 'ghost':
      return projectGhostLiteral(literal, anchor)
    default:
      return { kind: 'offBoard' }
  }
}

const pieceSetOrNull = (symbol: string): ReadonlySet<PieceType> | null => {
  try {
    return resolvePieceSetSymbol(symbol)
  } catch {
    return null
  }
}

const disjoint = (first: string, second: string): boolean => {
  const left = pieceSetOrNull(first)
  const right = pieceSetOrNull(second)
  if (left === null || right === null) return false
  return [...left].every((piece) => !right.has(piece))
}

const phaseOfNote = (note: SquareNote): PositionPhase =>
  note.kind === 'prevTo' ? 'after' : note.phase

const conflictsOf = (squares: readonly SquarePlacement[]): SquareConflict[] => {
  const groups = new Map<string, SquarePlacement[]>()
  for (const placement of squares.filter((entry) => !entry.negated)) {
    const key = `${placement.square.file}:${placement.square.rank}:${phaseOfNote(placement.note)}`
    groups.set(key, [...(groups.get(key) ?? []), placement])
  }
  return [...groups.values()].flatMap((group): SquareConflict[] => {
    const first = group[0]
    if (first === undefined) return []
    const base = { square: first.square, phase: phaseOfNote(first.note) }
    const pieces = group.flatMap((entry) => (entry.note.kind === 'piece' ? [entry.note] : []))
    const head = pieces[0]
    if (group.some((entry) => entry.note.kind === 'vacant') && head !== undefined) {
      return [{ ...base, reason: 'vacantAndPiece' }]
    }
    if (head !== undefined && pieces.some((note) => note.side !== head.side)) {
      return [{ ...base, reason: 'bothSides' }]
    }
    const clash = pieces.some((note, index) =>
      pieces.slice(index + 1).some((other) => disjoint(note.pieceSet, other.pieceSet)),
    )
    return clash ? [{ ...base, reason: 'disjointPieces' }] : []
  })
}

const signatureOf = (literal: ExprLiteral): string =>
  `${literal.call.name}(${literal.call.args.join(',')})`

const isUnsatisfiable = (term: readonly ExprLiteral[]): boolean => {
  const positive = new Set(term.filter((entry) => !entry.negated).map(signatureOf))
  return term.some((entry) => entry.negated && positive.has(signatureOf(entry)))
}

export const projectTerm = (term: readonly ExprLiteral[]): TermProjection => {
  const { anchor, fixed } = deriveAnchor(term)
  const projected = term.map((literal) => ({ literal, result: projectLiteral(literal, anchor) }))
  const pick = <T>(kind: Projected['kind'], take: (result: Projected) => T[]): T[] =>
    projected.filter((entry) => entry.result.kind === kind).flatMap((entry) => take(entry.result))

  const squares = pick<SquarePlacement>('square', (result) =>
    result.kind === 'square' ? [result.placement] : [],
  )

  return {
    anchor,
    anchorFixed: fixed,
    anchorNotes: pick<AnchorPlacement>('anchor', (result) =>
      result.kind === 'anchor' ? [result.placement] : [],
    ),
    squares,
    rays: pick<RayPlacement>('ray', (result) => (result.kind === 'ray' ? [result.placement] : [])),
    regions: pick<RegionPlacement>('region', (result) =>
      result.kind === 'region' ? [result.placement] : [],
    ),
    ghosts: pick<GhostPlacement>('ghost', (result) =>
      result.kind === 'ghost' ? [result.placement] : [],
    ),
    offBoard: projected
      .filter((entry) => entry.result.kind === 'offBoard')
      .map((entry) => entry.literal),
    outOfBoard: projected.flatMap((entry) =>
      entry.result.kind === 'outOfBoard'
        ? [{ literal: entry.literal, symbol: entry.result.symbol }]
        : [],
    ),
    conflicts: conflictsOf(squares),
    unsatisfiable: isUnsatisfiable(term),
    literalCount: term.length,
  }
}

export interface TechniqueProjection {
  readonly terms: readonly TermProjection[]
  readonly truncated: boolean
}

export const projectTechnique = (expr: Expr, limit: number = MAX_TERMS): TechniqueProjection => {
  const dnf = dnfTerms(expr, limit)
  return { terms: dnf.terms.map(projectTerm), truncated: dnf.truncated }
}
