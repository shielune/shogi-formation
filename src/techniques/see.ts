import { type Color, type ImmutablePosition, PieceType, reverseColor, type Square } from 'tsshogi'

/**
 * 交換評価 (SEE) 用の駒価値。YaneuraOu (source/evaluate.h の Eval::PieceValue) に準拠する。
 */
const PIECE_VALUES: Record<PieceType, number> = {
  [PieceType.PAWN]: 90,
  [PieceType.LANCE]: 315,
  [PieceType.KNIGHT]: 405,
  [PieceType.SILVER]: 495,
  [PieceType.GOLD]: 540,
  [PieceType.BISHOP]: 855,
  [PieceType.ROOK]: 990,
  [PieceType.KING]: 15000,
  [PieceType.PROM_PAWN]: 540,
  [PieceType.PROM_LANCE]: 540,
  [PieceType.PROM_KNIGHT]: 540,
  [PieceType.PROM_SILVER]: 540,
  [PieceType.HORSE]: 945,
  [PieceType.DRAGON]: 1395,
}

export const pieceValue = (pieceType: PieceType | null): number =>
  pieceType === null ? 0 : PIECE_VALUES[pieceType]

/** 指定マスに利いている指定色の駒の数。 */
export const countAttackers = (position: ImmutablePosition, square: Square, color: Color): number =>
  listAttackerSquares(position, square, color).length

const listAttackerSquares = (position: ImmutablePosition, square: Square, color: Color): Square[] =>
  position.listAttackers(square).filter((from) => position.board.at(from)?.color === color)

/**
 * 簡易static exchange evaluator。
 *
 * 指定マスにある相手駒をcolor側が取り始めた場合の、color視点の最善交換収支を返す。
 */
export const staticExchangeGain = (
  position: ImmutablePosition,
  square: Square,
  color: Color,
): number => {
  const target = position.board.at(square)
  if (target === null || target.color === color) return 0
  const attackers = listAttackerSquares(position, square, color)
  if (attackers.length === 0) return 0
  const cheapest = attackers.reduce((best, from) => {
    const bestValue = pieceValue(position.board.at(best)?.type ?? null)
    const fromValue = pieceValue(position.board.at(from)?.type ?? null)
    return fromValue < bestValue ? from : best
  })
  const next = position.clone()
  const moving = next.board.remove(cheapest)
  if (moving === null) return 0
  next.board.remove(square)
  next.board.set(square, moving)
  if (moving.type === PieceType.KING && countAttackers(next, square, reverseColor(color)) > 0) {
    return 0
  }
  const gain = pieceValue(target.type) - staticExchangeGain(next, square, reverseColor(color))
  return Math.max(0, gain)
}

/**
 * 指定マスの駒を opponent 側が取り始めた場合、opponent 視点で損をせずに (収支 0 以上で)
 * 取れるかどうかを返す。false なら相手は取り返すと損をする (= 駒が盤上に残る)。
 */
export const canCaptureWithoutLoss = (
  position: ImmutablePosition,
  square: Square,
  attackerColor: Color,
): boolean => {
  const target = position.board.at(square)
  if (target === null || target.color === attackerColor) return false
  const attackers = listAttackerSquares(position, square, attackerColor)
  if (attackers.length === 0) return false
  const cheapest = attackers.reduce((best, from) => {
    const bestValue = pieceValue(position.board.at(best)?.type ?? null)
    const fromValue = pieceValue(position.board.at(from)?.type ?? null)
    return fromValue < bestValue ? from : best
  })
  const next = position.clone()
  const moving = next.board.remove(cheapest)
  if (moving === null) return false
  next.board.remove(square)
  next.board.set(square, moving)
  if (moving.type === PieceType.KING && countAttackers(next, square, reverseColor(attackerColor)) > 0) {
    return false
  }
  const net = pieceValue(target.type) - staticExchangeGain(next, square, reverseColor(attackerColor))
  return net >= 0
}
