import { describe, expect, test } from 'bun:test'
import { Color, InitialPositionType, Move, Piece, PieceType, Position, Square } from 'tsshogi'
import {
  compileTechniqueDefinition,
  detectTechniqueRulesAtMove,
  ExpressionSemanticError,
  ExpressionSyntaxError,
  getKnownCompiledTechniques,
  KNOWN_TECHNIQUE_DEFINITIONS,
  PROJECTION_KINDS,
  predicateRegistry,
  recordTechniqueRules,
  validateExpressionSource,
} from '../src/techniques/index.ts'

function emptyPosition(turn = Color.BLACK): Position {
  const position = new Position()
  position.reset(InitialPositionType.EMPTY)
  position.board.set(new Square(9, 9), new Piece(Color.BLACK, PieceType.KING))
  position.board.set(new Square(9, 1), new Piece(Color.WHITE, PieceType.KING))
  position.setColor(turn)
  return position
}

function detectAt(position: Position, move: Move) {
  const before = position.clone()
  expect(position.doMove(move, { ignoreValidation: true })).toBe(true)
  return detectTechniqueRulesAtMove(move, before, position)
}

describe('KNOWN_TECHNIQUE_DEFINITIONS', () => {
  test('126件 (手筋105件・格言21件) すべてが構文・意味検証を通ってコンパイルできる', () => {
    expect(KNOWN_TECHNIQUE_DEFINITIONS).toHaveLength(126)
    expect(KNOWN_TECHNIQUE_DEFINITIONS.filter((d) => d.kind === 'technique')).toHaveLength(105)
    expect(KNOWN_TECHNIQUE_DEFINITIONS.filter((d) => d.kind === 'proverb')).toHaveLength(21)

    const ids = KNOWN_TECHNIQUE_DEFINITIONS.map((d) => d.id)
    expect(new Set(ids).size).toBe(ids.length)

    for (const def of KNOWN_TECHNIQUE_DEFINITIONS) {
      expect(validateExpressionSource(def.expression)).toEqual([])
    }

    const compiled = getKnownCompiledTechniques()
    expect(compiled).toHaveLength(126)
    expect(compiled.filter((c) => c.definition.enabled)).toHaveLength(125)
  })

  test('predicateRegistry の全述語が PROJECTION_KINDS に登録されている', () => {
    expect(Object.keys(PROJECTION_KINDS).sort()).toEqual(Object.keys(predicateRegistry).sort())
  })
})

describe('detectTechniqueRulesAtMove', () => {
  test('金底の歩と格言「金底の歩、岩よりも堅し」を同時に検出する', () => {
    const pos = emptyPosition()
    pos.board.set(new Square(5, 8), new Piece(Color.BLACK, PieceType.GOLD))
    pos.blackHand.add(PieceType.PAWN, 1)
    const move = new Move(PieceType.PAWN, new Square(5, 9), false, Color.BLACK, PieceType.PAWN, null)
    const hits = detectAt(pos, move)
    const names = new Set(hits.map((h) => h.name))
    expect(names.has('金底の歩')).toBe(true)
    expect(names.has('底歩')).toBe(true)
    expect(names.has('金底の歩、岩よりも堅し')).toBe(true)
    expect(hits.find((h) => h.name === '金底の歩、岩よりも堅し')?.relation).toBe('follows')
  })

  test('割り打ちの銀は斜め後ろ2マス両方に相手の金か飛があり、金・飛に取られず SEE が損しない場合だけ検出する', () => {
    // 後手の金 (4六) と飛車 (6六) の間へ後ろ斜めから 5五銀打
    const safe = emptyPosition()
    safe.board.set(new Square(4, 6), new Piece(Color.WHITE, PieceType.GOLD))
    safe.board.set(new Square(6, 6), new Piece(Color.WHITE, PieceType.ROOK))
    safe.blackHand.add(PieceType.SILVER, 1)
    const move = new Move(
      PieceType.SILVER,
      new Square(5, 5),
      false,
      Color.BLACK,
      PieceType.SILVER,
      null,
    )
    const names = new Set(detectAt(safe, move).map((h) => h.name))
    expect(names.has('割り打ちの銀')).toBe(true)
    expect(names.has('両取り')).toBe(true)

    // 片方が斜め前 (6四飛) の形は斜め後ろ2マス条件を満たさないため対象外
    const frontAndBack = emptyPosition()
    frontAndBack.board.set(new Square(4, 6), new Piece(Color.WHITE, PieceType.GOLD))
    frontAndBack.board.set(new Square(6, 4), new Piece(Color.WHITE, PieceType.ROOK))
    frontAndBack.blackHand.add(PieceType.SILVER, 1)
    expect(detectAt(frontAndBack, move).some((h) => h.name === '割り打ちの銀')).toBe(false)

    // 紐があっても4四金に取られる形は対象外
    const frontGoldWithBackup = emptyPosition()
    frontGoldWithBackup.board.set(new Square(4, 4), new Piece(Color.WHITE, PieceType.GOLD))
    frontGoldWithBackup.board.set(new Square(6, 6), new Piece(Color.WHITE, PieceType.ROOK))
    frontGoldWithBackup.board.set(new Square(5, 6), new Piece(Color.BLACK, PieceType.PAWN))
    frontGoldWithBackup.blackHand.add(PieceType.SILVER, 1)
    expect(detectAt(frontGoldWithBackup, move).some((h) => h.name === '割り打ちの銀')).toBe(false)

    // 対象が銀・銀 (金・飛ではない) の場合は対象外
    const nonGoldRook = emptyPosition()
    nonGoldRook.board.set(new Square(4, 6), new Piece(Color.WHITE, PieceType.SILVER))
    nonGoldRook.board.set(new Square(6, 6), new Piece(Color.WHITE, PieceType.SILVER))
    nonGoldRook.blackHand.add(PieceType.SILVER, 1)
    expect(detectAt(nonGoldRook, move).some((h) => h.name === '割り打ちの銀')).toBe(false)
  })

  test('たすきの銀は斜め前に飛車・対角線上の斜め後ろに金があり、着手先に相手の利きがない場合だけ検出する', () => {
    // 6四飛 (左斜め前) と 4六金 (右斜め後ろ) に対する 5五銀打 (紐なしでも成立)
    const safe = emptyPosition()
    safe.board.set(new Square(6, 4), new Piece(Color.WHITE, PieceType.ROOK))
    safe.board.set(new Square(4, 6), new Piece(Color.WHITE, PieceType.GOLD))
    safe.blackHand.add(PieceType.SILVER, 1)
    const move = new Move(
      PieceType.SILVER,
      new Square(5, 5),
      false,
      Color.BLACK,
      PieceType.SILVER,
      null,
    )
    expect(detectAt(safe, move).some((h) => h.name === 'たすきの銀')).toBe(true)

    // 自駒の紐 (5六歩) があっても成立
    const withFriendlyBackup = emptyPosition()
    withFriendlyBackup.board.set(new Square(6, 4), new Piece(Color.WHITE, PieceType.ROOK))
    withFriendlyBackup.board.set(new Square(4, 6), new Piece(Color.WHITE, PieceType.GOLD))
    withFriendlyBackup.board.set(new Square(5, 6), new Piece(Color.BLACK, PieceType.PAWN))
    withFriendlyBackup.blackHand.add(PieceType.SILVER, 1)
    expect(detectAt(withFriendlyBackup, move).some((h) => h.name === 'たすきの銀')).toBe(true)

    // 相手の駒 (5四金など) が着手先に利いている場合は対象外 (自駒の紐があっても対象外)
    const enemyAttacked = emptyPosition()
    enemyAttacked.board.set(new Square(6, 4), new Piece(Color.WHITE, PieceType.ROOK))
    enemyAttacked.board.set(new Square(4, 6), new Piece(Color.WHITE, PieceType.GOLD))
    enemyAttacked.board.set(new Square(5, 4), new Piece(Color.WHITE, PieceType.GOLD))
    enemyAttacked.board.set(new Square(5, 6), new Piece(Color.BLACK, PieceType.PAWN))
    enemyAttacked.blackHand.add(PieceType.SILVER, 1)
    expect(detectAt(enemyAttacked, move).some((h) => h.name === 'たすきの銀')).toBe(false)

    // 斜め前が金・斜め後ろが飛車は対象外
    const swapped = emptyPosition()
    swapped.board.set(new Square(6, 4), new Piece(Color.WHITE, PieceType.GOLD))
    swapped.board.set(new Square(4, 6), new Piece(Color.WHITE, PieceType.ROOK))
    swapped.board.set(new Square(5, 6), new Piece(Color.BLACK, PieceType.PAWN))
    swapped.blackHand.add(PieceType.SILVER, 1)
    expect(detectAt(swapped, move).some((h) => h.name === 'たすきの銀')).toBe(false)

    // 同じ側 (左斜め前 6四飛 と 左斜め後ろ 6六金) は対角線上ではないため対象外
    const sameSide = emptyPosition()
    sameSide.board.set(new Square(6, 4), new Piece(Color.WHITE, PieceType.ROOK))
    sameSide.board.set(new Square(6, 6), new Piece(Color.WHITE, PieceType.GOLD))
    sameSide.blackHand.add(PieceType.SILVER, 1)
    expect(detectAt(sameSide, move).some((h) => h.name === 'たすきの銀')).toBe(false)
  })

  test('ふんどしの桂は銀(成銀)・金・角(馬)・飛(龍)・玉の2枚両取りで SEE が損しない場合だけ検出する', () => {
    // 玉 + 金の両取りもふんどしの桂として検出する
    const kingAndGold = emptyPosition()
    kingAndGold.board.remove(new Square(9, 1))
    kingAndGold.board.set(new Square(4, 3), new Piece(Color.WHITE, PieceType.KING))
    kingAndGold.board.set(new Square(6, 3), new Piece(Color.WHITE, PieceType.GOLD))
    kingAndGold.blackHand.add(PieceType.KNIGHT, 1)
    const move = new Move(
      PieceType.KNIGHT,
      new Square(5, 5),
      false,
      Color.BLACK,
      PieceType.KNIGHT,
      null,
    )
    expect(detectAt(kingAndGold, move).some((h) => h.name === 'ふんどしの桂')).toBe(true)

    // 桂 + と金 (銀以上ではない) はふんどしの桂ではない
    const minorTargets = emptyPosition()
    minorTargets.board.set(new Square(4, 3), new Piece(Color.WHITE, PieceType.KNIGHT))
    minorTargets.board.set(new Square(6, 3), new Piece(Color.WHITE, PieceType.PROM_PAWN))
    minorTargets.blackHand.add(PieceType.KNIGHT, 1)
    expect(detectAt(minorTargets, move).some((h) => h.name === 'ふんどしの桂')).toBe(false)
  })

  test('王手飛車は角・馬限定で、同銀等で損せず取り返される形は弾く', () => {
    // 安全な角打ちの王手飛車
    const safe = emptyPosition()
    safe.board.set(new Square(2, 2), new Piece(Color.WHITE, PieceType.ROOK))
    safe.blackHand.add(PieceType.BISHOP, 1)
    const bishopDrop = new Move(
      PieceType.BISHOP,
      new Square(5, 5),
      false,
      Color.BLACK,
      PieceType.BISHOP,
      null,
    )
    expect(detectAt(safe, bishopDrop).some((h) => h.name === '王手飛車')).toBe(true)

    // 角を取って王手飛車の形になっても、直後に銀でタダ取りされる場合は王手飛車にしない
    const recapture = emptyPosition()
    recapture.board.set(new Square(2, 2), new Piece(Color.WHITE, PieceType.ROOK))
    recapture.board.set(new Square(5, 5), new Piece(Color.WHITE, PieceType.BISHOP))
    recapture.board.set(new Square(5, 4), new Piece(Color.WHITE, PieceType.SILVER))
    recapture.board.set(new Square(7, 7), new Piece(Color.BLACK, PieceType.BISHOP))
    const captureMove = new Move(
      new Square(7, 7),
      new Square(5, 5),
      false,
      Color.BLACK,
      PieceType.BISHOP,
      PieceType.BISHOP,
    )
    expect(detectAt(recapture, captureMove).some((h) => h.name === '王手飛車')).toBe(false)

    // 金の隣接王手 + 飛車当たりは角・馬ではないため対象外
    const goldCheck = emptyPosition()
    goldCheck.board.set(new Square(8, 2), new Piece(Color.WHITE, PieceType.ROOK))
    goldCheck.blackHand.add(PieceType.GOLD, 1)
    const goldDrop = new Move(PieceType.GOLD, new Square(9, 2), false, Color.BLACK, PieceType.GOLD, null)
    expect(detectAt(goldCheck, goldDrop).some((h) => h.name === '王手飛車')).toBe(false)
  })

  test('たたきの歩は叩かれた駒が取れて SEE で相手が得をする (実質タダ) 場合だけ検出し、歩・角・桂の頭や紐付き歩は弾く', () => {
    const move = new Move(PieceType.PAWN, new Square(7, 6), false, Color.BLACK, PieceType.PAWN, null)

    // 銀の頭へのタダの歩打ち → たたきの歩
    const silverHead = emptyPosition()
    silverHead.board.set(new Square(7, 5), new Piece(Color.WHITE, PieceType.SILVER))
    silverHead.blackHand.add(PieceType.PAWN, 1)
    expect(detectAt(silverHead, move).some((h) => h.name === 'たたきの歩')).toBe(true)

    // 相手の歩の頭 (合わせの歩) → 対象外
    const pawnHead = emptyPosition()
    pawnHead.board.set(new Square(7, 5), new Piece(Color.WHITE, PieceType.PAWN))
    pawnHead.blackHand.add(PieceType.PAWN, 1)
    const pawnNames = new Set(detectAt(pawnHead, move).map((h) => h.name))
    expect(pawnNames.has('合わせの歩')).toBe(true)
    expect(pawnNames.has('たたきの歩')).toBe(false)

    // 角の頭・桂の頭 (叩かれた駒自身がその歩を取れない) → 対象外
    const bishopHead = emptyPosition()
    bishopHead.board.set(new Square(7, 5), new Piece(Color.WHITE, PieceType.BISHOP))
    bishopHead.blackHand.add(PieceType.PAWN, 1)
    expect(detectAt(bishopHead, move).some((h) => h.name === 'たたきの歩')).toBe(false)

    const knightHead = emptyPosition()
    knightHead.board.set(new Square(7, 5), new Piece(Color.WHITE, PieceType.KNIGHT))
    knightHead.blackHand.add(PieceType.PAWN, 1)
    expect(detectAt(knightHead, move).some((h) => h.name === 'たたきの歩')).toBe(false)

    // 紐が付いていて銀で取ると取り返されて相手が損をする形 → 対象外
    const defended = emptyPosition()
    defended.board.set(new Square(7, 5), new Piece(Color.WHITE, PieceType.SILVER))
    defended.board.set(new Square(7, 7), new Piece(Color.BLACK, PieceType.GOLD))
    defended.blackHand.add(PieceType.PAWN, 1)
    expect(detectAt(defended, move).some((h) => h.name === 'たたきの歩')).toBe(false)

    // 同銀・同桂・同馬の「銀 vs 桂+歩」は YaneuraOu 駒価値で収支 0 → 対象外
    const silverVsKnightPawn = emptyPosition()
    silverVsKnightPawn.board.set(new Square(7, 5), new Piece(Color.WHITE, PieceType.SILVER))
    silverVsKnightPawn.board.set(new Square(6, 5), new Piece(Color.WHITE, PieceType.HORSE))
    silverVsKnightPawn.board.set(new Square(6, 8), new Piece(Color.BLACK, PieceType.KNIGHT))
    silverVsKnightPawn.blackHand.add(PieceType.PAWN, 1)
    expect(detectAt(silverVsKnightPawn, move).some((h) => h.name === 'たたきの歩')).toBe(false)

    // 同金・同銀・同玉の「金 vs 銀+歩」は YaneuraOu 駒価値で +45 (< 歩 90) → 対象外
    const goldVsSilverPawn = emptyPosition()
    goldVsSilverPawn.board.remove(new Square(9, 1))
    goldVsSilverPawn.board.set(new Square(7, 5), new Piece(Color.WHITE, PieceType.KING))
    goldVsSilverPawn.board.set(new Square(6, 5), new Piece(Color.WHITE, PieceType.GOLD))
    goldVsSilverPawn.board.set(new Square(7, 7), new Piece(Color.BLACK, PieceType.SILVER))
    goldVsSilverPawn.blackHand.add(PieceType.PAWN, 1)
    expect(detectAt(goldVsSilverPawn, move).some((h) => h.name === 'たたきの歩')).toBe(false)
  })

  test('焦点の歩は複数の敵利きが交差するマスへ実質タダで打つ手 (たたきの歩重複除く) を検出し、格言も立つ', () => {
    const pos = emptyPosition()
    pos.board.set(new Square(5, 1), new Piece(Color.WHITE, PieceType.ROOK))
    pos.board.set(new Square(1, 1), new Piece(Color.WHITE, PieceType.BISHOP))
    pos.blackHand.add(PieceType.PAWN, 1)
    const move = new Move(PieceType.PAWN, new Square(5, 5), false, Color.BLACK, PieceType.PAWN, null)
    const hits = detectAt(pos, move)
    expect(hits.some((h) => h.name === '焦点の歩')).toBe(true)
    expect(hits.find((h) => h.name === '焦点の歩に好手あり')?.relation).toBe('pattern')

    // 目の前に敵駒がいる叩きの歩の形は焦点の歩と重複させない
    const tataki = emptyPosition()
    tataki.board.set(new Square(5, 4), new Piece(Color.WHITE, PieceType.GOLD))
    tataki.board.set(new Square(1, 1), new Piece(Color.WHITE, PieceType.BISHOP))
    tataki.blackHand.add(PieceType.PAWN, 1)
    expect(detectAt(tataki, move).some((h) => h.name === '焦点の歩')).toBe(false)
  })

  test('垂れ歩は敵陣2〜4段目の前空きマスに損せず打つ手だけを検出する', () => {
    const safe = emptyPosition()
    safe.blackHand.add(PieceType.PAWN, 1)
    const drop = new Move(PieceType.PAWN, new Square(2, 4), false, Color.BLACK, PieceType.PAWN, null)
    expect(detectAt(safe, drop).some((h) => h.name === '垂れ歩')).toBe(true)

    // タダ取りされる歩打ちは SEE で弾く
    const hanging = emptyPosition()
    hanging.board.set(new Square(1, 3), new Piece(Color.WHITE, PieceType.GOLD))
    hanging.blackHand.add(PieceType.PAWN, 1)
    expect(detectAt(hanging, drop).some((h) => h.name === '垂れ歩')).toBe(false)
  })

  test('歩頭の桂は相手の歩の頭 (FRONT_OF_MOVE) に桂を打つ手を検出する', () => {
    const pos = emptyPosition()
    pos.board.set(new Square(7, 3), new Piece(Color.WHITE, PieceType.PAWN))
    pos.blackHand.add(PieceType.KNIGHT, 1)
    const drop = new Move(PieceType.KNIGHT, new Square(7, 4), false, Color.BLACK, PieceType.KNIGHT, null)
    expect(detectAt(pos, drop).some((h) => h.name === '歩頭の桂')).toBe(true)

    // 相手の歩が後ろにある形は歩頭の桂ではない
    const behind = emptyPosition()
    behind.board.set(new Square(7, 5), new Piece(Color.WHITE, PieceType.PAWN))
    behind.blackHand.add(PieceType.KNIGHT, 1)
    expect(detectAt(behind, drop).some((h) => h.name === '歩頭の桂')).toBe(false)
  })

  test('桂の高跳び歩の餌食は violates として検出する', () => {
    const pos = emptyPosition()
    pos.board.set(new Square(3, 7), new Piece(Color.BLACK, PieceType.KNIGHT))
    pos.board.set(new Square(4, 4), new Piece(Color.WHITE, PieceType.PAWN))
    const move = new Move(
      new Square(3, 7),
      new Square(4, 5),
      false,
      Color.BLACK,
      PieceType.KNIGHT,
      null,
    )
    const hit = detectAt(pos, move).find((h) => h.name === '桂の高跳び歩の餌食')
    expect(hit?.kind).toBe('proverb')
    expect(hit?.relation).toBe('violates')
  })

  test('銀ばさみは両脇を自歩で挟み、銀の利きに歩しかなく、どの逃げ先でも SEE で歩と銀以上の交換になる場合だけ検出する', () => {
    const drop = new Move(PieceType.PAWN, new Square(5, 6), false, Color.BLACK, PieceType.PAWN, null)

    // 5五銀を6五歩・4五歩で挟み、5七金・6七金・4七金で前方も封鎖して5六歩打 → 銀ばさみ
    const trapped = emptyPosition()
    trapped.board.set(new Square(5, 5), new Piece(Color.WHITE, PieceType.SILVER))
    trapped.board.set(new Square(6, 5), new Piece(Color.BLACK, PieceType.PAWN))
    trapped.board.set(new Square(4, 5), new Piece(Color.BLACK, PieceType.PAWN))
    trapped.board.set(new Square(5, 7), new Piece(Color.BLACK, PieceType.GOLD))
    trapped.board.set(new Square(6, 7), new Piece(Color.BLACK, PieceType.GOLD))
    trapped.board.set(new Square(4, 7), new Piece(Color.BLACK, PieceType.GOLD))
    trapped.blackHand.add(PieceType.PAWN, 1)
    expect(detectAt(trapped, drop).some((h) => h.name === '銀ばさみ')).toBe(true)

    // 銀の利き (4六) に自金があると金銀交換になるため対象外
    const goldInReach = emptyPosition()
    goldInReach.board.set(new Square(5, 5), new Piece(Color.WHITE, PieceType.SILVER))
    goldInReach.board.set(new Square(6, 5), new Piece(Color.BLACK, PieceType.PAWN))
    goldInReach.board.set(new Square(4, 5), new Piece(Color.BLACK, PieceType.PAWN))
    goldInReach.board.set(new Square(5, 7), new Piece(Color.BLACK, PieceType.GOLD))
    goldInReach.board.set(new Square(6, 7), new Piece(Color.BLACK, PieceType.GOLD))
    goldInReach.board.set(new Square(4, 6), new Piece(Color.BLACK, PieceType.GOLD))
    goldInReach.blackHand.add(PieceType.PAWN, 1)
    expect(detectAt(goldInReach, drop).some((h) => h.name === '銀ばさみ')).toBe(false)

    // 5六歩に紐がなく同銀とタダ取りされる形は対象外
    const undefended = emptyPosition()
    undefended.board.set(new Square(5, 5), new Piece(Color.WHITE, PieceType.SILVER))
    undefended.board.set(new Square(6, 5), new Piece(Color.BLACK, PieceType.PAWN))
    undefended.board.set(new Square(4, 5), new Piece(Color.BLACK, PieceType.PAWN))
    undefended.blackHand.add(PieceType.PAWN, 1)
    expect(detectAt(undefended, drop).some((h) => h.name === '銀ばさみ')).toBe(false)
  })

  test('間接王手飛車は角・馬で飛車越しに敵玉を睨み、直後に損せず残る場合だけ検出する', () => {
    const safe = emptyPosition()
    safe.board.remove(new Square(9, 1))
    safe.board.set(new Square(4, 2), new Piece(Color.WHITE, PieceType.KING))
    safe.board.set(new Square(6, 4), new Piece(Color.WHITE, PieceType.ROOK))
    safe.blackHand.add(PieceType.BISHOP, 1)
    const drop = new Move(PieceType.BISHOP, new Square(8, 6), false, Color.BLACK, PieceType.BISHOP, null)
    expect(detectAt(safe, drop).some((h) => h.name === '間接王手飛車')).toBe(true)

    // 角交換のように直後に取り返される手は SEE で弾く
    const hanging = emptyPosition()
    hanging.board.remove(new Square(9, 1))
    hanging.board.set(new Square(4, 2), new Piece(Color.WHITE, PieceType.KING))
    hanging.board.set(new Square(6, 4), new Piece(Color.WHITE, PieceType.ROOK))
    hanging.board.set(new Square(8, 5), new Piece(Color.WHITE, PieceType.PAWN))
    hanging.blackHand.add(PieceType.BISHOP, 1)
    expect(detectAt(hanging, drop).some((h) => h.name === '間接王手飛車')).toBe(false)
  })

  test('十字飛車はと金を除き縦横どちらもタダ取りでき、飛車自身も損せず残る場合だけ検出する', () => {
    const drop = new Move(PieceType.ROOK, new Square(5, 5), false, Color.BLACK, PieceType.ROOK, null)

    // 縦 (5二銀) と横 (2五金) の両方がタダ取りできる飛車打ち → 十字飛車
    const safe = emptyPosition()
    safe.board.set(new Square(5, 2), new Piece(Color.WHITE, PieceType.SILVER))
    safe.board.set(new Square(2, 5), new Piece(Color.WHITE, PieceType.GOLD))
    safe.blackHand.add(PieceType.ROOK, 1)
    expect(detectAt(safe, drop).some((h) => h.name === '十字飛車')).toBe(true)

    // 片方がと金 (PROM_PAWN) の場合は対象外
    const withTokin = emptyPosition()
    withTokin.board.set(new Square(5, 2), new Piece(Color.WHITE, PieceType.PROM_PAWN))
    withTokin.board.set(new Square(2, 5), new Piece(Color.WHITE, PieceType.GOLD))
    withTokin.blackHand.add(PieceType.ROOK, 1)
    expect(detectAt(withTokin, drop).some((h) => h.name === '十字飛車')).toBe(false)

    // 片方に紐が付いていてタダ取りできない場合は対象外
    const defendedTarget = emptyPosition()
    defendedTarget.board.set(new Square(5, 2), new Piece(Color.WHITE, PieceType.SILVER))
    defendedTarget.board.set(new Square(2, 5), new Piece(Color.WHITE, PieceType.GOLD))
    defendedTarget.board.set(new Square(2, 4), new Piece(Color.WHITE, PieceType.PAWN))
    defendedTarget.blackHand.add(PieceType.ROOK, 1)
    expect(detectAt(defendedTarget, drop).some((h) => h.name === '十字飛車')).toBe(false)

    // 飛車自身が直後に取られる形は SEE で弾く
    const hangingRook = emptyPosition()
    hangingRook.board.set(new Square(5, 2), new Piece(Color.WHITE, PieceType.SILVER))
    hangingRook.board.set(new Square(2, 5), new Piece(Color.WHITE, PieceType.GOLD))
    hangingRook.board.set(new Square(5, 4), new Piece(Color.WHITE, PieceType.PAWN))
    hangingRook.blackHand.add(PieceType.ROOK, 1)
    expect(detectAt(hangingRook, drop).some((h) => h.name === '十字飛車')).toBe(false)
  })

  test('桂頭の銀は銀打ちで相手の桂の頭に打ち、王手ではなく相手の利きがない場合だけ検出する', () => {
    const safe = emptyPosition()
    safe.board.set(new Square(5, 4), new Piece(Color.WHITE, PieceType.KNIGHT))
    safe.blackHand.add(PieceType.SILVER, 1)
    const drop = new Move(PieceType.SILVER, new Square(5, 5), false, Color.BLACK, PieceType.SILVER, null)
    expect(detectAt(safe, drop).some((h) => h.name === '桂頭の銀')).toBe(true)

    // 盤上からの銀移動は対象外
    const moved = emptyPosition()
    moved.board.set(new Square(5, 4), new Piece(Color.WHITE, PieceType.KNIGHT))
    moved.board.set(new Square(5, 6), new Piece(Color.BLACK, PieceType.SILVER))
    const moveBoard = new Move(
      new Square(5, 6),
      new Square(5, 5),
      false,
      Color.BLACK,
      PieceType.SILVER,
      null,
    )
    expect(detectAt(moved, moveBoard).some((h) => h.name === '桂頭の銀')).toBe(false)

    // 王手になる銀打ちは対象外
    const checkDrop = emptyPosition()
    checkDrop.board.remove(new Square(9, 1))
    checkDrop.board.set(new Square(5, 4), new Piece(Color.WHITE, PieceType.KNIGHT))
    checkDrop.board.set(new Square(6, 4), new Piece(Color.WHITE, PieceType.KING))
    checkDrop.blackHand.add(PieceType.SILVER, 1)
    expect(detectAt(checkDrop, drop).some((h) => h.name === '桂頭の銀')).toBe(false)

    // 相手の利きがあるマスへの銀打ちは紐があっても対象外
    const attacked = emptyPosition()
    attacked.board.set(new Square(5, 4), new Piece(Color.WHITE, PieceType.KNIGHT))
    attacked.board.set(new Square(4, 4), new Piece(Color.WHITE, PieceType.GOLD))
    attacked.board.set(new Square(5, 6), new Piece(Color.BLACK, PieceType.PAWN))
    attacked.blackHand.add(PieceType.SILVER, 1)
    expect(detectAt(attacked, drop).some((h) => h.name === '桂頭の銀')).toBe(false)
  })

  test('田楽刺しは香打ちで手前の角と奥の価値ある敵駒を串刺しにし、SEE が損しない場合だけ検出する', () => {
    const pos = emptyPosition()
    pos.board.set(new Square(5, 4), new Piece(Color.WHITE, PieceType.BISHOP))
    pos.board.set(new Square(5, 2), new Piece(Color.WHITE, PieceType.GOLD))
    pos.blackHand.add(PieceType.LANCE, 1)
    const move = new Move(
      PieceType.LANCE,
      new Square(5, 6),
      false,
      Color.BLACK,
      PieceType.LANCE,
      null,
    )
    expect(detectAt(pos, move).some((h) => h.name === '田楽刺し')).toBe(true)

    // 手前が金 (角ではない) の串刺しは対象外
    const nonBishop = emptyPosition()
    nonBishop.board.set(new Square(5, 4), new Piece(Color.WHITE, PieceType.GOLD))
    nonBishop.board.set(new Square(5, 2), new Piece(Color.WHITE, PieceType.ROOK))
    nonBishop.blackHand.add(PieceType.LANCE, 1)
    expect(detectAt(nonBishop, move).some((h) => h.name === '田楽刺し')).toBe(false)

    // 打った香が直後に歩でタダ取りされる形は SEE で弾く
    const hanging = emptyPosition()
    hanging.board.set(new Square(5, 4), new Piece(Color.WHITE, PieceType.BISHOP))
    hanging.board.set(new Square(5, 2), new Piece(Color.WHITE, PieceType.GOLD))
    hanging.board.set(new Square(4, 5), new Piece(Color.WHITE, PieceType.SILVER))
    hanging.blackHand.add(PieceType.LANCE, 1)
    expect(detectAt(hanging, move).some((h) => h.name === '田楽刺し')).toBe(false)
  })
})

describe('recordTechniqueRules (履歴依存)', () => {
  test('継ぎ歩と連打の歩を履歴付きで検出する', () => {
    const pos = emptyPosition()
    pos.board.set(new Square(2, 5), new Piece(Color.BLACK, PieceType.PAWN))
    pos.board.set(new Square(2, 4), new Piece(Color.WHITE, PieceType.PAWN))
    pos.board.set(new Square(2, 3), new Piece(Color.WHITE, PieceType.PAWN))
    pos.board.set(new Square(3, 4), new Piece(Color.WHITE, PieceType.SILVER))
    pos.blackHand.add(PieceType.PAWN, 2)
    // 1: 2五歩→2四歩 (歩を取る) / 2: 2三歩→2四同歩 (歩で歩を取る) / 3: 2五歩打 (継ぎ歩)
    // 4: 3四銀→2五同銀 (2五の歩打を取られる) / 5: 2六歩打 (連打の歩)
    const detections = recordTechniqueRules(['2e2d', '2c2d', 'P*2e', '3d2e', 'P*2f'], {
      initial: pos,
    })
    const ply3 = detections.find((d) => d.ply === 3)
    const ply5 = detections.find((d) => d.ply === 5)
    expect(ply3?.techniques).toContain('継ぎ歩')
    expect(ply5?.techniques).toContain('連打の歩')
  })
})

describe('DSL 検証エラー', () => {
  test('構文エラー・意味エラーを投げる', () => {
    expect(() =>
      compileTechniqueDefinition({
        id: 'bad.syntax',
        kind: 'technique',
        name: 'bad',
        aliases: [],
        expression: 'piece(PAWN AND',
        relation: null,
        enabled: true,
        revision: 1,
      }),
    ).toThrow(ExpressionSyntaxError)

    expect(() =>
      compileTechniqueDefinition({
        id: 'bad.semantic',
        kind: 'technique',
        name: 'bad',
        aliases: [],
        expression: 'unknown_pred()',
        relation: null,
        enabled: true,
        revision: 1,
      }),
    ).toThrow(ExpressionSemanticError)
  })
})
