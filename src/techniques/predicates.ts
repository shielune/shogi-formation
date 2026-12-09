import {
  Color,
  type ImmutablePosition,
  type Move,
  movableDirections,
  PieceType,
  reverseColor,
  Square,
} from 'tsshogi'
import type { ExprArg } from './ast.ts'
import {
  countSkewered,
  fileFull,
  firstPieceOnRay,
  kingPieceClose,
  listLongChecks,
  nextKnightCheck,
  noFriendlyAround,
  pinsToKing,
} from './rays.ts'
import { canCaptureWithoutLoss, countAttackers, pieceValue, staticExchangeGain } from './see.ts'
import {
  findKingSquare,
  resolveColorSymbol,
  resolveDirectionSymbol,
  resolvePieceSetSymbol,
  resolvePieceSymbol,
  resolvePositionSymbol,
  resolveSquareSymbol,
} from './symbols.ts'
import { type EvaluationContext, ExpressionSemanticError } from './types.ts'

export type ExprParamKind =
  | 'position'
  | 'square'
  | 'color'
  | 'piece'
  | 'pieceSet'
  | 'direction'
  | 'camp'
  | 'integer'
  | 'techniqueName'

export interface PredicateDefinition {
  params: readonly ExprParamKind[]
  doc: string
  evaluate: (context: EvaluationContext, args: ExprArg[]) => boolean
}

const asIdent = (arg: ExprArg | undefined): string => {
  if (arg === undefined) {
    throw new ExpressionSemanticError('missing argument')
  }
  if (typeof arg === 'number') {
    throw new ExpressionSemanticError(`expected a symbol but got integer ${arg}`)
  }
  return arg
}

const asInteger = (arg: ExprArg | undefined): number => {
  if (arg === undefined) {
    throw new ExpressionSemanticError('missing argument')
  }
  if (typeof arg === 'string') {
    throw new ExpressionSemanticError(`expected an integer but got symbol ${arg}`)
  }
  return arg
}

const relativeRank = (color: Color, rank: number): number =>
  color === Color.BLACK ? rank : 10 - rank

const relativeFile = (color: Color, file: number): number =>
  color === Color.BLACK ? file : 10 - file

const enemyKingDelta = (
  context: EvaluationContext,
  position: ImmutablePosition,
): { dx: number; dy: number } | null => {
  const enemy = reverseColor(context.move.color)
  const king = findKingSquare(position, enemy)
  if (king === null) return null
  const to = context.move.to
  const dy = enemy === Color.BLACK ? king.rank - to.rank : to.rank - king.rank
  return { dx: Math.abs(to.file - king.file), dy }
}

const attacksFrom = (position: ImmutablePosition, from: Square, to: Square): boolean =>
  position.listAttackers(to).some((square) => square.equals(from))

const previousMove = (context: EvaluationContext, n: number): Move | null => {
  if (n < 1) throw new ExpressionSemanticError(`expected a positive history offset but got ${n}`)
  const move = context.history[context.history.length - n]
  return move === undefined ? null : move
}

/** 盤上から動かした手の前進量 (前方向が正)。打つ手はnull。 */
const forwardDelta = (context: EvaluationContext): number | null => {
  const from = context.move.from
  if (typeof from === 'string') return null
  const delta = from.rank - context.move.to.rank
  return context.move.color === Color.BLACK ? delta : -delta
}

export const predicateRegistry: Record<string, PredicateDefinition> = {
  piece: {
    params: ['pieceSet'],
    doc: '指した駒が指定の駒種・駒クラスか。成る手でも動かした時点の駒種で判定する。',
    evaluate: (context, [pieceArg]) =>
      resolvePieceSetSymbol(asIdent(pieceArg)).has(context.move.pieceType),
  },
  dropped: {
    params: [],
    doc: '駒台から打った手か。',
    evaluate: (context) => typeof context.move.from === 'string',
  },
  moved: {
    params: [],
    doc: '盤上から動かした手か。',
    evaluate: (context) => typeof context.move.from !== 'string',
  },
  promoted: {
    params: [],
    doc: '成った手か。',
    evaluate: (context) => context.move.promote,
  },
  captured: {
    params: ['pieceSet'],
    doc: '指定の駒種・駒クラスを取った手か。captured(ANY)は「何かを取った」。',
    evaluate: (context, [pieceArg]) => {
      const captured = context.move.capturedPieceType
      return captured !== null && resolvePieceSetSymbol(asIdent(pieceArg)).has(captured)
    },
  },
  piece_at: {
    params: ['position', 'square', 'color', 'pieceSet'],
    doc: '指定局面の指定マスに指定色・駒種 (駒クラス可) の駒があるか。マスが存在しなければfalse。',
    evaluate: (context, [positionArg, squareArg, colorArg, pieceArg]) => {
      const square = resolveSquareSymbol(asIdent(squareArg), context)
      if (square === null) return false
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const color = resolveColorSymbol(asIdent(colorArg), context)
      const pieces = resolvePieceSetSymbol(asIdent(pieceArg))
      const piece = position.board.at(square)
      return piece !== null && piece.color === color && pieces.has(piece.type)
    },
  },
  vacant: {
    params: ['position', 'square'],
    doc: '指定局面の指定マスが空か。マスが存在しなければfalse。',
    evaluate: (context, [positionArg, squareArg]) => {
      const square = resolveSquareSymbol(asIdent(squareArg), context)
      if (square === null) return false
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      return position.board.at(square) === null
    },
  },
  zone: {
    params: ['square', 'camp'],
    doc: '指定マスが指し手側から見た陣地 (ENEMY_CAMP=敵陣3段 / SELF_CAMP=自陣3段) にあるか。',
    evaluate: (context, [squareArg, campArg]) => {
      const square = resolveSquareSymbol(asIdent(squareArg), context)
      if (square === null) return false
      const rank = relativeRank(context.move.color, square.rank)
      const camp = asIdent(campArg)
      if (camp === 'ENEMY_CAMP') return rank <= 3
      if (camp === 'SELF_CAMP') return rank >= 7
      throw new ExpressionSemanticError(`unknown camp symbol: ${camp}`)
    },
  },
  on_rank: {
    params: ['square', 'integer'],
    doc: '指定マスが指し手側から見た相対段nにあるか (9=自分の最下段)。',
    evaluate: (context, [squareArg, rankArg]) => {
      const square = resolveSquareSymbol(asIdent(squareArg), context)
      if (square === null) return false
      return relativeRank(context.move.color, square.rank) === asInteger(rankArg)
    },
  },
  on_file: {
    params: ['square', 'integer'],
    doc: '指定マスが絶対筋nにあるか (1筋は常に1筋)。',
    evaluate: (context, [squareArg, fileArg]) => {
      const square = resolveSquareSymbol(asIdent(squareArg), context)
      if (square === null) return false
      return square.file === asInteger(fileArg)
    },
  },
  on_file_rel: {
    params: ['square', 'integer'],
    doc: '指定マスが指し手側から見た相対筋nにあるか (後手は10-n)。',
    evaluate: (context, [squareArg, fileArg]) => {
      const square = resolveSquareSymbol(asIdent(squareArg), context)
      if (square === null) return false
      return relativeFile(context.move.color, square.file) === asInteger(fileArg)
    },
  },
  same_file: {
    params: ['square', 'square'],
    doc: '2つのマスが同じ筋か。どちらかが存在しなければfalse。',
    evaluate: (context, [firstArg, secondArg]) => {
      const first = resolveSquareSymbol(asIdent(firstArg), context)
      const second = resolveSquareSymbol(asIdent(secondArg), context)
      return first !== null && second !== null && first.file === second.file
    },
  },
  king_offset: {
    params: ['position', 'integer', 'integer'],
    doc: '着手先が敵玉から筋差dx (絶対値)・段差dy (敵玉自身の前方向が正) の位置か。玉は指定局面から引く。玉がいなければfalse。',
    evaluate: (context, [positionArg, dxArg, dyArg]) => {
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const delta = enemyKingDelta(context, position)
      return delta !== null && delta.dx === asInteger(dxArg) && delta.dy === asInteger(dyArg)
    },
  },
  king_within: {
    params: ['position', 'integer'],
    doc: '着手先と敵玉のチェビシェフ距離がn以下か。玉がいなければfalse。',
    evaluate: (context, [positionArg, distanceArg]) => {
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const delta = enemyKingDelta(context, position)
      return delta !== null && Math.max(delta.dx, Math.abs(delta.dy)) <= asInteger(distanceArg)
    },
  },
  hand_ge: {
    params: ['position', 'color', 'piece', 'integer'],
    doc: '指定局面で指定色の持駒 (単一駒種) がn枚以上か。',
    evaluate: (context, [positionArg, colorArg, pieceArg, countArg]) => {
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const color = resolveColorSymbol(asIdent(colorArg), context)
      const pieceType = resolvePieceSymbol(asIdent(pieceArg))
      return position.hand(color).count(pieceType) >= asInteger(countArg)
    },
  },
  board_count_ge: {
    params: ['position', 'color', 'pieceSet', 'integer'],
    doc: '指定局面の盤上に指定色の駒種・駒クラスの駒がn枚以上あるか。',
    evaluate: (context, [positionArg, colorArg, pieceArg, countArg]) => {
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const color = resolveColorSymbol(asIdent(colorArg), context)
      const pieces = resolvePieceSetSymbol(asIdent(pieceArg))
      const count = position.board.listNonEmptySquares().reduce((total, square) => {
        const piece = position.board.at(square)
        return piece !== null && piece.color === color && pieces.has(piece.type) ? total + 1 : total
      }, 0)
      return count >= asInteger(countArg)
    },
  },
  retreated: {
    params: [],
    doc: '盤上の駒を自陣方向へ引いた手か。横移動・打つ手はfalse。',
    evaluate: (context) => {
      const delta = forwardDelta(context)
      return delta !== null && delta < 0
    },
  },
  advanced: {
    params: [],
    doc: '盤上の駒を敵陣方向へ進めた手か。横移動・打つ手はfalse。',
    evaluate: (context) => {
      const delta = forwardDelta(context)
      return delta !== null && delta > 0
    },
  },
  checked: {
    params: ['position', 'color'],
    doc: '指定局面で指定色の玉に王手がかかっているか。',
    evaluate: (context, [positionArg, colorArg]) => {
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const color = resolveColorSymbol(asIdent(colorArg), context)
      return position.board.isChecked(color)
    },
  },
  technique: {
    params: ['techniqueName'],
    doc: 'この手で既に検出済みの手筋名を参照する。格言定義から使う。',
    evaluate: (context, [nameArg]) => context.techniqueNames.has(asIdent(nameArg)),
  },
  prev_by: {
    params: ['integer', 'color'],
    doc: 'n手前 (1が直前) の指し手がSELF / ENEMYどちらの手か。履歴が足りなければfalse。',
    evaluate: (context, [offsetArg, colorArg]) => {
      const previous = previousMove(context, asInteger(offsetArg))
      return previous !== null && previous.color === resolveColorSymbol(asIdent(colorArg), context)
    },
  },
  prev_piece: {
    params: ['integer', 'pieceSet'],
    doc: 'n手前の指し手が動かした駒が指定の駒種・駒クラスか。',
    evaluate: (context, [offsetArg, pieceArg]) => {
      const previous = previousMove(context, asInteger(offsetArg))
      return previous !== null && resolvePieceSetSymbol(asIdent(pieceArg)).has(previous.pieceType)
    },
  },
  prev_dropped: {
    params: ['integer'],
    doc: 'n手前の指し手が駒台から打った手か。',
    evaluate: (context, [offsetArg]) => {
      const previous = previousMove(context, asInteger(offsetArg))
      return previous !== null && typeof previous.from === 'string'
    },
  },
  prev_captured: {
    params: ['integer', 'pieceSet'],
    doc: 'n手前の指し手が指定の駒種・駒クラスを取ったか。',
    evaluate: (context, [offsetArg, pieceArg]) => {
      const previous = previousMove(context, asInteger(offsetArg))
      if (previous === null) return false
      const captured = previous.capturedPieceType
      return captured !== null && resolvePieceSetSymbol(asIdent(pieceArg)).has(captured)
    },
  },
  prev_to_is: {
    params: ['integer', 'square'],
    doc: 'n手前の着手先が、現在手基準のマス記号 (FRONT_OF_MOVEなど) と一致するか。',
    evaluate: (context, [offsetArg, squareArg]) => {
      const square = resolveSquareSymbol(asIdent(squareArg), context)
      if (square === null) return false
      const previous = previousMove(context, asInteger(offsetArg))
      return previous === null ? false : previous.to.equals(square)
    },
  },
  prev_to_equals: {
    params: ['integer', 'integer'],
    doc: 'n手前とm手前の着手先が同じマスか。どちらかの履歴が足りなければfalse。',
    evaluate: (context, [firstArg, secondArg]) => {
      const first = previousMove(context, asInteger(firstArg))
      const second = previousMove(context, asInteger(secondArg))
      return first !== null && second !== null && first.to.equals(second.to)
    },
  },
  prev_to_same_file: {
    params: ['integer'],
    doc: 'n手前の着手先が現在手の着手先と同じ筋か。',
    evaluate: (context, [offsetArg]) => {
      const previous = previousMove(context, asInteger(offsetArg))
      return previous !== null && previous.to.file === context.move.to.file
    },
  },
  attacks_ge: {
    params: ['position', 'square', 'color', 'integer'],
    doc: '指定マスへの指定色の利き数がn以上か。',
    evaluate: (context, [positionArg, squareArg, colorArg, countArg]) => {
      const square = resolveSquareSymbol(asIdent(squareArg), context)
      if (square === null) return false
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const color = resolveColorSymbol(asIdent(colorArg), context)
      return countAttackers(position, square, color) >= asInteger(countArg)
    },
  },
  attacked_by: {
    params: ['position', 'square', 'color', 'pieceSet'],
    doc: '指定マスへ指定色の指定駒種・駒クラスの駒が利いているか。',
    evaluate: (context, [positionArg, squareArg, colorArg, pieceArg]) => {
      const square = resolveSquareSymbol(asIdent(squareArg), context)
      if (square === null) return false
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const color = resolveColorSymbol(asIdent(colorArg), context)
      const pieces = resolvePieceSetSymbol(asIdent(pieceArg))
      return position.listAttackers(square).some((from) => {
        const piece = position.board.at(from)
        return piece !== null && piece.color === color && pieces.has(piece.type)
      })
    },
  },
  attacks_from_move: {
    params: ['position', 'square'],
    doc: '着手先に立った駒自身が、指定局面で指定マスへ利いているか。マスが存在しなければfalse。',
    evaluate: (context, [positionArg, squareArg]) => {
      const square = resolveSquareSymbol(asIdent(squareArg), context)
      if (square === null) return false
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      return attacksFrom(position, context.move.to, square)
    },
  },
  attacks: {
    params: ['position', 'square', 'square'],
    doc: '指定局面で第2引数のマスにある駒が、第3引数のマスへ利いているか。どちらかのマスが存在しなければfalse。',
    evaluate: (context, [positionArg, fromArg, toArg]) => {
      const from = resolveSquareSymbol(asIdent(fromArg), context)
      const to = resolveSquareSymbol(asIdent(toArg), context)
      if (from === null || to === null) return false
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      return attacksFrom(position, from, to)
    },
  },
  attacks_piece: {
    params: ['position', 'square', 'color', 'pieceSet'],
    doc: '指定局面で第2引数のマスにある駒が、指定色・指定駒クラスの駒のいずれかに利いているか。',
    evaluate: (context, [positionArg, fromArg, colorArg, pieceArg]) => {
      const from = resolveSquareSymbol(asIdent(fromArg), context)
      if (from === null) return false
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      if (position.board.at(from) === null) return false
      const color = resolveColorSymbol(asIdent(colorArg), context)
      const pieces = resolvePieceSetSymbol(asIdent(pieceArg))
      return position.board.listNonEmptySquares().some((to) => {
        const piece = position.board.at(to)
        return (
          piece !== null &&
          piece.color === color &&
          pieces.has(piece.type) &&
          attacksFrom(position, from, to)
        )
      })
    },
  },
  targets_ge: {
    params: ['position', 'pieceSet', 'integer'],
    doc: '着手先に立った駒 (成る手なら成駒) が当てている敵駒がn枚以上か。敵玉は数えず、駒種・駒クラスでフィルタする。両取り系の判定に使う。',
    evaluate: (context, [positionArg, pieceArg, countArg]) => {
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const pieces = resolvePieceSetSymbol(asIdent(pieceArg))
      const enemy = reverseColor(context.move.color)
      const count = position.board.listNonEmptySquares().reduce((total, square) => {
        const piece = position.board.at(square)
        if (piece === null || piece.color !== enemy) return total
        if (piece.type === PieceType.KING || !pieces.has(piece.type)) return total
        return attacksFrom(position, context.move.to, square) ? total + 1 : total
      }, 0)
      return count >= asInteger(countArg)
    },
  },
  ray_first: {
    params: ['position', 'direction', 'color', 'pieceSet'],
    doc: '着手先からdir方向へ進み、最初にぶつかる駒が指定色・駒クラスか。途中は空マスのみ。盤端まで空ならfalse。',
    evaluate: (context, [positionArg, directionArg, colorArg, pieceArg]) => {
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const direction = resolveDirectionSymbol(asIdent(directionArg), context)
      const color = resolveColorSymbol(asIdent(colorArg), context)
      const pieces = resolvePieceSetSymbol(asIdent(pieceArg))
      const hit = firstPieceOnRay(position, context.move.to, direction)
      return hit !== null && hit.piece.color === color && pieces.has(hit.piece.type)
    },
  },
  ray_first_far: {
    params: ['position', 'direction', 'color', 'pieceSet', 'integer'],
    doc: 'ray_firstに距離条件を足したもの。最初の駒がnマス以上離れている場合だけtrue。',
    evaluate: (context, [positionArg, directionArg, colorArg, pieceArg, distanceArg]) => {
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const direction = resolveDirectionSymbol(asIdent(directionArg), context)
      const color = resolveColorSymbol(asIdent(colorArg), context)
      const pieces = resolvePieceSetSymbol(asIdent(pieceArg))
      const hit = firstPieceOnRay(position, context.move.to, direction)
      if (hit === null || hit.piece.color !== color || !pieces.has(hit.piece.type)) return false
      return hit.distance >= asInteger(distanceArg)
    },
  },
  ray_first_free: {
    params: ['position', 'direction', 'color', 'pieceSet'],
    doc: 'ray_firstの条件に加え、その最初に当たる駒を着手側がSEEでタダ取りできる (収支 >= 対象駒価値) 場合だけtrue。',
    evaluate: (context, [positionArg, directionArg, colorArg, pieceArg]) => {
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const direction = resolveDirectionSymbol(asIdent(directionArg), context)
      const color = resolveColorSymbol(asIdent(colorArg), context)
      const pieces = resolvePieceSetSymbol(asIdent(pieceArg))
      const hit = firstPieceOnRay(position, context.move.to, direction)
      if (hit === null || hit.piece.color !== color || !pieces.has(hit.piece.type)) return false
      return (
        staticExchangeGain(position, hit.square, context.move.color) >= pieceValue(hit.piece.type)
      )
    },
  },
  pins_to_king: {
    params: ['position', 'pieceSet'],
    doc: '着手先に立った駒が、指定駒クラスの敵駒越しに敵玉を射抜いているか。対象駒に当てているだけの形とは区別する (準王手飛車)。',
    evaluate: (context, [positionArg, pieceArg]) => {
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const moved = position.board.at(context.move.to)
      if (moved === null || moved.color !== context.move.color) return false
      return pinsToKing(position, context.move.to, moved, resolvePieceSetSymbol(asIdent(pieceArg)))
    },
  },
  skewer_ge: {
    params: ['position', 'pieceSet', 'integer'],
    doc: '着手先の前方へ進み、指定駒クラスの敵駒をn枚串刺しにしているか。自駒やクラス外の駒に当たった時点で打ち切る (田楽刺し)。',
    evaluate: (context, [positionArg, pieceArg, countArg]) => {
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const pieces = resolvePieceSetSymbol(asIdent(pieceArg))
      const forward = context.move.color === Color.BLACK ? -1 : 1
      const start = new Square(context.move.to.file, context.move.to.rank + forward)
      return countSkewered(position, start, context.move.color, pieces, asInteger(countArg))
    },
  },
  file_full: {
    params: ['position'],
    doc: '着手先の筋の9マスがすべて埋まっているか (駒柱)。',
    evaluate: (context, [positionArg]) =>
      fileFull(resolvePositionSymbol(asIdent(positionArg), context), context.move.to.file),
  },
  lone_king: {
    params: ['position'],
    doc: '着手先の周囲12方向 (八近傍と桂の利き先) に自駒がないか (玉単騎)。',
    evaluate: (context, [positionArg]) =>
      noFriendlyAround(
        resolvePositionSymbol(asIdent(positionArg), context),
        context.move.to,
        context.move.color,
      ),
  },
  king_piece_close: {
    params: ['position', 'pieceSet', 'integer'],
    doc: '自玉から筋・段ともにn以内に自分の指定駒クラスの駒があるか (玉飛接近)。',
    evaluate: (context, [positionArg, pieceArg, distanceArg]) =>
      kingPieceClose(
        resolvePositionSymbol(asIdent(positionArg), context),
        context.move.color,
        resolvePieceSetSymbol(asIdent(pieceArg)),
        asInteger(distanceArg),
      ),
  },
  next_knight_check: {
    params: ['position'],
    doc: '着手先に打った桂が、次の跳ねで敵玉に王手をかけられる升を持つか (控えの桂)。',
    evaluate: (context, [positionArg]) =>
      nextKnightCheck(
        resolvePositionSymbol(asIdent(positionArg), context),
        context.move.to,
        context.move.color,
      ),
  },
  long_check_gap: {
    params: ['position'],
    doc: '着手した駒が敵玉へ遠距離王手をかけ、玉との間に合駒できる空きマスが残るか。',
    evaluate: (context, [positionArg]) => {
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const enemy = reverseColor(context.move.color)
      return listLongChecks(position, enemy).some(
        (check) => check.checker.equals(context.move.to) && check.between.length > 0,
      )
    },
  },
  blocks_long_check: {
    params: ['position', 'integer'],
    doc: '着手先が、自玉への遠距離王手の利き線上の空きマスか。distanceは玉からの最短距離の下限で、2にすると玉に密着した合駒を除く (中合い)。',
    evaluate: (context, [positionArg, distanceArg]) => {
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const minimum = asInteger(distanceArg)
      return listLongChecks(position, context.move.color).some((check) =>
        check.between.some(
          (square, index) => square.equals(context.move.to) && index + 1 >= minimum,
        ),
      )
    },
  },
  attacks_win: {
    params: ['position', 'square', 'color'],
    doc: '指定マスへの利き数が相手より真に多いか。同数はfalse。',
    evaluate: (context, [positionArg, squareArg, colorArg]) => {
      const square = resolveSquareSymbol(asIdent(squareArg), context)
      if (square === null) return false
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const color = resolveColorSymbol(asIdent(colorArg), context)
      const self = countAttackers(position, square, color)
      const enemy = countAttackers(position, square, reverseColor(color))
      return self > enemy
    },
  },
  see_positive: {
    params: ['position', 'square', 'color'],
    doc: 'この指し手の静的交換収支が正か。AFTER / MOVE_TO / SELF での使用を想定する。',
    evaluate: (context, [positionArg, squareArg, colorArg]) => {
      const square = resolveSquareSymbol(asIdent(squareArg), context)
      if (square === null) return false
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const color = resolveColorSymbol(asIdent(colorArg), context)
      const captured = square.equals(context.move.to)
        ? pieceValue(context.move.capturedPieceType)
        : 0
      return captured - staticExchangeGain(position, square, reverseColor(color)) > 0
    },
  },
  see_non_negative: {
    params: ['position', 'square', 'color'],
    doc: '指定マスの駒が相手に損せず (SEE 0以上で) 取り返されないか。取った駒の価値は相殺せず、着手駒そのものが盤上に残るかを見る。両王手で相手が着手駒を取れない場合もtrue。',
    evaluate: (context, [positionArg, squareArg, colorArg]) => {
      const square = resolveSquareSymbol(asIdent(squareArg), context)
      if (square === null) return false
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const color = resolveColorSymbol(asIdent(colorArg), context)
      const enemy = reverseColor(color)
      if (square.equals(context.move.to)) {
        const enemyKing = findKingSquare(position, enemy)
        if (enemyKing !== null && countAttackers(position, enemyKing, color) >= 2) {
          return true
        }
      }
      return !canCaptureWithoutLoss(position, square, enemy)
    },
  },
  see_gain_ge: {
    params: ['position', 'square', 'color', 'piece'],
    doc: '指定局面で指定側が指定マスの相手駒を取り始めたとき、SEE で指定駒種以上の得をするか。',
    evaluate: (context, [positionArg, squareArg, colorArg, pieceArg]) => {
      const square = resolveSquareSymbol(asIdent(squareArg), context)
      if (square === null) return false
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const color = resolveColorSymbol(asIdent(colorArg), context)
      const threshold = pieceValue(resolvePieceSymbol(asIdent(pieceArg)))
      return staticExchangeGain(position, square, color) >= threshold
    },
  },
  trapped_piece: {
    params: ['position', 'square', 'piece'],
    doc: '指定マスの敵駒がどの合法マスへ逃げても・取っても、着手側が SEE で「対象駒 - 指定駒」以上 (例: 銀 - 歩) の得をするか。',
    evaluate: (context, [positionArg, squareArg, pieceArg]) => {
      const square = resolveSquareSymbol(asIdent(squareArg), context)
      if (square === null) return false
      const position = resolvePositionSymbol(asIdent(positionArg), context)
      const self = context.move.color
      const target = position.board.at(square)
      if (target === null || target.color === self) return false
      const minGain = pieceValue(target.type) - pieceValue(resolvePieceSymbol(asIdent(pieceArg)))
      for (const dir of movableDirections(target)) {
        const dest = square.neighbor(dir)
        if (!dest.valid) continue
        const occupant = position.board.at(dest)
        if (occupant !== null && occupant.color === target.color) continue
        const next = position.clone()
        const moved = next.board.remove(square)
        const captured = next.board.remove(dest)
        if (moved === null) return false
        next.board.set(dest, moved)
        const gain = staticExchangeGain(next, dest, self) - pieceValue(captured?.type ?? null)
        if (gain < minGain) return false
      }
      return true
    },
  },
}
