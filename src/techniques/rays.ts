import {
  Color,
  Direction,
  directions,
  type ImmutablePosition,
  MoveType,
  movableDirections,
  Piece,
  PieceType,
  resolveMoveType,
  reverseColor,
  reverseDirection,
  Square,
} from 'tsshogi'

export interface RayHit {
  square: Square
  piece: Piece
  /** originから何マス目か (隣接が1)。 */
  distance: number
}

/** originからdirection方向へ進み、最初に見つかる駒を返す。盤端まで空ならnull。 */
export const firstPieceOnRay = (
  position: ImmutablePosition,
  origin: Square,
  direction: Direction,
  distance = 1,
): RayHit | null => {
  const square = origin.neighbor(direction)
  if (!square.valid) return null
  const piece = position.board.at(square)
  if (piece !== null) return { square, piece, distance }
  return firstPieceOnRay(position, square, direction, distance + 1)
}

/** 遠距離利きが通り得る8方向 (桂の跳びは含まない)。 */
const LONG_DIRECTIONS: readonly Direction[] = [
  Direction.UP,
  Direction.DOWN,
  Direction.LEFT,
  Direction.RIGHT,
  Direction.LEFT_UP,
  Direction.RIGHT_UP,
  Direction.LEFT_DOWN,
  Direction.RIGHT_DOWN,
]

export interface LongCheck {
  /** 王手をかけている駒のマス。 */
  checker: Square
  /** 玉と王手駒の間の空きマス。玉に近い順。 */
  between: Square[]
}

const walk = (origin: Square, direction: Direction, steps: number): Square =>
  steps <= 0 ? origin : walk(origin.neighbor(direction), direction, steps - 1)

/** 指定色の玉にかかっている遠距離王手を、間の空きマス付きで列挙する。 */
export const listLongChecks = (position: ImmutablePosition, kingColor: Color): LongCheck[] => {
  const king = position.board.findKing(kingColor)
  if (king === undefined) return []
  return LONG_DIRECTIONS.flatMap((direction) => {
    const hit = firstPieceOnRay(position, king, direction)
    if (hit === null || hit.piece.color === kingColor) return []
    if (resolveMoveType(hit.piece, reverseDirection(direction)) !== MoveType.LONG) return []
    return [
      {
        checker: hit.square,
        between: Array.from({ length: hit.distance - 1 }, (_unused, index) =>
          walk(king, direction, index + 1),
        ),
      },
    ]
  })
}

/**
 * fromの駒が、targetsの敵駒越しに敵玉を射抜いているか (準王手飛車の形)。
 * 対象駒に当たっているだけ、玉との間に別の駒が挟まる場合はfalse。
 */
export const pinsToKing = (
  position: ImmutablePosition,
  from: Square,
  piece: Piece,
  targets: ReadonlySet<PieceType>,
): boolean =>
  movableDirections(piece)
    .filter((direction) => resolveMoveType(piece, direction) === MoveType.LONG)
    .some((direction) => {
      const target = firstPieceOnRay(position, from, direction)
      if (target === null || target.piece.color === piece.color) return false
      if (!targets.has(target.piece.type)) return false
      const behind = firstPieceOnRay(position, target.square, direction)
      return (
        behind !== null &&
        behind.piece.color !== piece.color &&
        behind.piece.type === PieceType.KING
      )
    })

/**
 * originの前方 (color視点) へ進み、targetsの敵駒をneeded枚数えられるか。
 * 自駒やtargets外の駒に当たった時点で打ち切ってfalse。田楽刺しの串刺し判定。
 */
export const countSkewered = (
  position: ImmutablePosition,
  square: Square,
  color: Color,
  targets: ReadonlySet<PieceType>,
  needed: number,
): boolean => {
  if (needed <= 0) return true
  if (!square.valid) return false
  const piece = position.board.at(square)
  const next = new Square(square.file, square.rank + (color === Color.BLACK ? -1 : 1))
  if (piece === null) return countSkewered(position, next, color, targets, needed)
  if (piece.color === color || !targets.has(piece.type)) return false
  return countSkewered(position, next, color, targets, needed - 1)
}

/** 指定マスの周囲12方向 (八近傍と桂の利き先) に指定色の駒がないか。 */
export const noFriendlyAround = (
  position: ImmutablePosition,
  square: Square,
  color: Color,
): boolean =>
  directions.every((direction) => {
    const neighbor = square.neighbor(direction)
    if (!neighbor.valid) return true
    const piece = position.board.at(neighbor)
    return piece === null || piece.color !== color
  })

/** 指定色の玉から筋・段ともにdistance以内に、その色のtargets駒があるか。 */
export const kingPieceClose = (
  position: ImmutablePosition,
  color: Color,
  targets: ReadonlySet<PieceType>,
  distance: number,
): boolean => {
  const king = position.board.findKing(color)
  if (king === undefined) return false
  return position.board.listNonEmptySquares().some((square) => {
    const piece = position.board.at(square)
    if (piece === null || piece.color !== color || !targets.has(piece.type)) return false
    return (
      Math.abs(square.file - king.file) <= distance && Math.abs(square.rank - king.rank) <= distance
    )
  })
}

/** 指定筋の9マスがすべて埋まっているか (駒柱)。 */
export const fileFull = (position: ImmutablePosition, file: number): boolean =>
  Array.from({ length: 9 }, (_unused, index) => index + 1).every(
    (rank) => position.board.at(new Square(file, rank)) !== null,
  )

/**
 * fromに打った桂が、次の跳ねで敵玉に王手をかけられる升を持つか (控えの桂)。
 * 行き所のない升へは跳べないものとして除く。
 */
export const nextKnightCheck = (
  position: ImmutablePosition,
  from: Square,
  color: Color,
): boolean => {
  const knight = new Piece(color, PieceType.KNIGHT)
  const enemy = reverseColor(color)
  return movableDirections(knight).some((direction) => {
    const destination = from.neighbor(direction)
    if (!destination.valid) return false
    const occupied = position.board.at(destination)
    if (occupied !== null && occupied.color === color) return false
    const deadEnd = color === Color.BLACK ? destination.rank <= 2 : destination.rank >= 8
    if (deadEnd) return false
    const future = position.clone()
    future.board.remove(from)
    future.board.set(destination, knight)
    return future.board.isChecked(enemy)
  })
}
