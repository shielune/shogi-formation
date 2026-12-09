import {
  Color,
  Direction,
  type ImmutablePosition,
  PieceType,
  reverseColor,
  reverseDirection,
  Square,
} from 'tsshogi'
import { type EvaluationContext, ExpressionSemanticError } from './types.ts'

const PIECE_SYMBOLS: Record<string, PieceType> = {
  PAWN: PieceType.PAWN,
  LANCE: PieceType.LANCE,
  KNIGHT: PieceType.KNIGHT,
  SILVER: PieceType.SILVER,
  GOLD: PieceType.GOLD,
  BISHOP: PieceType.BISHOP,
  ROOK: PieceType.ROOK,
  KING: PieceType.KING,
  PROM_PAWN: PieceType.PROM_PAWN,
  PROM_LANCE: PieceType.PROM_LANCE,
  PROM_KNIGHT: PieceType.PROM_KNIGHT,
  PROM_SILVER: PieceType.PROM_SILVER,
  HORSE: PieceType.HORSE,
  DRAGON: PieceType.DRAGON,
}

/** 駒記号の日本語名。エディタの補完に出す。 */
export const PIECE_SYMBOL_DOCS: Record<string, string> = {
  PAWN: '歩',
  LANCE: '香',
  KNIGHT: '桂',
  SILVER: '銀',
  GOLD: '金',
  BISHOP: '角',
  ROOK: '飛',
  KING: '玉',
  PROM_PAWN: 'と金',
  PROM_LANCE: '成香',
  PROM_KNIGHT: '成桂',
  PROM_SILVER: '成銀',
  HORSE: '馬',
  DRAGON: '竜',
}

/** 駒クラス。 */
const PIECE_CLASS_SYMBOLS: Record<string, readonly PieceType[]> = {
  ANY: Object.values(PIECE_SYMBOLS),
  NON_KING: Object.values(PIECE_SYMBOLS).filter((type) => type !== PieceType.KING),
  NON_PAWN: Object.values(PIECE_SYMBOLS).filter((type) => type !== PieceType.PAWN),
  // 歩・香・玉を除く「両取りの対象になる」駒
  SIGNIFICANT: [
    PieceType.KNIGHT,
    PieceType.SILVER,
    PieceType.GOLD,
    PieceType.BISHOP,
    PieceType.ROOK,
    PieceType.PROM_PAWN,
    PieceType.PROM_LANCE,
    PieceType.PROM_KNIGHT,
    PieceType.PROM_SILVER,
    PieceType.HORSE,
    PieceType.DRAGON,
  ],
  // 歩・香・玉・と金を除く「十字飛車等のタダ取り対象になる」駒
  SIGNIFICANT_NO_TOKIN: [
    PieceType.KNIGHT,
    PieceType.SILVER,
    PieceType.GOLD,
    PieceType.BISHOP,
    PieceType.ROOK,
    PieceType.PROM_LANCE,
    PieceType.PROM_KNIGHT,
    PieceType.PROM_SILVER,
    PieceType.HORSE,
    PieceType.DRAGON,
  ],
  GOLD_LIKE: [
    PieceType.GOLD,
    PieceType.PROM_PAWN,
    PieceType.PROM_LANCE,
    PieceType.PROM_KNIGHT,
    PieceType.PROM_SILVER,
  ],
  // 串刺し・角合わせで「守る価値がある」とみなす駒 (歩・香を除く全部)
  VALUABLE: Object.values(PIECE_SYMBOLS).filter(
    (type) => type !== PieceType.PAWN && type !== PieceType.LANCE,
  ),
  GOLD_SILVER: [PieceType.GOLD, PieceType.SILVER],
  GOLD_ROOK: [PieceType.GOLD, PieceType.ROOK],
  SILVER_OR_HIGHER: [
    PieceType.SILVER,
    PieceType.PROM_SILVER,
    PieceType.GOLD,
    PieceType.BISHOP,
    PieceType.HORSE,
    PieceType.ROOK,
    PieceType.DRAGON,
    PieceType.KING,
  ],
  ROOK_LIKE: [PieceType.ROOK, PieceType.DRAGON],
  BISHOP_LIKE: [PieceType.BISHOP, PieceType.HORSE],
  KNIGHT_LIKE: [PieceType.KNIGHT, PieceType.PROM_KNIGHT],
}

/** 局面記号と、その説明。 */
export const POSITION_SYMBOLS: Record<string, string> = {
  BEFORE: 'この手を指す前の局面',
  AFTER: 'この手を指した後の局面',
}

/** 駒クラス記号の説明。 */
export const PIECE_CLASS_SYMBOL_DOCS: Record<string, string> = {
  ANY: '全駒種',
  NON_KING: '玉以外の全駒種',
  NON_PAWN: '歩以外の全駒種',
  SIGNIFICANT: '歩・香・玉を除く駒 (両取りの対象)',
  SIGNIFICANT_NO_TOKIN: '歩・香・玉・と金を除く駒',
  GOLD_LIKE: '金と金の動きをする成駒',
  VALUABLE: '歩・香を除く全駒',
  GOLD_SILVER: '金・銀',
  GOLD_ROOK: '金・飛',
  SILVER_OR_HIGHER: '銀・成銀・金・角・馬・飛・竜・玉',
  ROOK_LIKE: '飛・竜',
  BISHOP_LIKE: '角・馬',
  KNIGHT_LIKE: '桂・成桂',
}

export const resolvePositionSymbol = (
  name: string,
  context: EvaluationContext,
): ImmutablePosition => {
  if (name === 'BEFORE') return context.before
  if (name === 'AFTER') return context.after
  throw new ExpressionSemanticError(`unknown position symbol: ${name}`)
}

export const COLOR_SYMBOLS: Record<string, string> = {
  SELF: 'この手を指した側',
  ENEMY: '相手側',
}

export const resolveColorSymbol = (name: string, context: EvaluationContext): Color => {
  if (name === 'SELF') return context.move.color
  if (name === 'ENEMY') return reverseColor(context.move.color)
  throw new ExpressionSemanticError(`unknown color symbol: ${name}`)
}

/** 陣地記号。zone()の第2引数に使う。 */
export const CAMP_SYMBOLS: Record<string, string> = {
  ENEMY_CAMP: '指し手側から見た敵陣3段',
  SELF_CAMP: '指し手側から見た自陣3段',
}

const validOrNull = (square: Square): Square | null => (square.valid ? square : null)

/**
 * 指し手側から見たオフセット。forwardは前方向 (先手はrank減少)、
 * leftは指し手側の左手方向 (先手はfile増加)。
 */
export interface MoveOffset {
  left: number
  forward: number
}

/**
 * 着手先からの固定オフセットで決まるマス記号。
 * 判定 (SQUARE_SYMBOLS) も盤への投影 (projection.ts) もこの表を引く。
 */
export const SQUARE_OFFSETS: Record<string, MoveOffset> = {
  MOVE_TO: { left: 0, forward: 0 },
  FRONT_OF_MOVE: { left: 0, forward: 1 },
  BACK_OF_MOVE: { left: 0, forward: -1 },
  FRONT2_OF_MOVE: { left: 0, forward: 2 },
  FRONT_LEFT_OF_MOVE: { left: 1, forward: 1 },
  FRONT_RIGHT_OF_MOVE: { left: -1, forward: 1 },
  KNIGHT_LEFT_OF_MOVE: { left: 1, forward: 2 },
  KNIGHT_RIGHT_OF_MOVE: { left: -1, forward: 2 },
  BACK_LEFT_OF_MOVE: { left: 1, forward: -1 },
  BACK_RIGHT_OF_MOVE: { left: -1, forward: -1 },
}

/** 方向記号のオフセット。SQUARE_OFFSETSと同じ符号で、レイの1歩ぶんを表す。 */
export const DIRECTION_OFFSETS: Record<string, MoveOffset> = {
  FORWARD: { left: 0, forward: 1 },
  BACKWARD: { left: 0, forward: -1 },
  LEFT: { left: 1, forward: 0 },
  RIGHT: { left: -1, forward: 0 },
  FORWARD_LEFT: { left: 1, forward: 1 },
  FORWARD_RIGHT: { left: -1, forward: 1 },
  BACK_LEFT: { left: 1, forward: -1 },
  BACK_RIGHT: { left: -1, forward: -1 },
}

const OFFSET_DOCS: Record<string, string> = {
  MOVE_TO: 'この手の着手先',
  FRONT_OF_MOVE: '着手先の1つ前 (指し手側から見た前)',
  BACK_OF_MOVE: '着手先の1つ後ろ',
  FRONT2_OF_MOVE: '着手先の2つ前',
  FRONT_LEFT_OF_MOVE: '着手先の左斜め前',
  FRONT_RIGHT_OF_MOVE: '着手先の右斜め前',
  KNIGHT_LEFT_OF_MOVE: '着手先から見た左の桂の利き先',
  KNIGHT_RIGHT_OF_MOVE: '着手先から見た右の桂の利き先',
  BACK_LEFT_OF_MOVE: '着手先の左斜め後ろ',
  BACK_RIGHT_OF_MOVE: '着手先の右斜め後ろ',
}

const relativeToMoveTo = (
  context: EvaluationContext,
  left: number,
  forward: number,
): Square | null => {
  const sign = context.move.color === Color.BLACK ? 1 : -1
  return validOrNull(
    new Square(context.move.to.file + sign * left, context.move.to.rank - sign * forward),
  )
}

export const findKingSquare = (position: ImmutablePosition, color: Color): Square | null => {
  const king = position.board.findKing(color)
  return king === undefined ? null : king
}

interface SquareSymbolDefinition {
  doc: string
  resolve: (context: EvaluationContext) => Square | null
}

const SQUARE_SYMBOLS: Record<string, SquareSymbolDefinition> = {
  ...Object.fromEntries(
    Object.entries(SQUARE_OFFSETS).map(([name, offset]) => [
      name,
      {
        doc: OFFSET_DOCS[name] ?? '',
        resolve: (context: EvaluationContext) =>
          relativeToMoveTo(context, offset.left, offset.forward),
      },
    ]),
  ),
  MOVE_FROM: {
    doc: 'この手の移動元。打つ手では存在しない',
    resolve: (context) => (typeof context.move.from === 'string' ? null : context.move.from),
  },
  ENEMY_KING: {
    doc: '敵玉のマス。玉がいなければ存在しない',
    resolve: (context) => findKingSquare(context.after, reverseColor(context.move.color)),
  },
  SELF_KING: {
    doc: '自玉のマス。玉がいなければ存在しない',
    resolve: (context) => findKingSquare(context.after, context.move.color),
  },
  BOTTOM_OF_MOVE: {
    doc: '着手先と同じ筋の、指し手側の最下段',
    resolve: (context) =>
      new Square(context.move.to.file, context.move.color === Color.BLACK ? 9 : 1),
  },
}

export const SQUARE_SYMBOL_DOCS: Record<string, string> = Object.fromEntries(
  Object.entries(SQUARE_SYMBOLS).map(([name, symbol]) => [name, symbol.doc]),
)

export const resolveSquareSymbol = (name: string, context: EvaluationContext): Square | null => {
  const symbol = SQUARE_SYMBOLS[name]
  if (symbol === undefined) throw new ExpressionSemanticError(`unknown square symbol: ${name}`)
  return symbol.resolve(context)
}

const DIRECTION_SYMBOLS: Record<string, Direction> = {
  FORWARD: Direction.UP,
  BACKWARD: Direction.DOWN,
  LEFT: Direction.LEFT,
  RIGHT: Direction.RIGHT,
  FORWARD_LEFT: Direction.LEFT_UP,
  FORWARD_RIGHT: Direction.RIGHT_UP,
  BACK_LEFT: Direction.LEFT_DOWN,
  BACK_RIGHT: Direction.RIGHT_DOWN,
}

export const DIRECTION_SYMBOL_DOCS: Record<string, string> = {
  FORWARD: '前',
  BACKWARD: '後ろ',
  LEFT: '左',
  RIGHT: '右',
  FORWARD_LEFT: '左斜め前',
  FORWARD_RIGHT: '右斜め前',
  BACK_LEFT: '左斜め後ろ',
  BACK_RIGHT: '右斜め後ろ',
}

export const resolveDirectionSymbol = (name: string, context: EvaluationContext): Direction => {
  const direction = DIRECTION_SYMBOLS[name]
  if (direction === undefined)
    throw new ExpressionSemanticError(`unknown direction symbol: ${name}`)
  return context.move.color === Color.BLACK ? direction : reverseDirection(direction)
}

export const resolvePieceSymbol = (name: string): PieceType => {
  const piece = PIECE_SYMBOLS[name]
  if (piece === undefined) throw new ExpressionSemanticError(`unknown piece symbol: ${name}`)
  return piece
}

/** 駒種引数を集合として解決する。単一駒種は1要素、駒クラスは複数要素の集合。 */
export const resolvePieceSetSymbol = (name: string): ReadonlySet<PieceType> => {
  const pieceClass = PIECE_CLASS_SYMBOLS[name]
  if (pieceClass !== undefined) return new Set(pieceClass)
  return new Set([resolvePieceSymbol(name)])
}
