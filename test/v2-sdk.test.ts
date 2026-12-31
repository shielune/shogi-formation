// `shogi-formation/v2` の入口: 読み書きの往復、v1 の変換、走査器の持ち方とまとめ走査。
// 定義の意味は v2-conformance.test.ts が見る。

import { beforeAll, describe, expect, test } from 'bun:test'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import {
  type CatalogIR,
  type CatalogKind,
  type EntryIR,
  formatV2Catalog,
  formatV2Entry,
  type FormationIR,
  loadV2Runtime,
  type MigrationResult,
  parseAndValidateV2Catalog,
  parseAndValidateV2Single,
  parseV1ToIR,
  V2CompileError,
  V2Engine,
  V2Error,
  type V2Runtime,
  validateLinkedIR,
} from '../src/v2/index.ts'

let runtime: V2Runtime

beforeAll(async () => {
  runtime = await loadV2Runtime()
})

const castle = (body: string) => `version: 2\nkind: castle\n\n${body}`
const strategy = (body: string) => `version: 2\nkind: strategy\n\n${body}`
const emptyCatalog = (kind: CatalogKind): CatalogIR => ({ schemaVersion: 2, kind, entries: [] })

function irOf(text: string): CatalogIR {
  const { ir, diagnostics } = runtime.parseAndValidateCatalog(text)
  expect(diagnostics.filter((d) => d.severity === 'error')).toEqual([])
  if (ir === null) throw new Error('the catalog was not parsed')
  return ir
}

const moves = (text: string) => (text === '' ? [] : text.split(' '))

const RANGING = strategy('=== name: 四間飛車\nwhere: R in file 6\n')
const BOXED = castle('=== name: 左の玉\nwhere: K in files 6..9\n')

describe('loadV2Runtime', () => {
  test('returns the same instance every time', async () => {
    const [a, b] = await Promise.all([loadV2Runtime(), loadV2Runtime()])
    expect(a).toBe(b)
    expect(a).toBe(runtime)
  })

  test('the module-level functions agree with the runtime methods', async () => {
    expect(await parseAndValidateV2Catalog(RANGING)).toEqual(
      runtime.parseAndValidateCatalog(RANGING),
    )
  })
})

// 書けるヘッダを全部使う。書き方は正規形 (formatV2 の出力そのもの)
const CANONICAL: ReadonlyArray<readonly [string, string]> = [
  ['a bare region', RANGING],
  [
    'metadata and a group',
    strategy(
      [
        '=== name: 振り飛車',
        'group: true',
        'aliases: 振飛車',
        'note: 飛車を振る # これも本文 https://example.com/a',
        '',
        '=== name: 四間飛車',
        'id: shiken',
        'role: motif',
        'aliases: 四間, 4間',
        'belongs_to: 振り飛車',
        'where: R in file 6',
        '',
      ].join('\n'),
    ),
  ],
  [
    'gating headers',
    strategy(
      [
        '=== name: 親',
        'where: R in files 5..9',
        '',
        '=== name: 子',
        'refines: 親',
        'requires: 親, any.親',
        'excludes: opponent.親',
        'evaluate: game_end',
        'ply: min 3, max 40',
        'no_drop: true',
        'igyoku: false',
        'where: R in file 6',
        '',
      ].join('\n'),
    ),
  ],
  [
    'cross-catalog reference',
    strategy('=== name: 戦法\nrequires: opponent.castle:美濃\nwhere: R in file 6\n'),
  ],
  [
    'history headers',
    strategy(
      [
        '=== name: 履歴',
        'bishop_exchange: any, recapture_within 5, max_ply 30',
        'hand: B*2 p',
        'unmoved: S 79',
        'unmoved: r 82',
        'path: R 28 -> 68 -> 78',
        'path: B 88 -> 22+',
        'path: [R +R] 28 -> 22',
        'finish: 88 > 22 + x B, 33 drop, 28 > 68 x _, 77 x [!P]',
        '',
      ].join('\n'),
    ),
  ],
  [
    'regions of every shape',
    strategy(
      [
        '=== name: 領域',
        'where: [R +R] in files 5..9',
        'where: r in files 6..9',
        'where: B in board',
        'where: P in rank 5',
        'where: S in ranks 6..8',
        'where: G in files 5..8, rank 8',
        '',
      ].join('\n'),
    ),
  ],
  [
    'grid tokens',
    strategy(
      [
        '=== name: 盤面',
        '',
        '. . . . . . . . .',
        '. . . . . . . . .',
        '. . [sg] . [!sg] . ~ . .',
        '. . . . . . . . .',
        '. . . . . . . . .',
        '. . . . . . . . .',
        '. ?1:G . ?1:G . . ?2:[SG] . ?2:[SG]',
        '. _ * . [SG] . [!SG] . .',
        '. . . . . . . . +R',
        '',
      ].join('\n'),
    ),
  ],
  [
    'multiple variants',
    strategy(
      [
        '=== name: 変化',
        'where: R in files 1..4',
        '',
        '--- variant: 甲',
        'ply: max 20',
        '. . . . . . . . .',
        '. . . . . . . . .',
        '. . . . . . . . .',
        '. . . . . . . . .',
        '. . . . . . . . .',
        '. . P . . . . . .',
        '. . . . . . . . .',
        '. . . . . . . . .',
        '. . . . . . . . .',
        '',
        '--- variant: 乙',
        'path: S 79 -> 68',
        '',
      ].join('\n'),
    ),
  ],
  [
    'castle roles',
    castle(
      [
        '=== name: 完成',
        'where: K in files 1..3',
        '',
        '=== name: 途中',
        'role: transitional',
        'where: K in files 4..6',
        '',
        '=== name: 居玉',
        'role: fallback',
        'evaluate: game_end',
        'igyoku: true',
        '',
      ].join('\n'),
    ),
  ],
  [
    'never exchanged',
    strategy('=== name: 角なし\nbishop_exchange: never, max_ply 20\nwhere: B in board\n'),
  ],
]

describe('round trips', () => {
  for (const [label, text] of CANONICAL) {
    test(`canonical text and IR survive a round trip: ${label}`, async () => {
      const first = await parseAndValidateV2Catalog(text)
      expect(first.ir).not.toBeNull()
      expect(first.diagnostics.filter((d) => d.severity === 'error')).toEqual([])
      const formatted = await formatV2Catalog(first.ir as CatalogIR)
      expect(formatted).toBe(text)
      const second = await parseAndValidateV2Catalog(formatted)
      expect(second.ir).toEqual(first.ir)
    })
  }

  test('piece sets are written in canonical order, whatever was typed', () => {
    const ir = irOf(strategy('=== name: 甲\nwhere: [+R R] in files 5..9\n'))
    expect(runtime.formatCatalog(ir)).toBe(
      strategy('=== name: 甲\nwhere: [R +R] in files 5..9\n'),
    )
  })

  test('non-canonical text is normalized and stays stable', () => {
    const messy = strategy(
      '# 覚え\n=== name: 甲\nwhere:  R   in  files 5..9   // 後ろのコメント\nfinish: 33 打\n',
    )
    const ir = irOf(messy)
    const once = runtime.formatCatalog(ir)
    expect(once).toBe(strategy('=== name: 甲\nwhere: R in files 5..9\nfinish: 33 drop\n'))
    expect(runtime.formatCatalog(irOf(once))).toBe(once)
  })

  test('a single definition is read without the file preamble and written with version 2', async () => {
    const { ir, diagnostics } = await parseAndValidateV2Single(
      '=== name: 単独\nwhere: R in file 6\n',
      'strategy',
    )
    expect(diagnostics).toEqual([])
    const text = await formatV2Entry(ir as EntryIR)
    expect(text).toBe('version: 2\n=== name: 単独\nwhere: R in file 6\n')
    expect((await parseAndValidateV2Single(text, 'strategy')).ir).toEqual(ir)
  })

  test('the default role follows the requested catalog kind', async () => {
    const text = '=== name: 甲\nwhere: K in file 2\n'
    const asCastle = await parseAndValidateV2Single(text, 'castle')
    const asStrategy = await parseAndValidateV2Single(text, 'strategy')
    expect((asCastle.ir as FormationIR).role).toBe('complete')
    expect((asStrategy.ir as FormationIR).role).toBe('opening')
  })

  test('the IR has the documented shape', () => {
    const [entry] = irOf(RANGING).entries
    expect(entry).toEqual({
      entryType: 'formation',
      id: '四間飛車',
      name: '四間飛車',
      aliases: [],
      note: null,
      belongsTo: [],
      role: 'opening',
      refines: [],
      requires: [],
      excludes: [],
      evaluate: 'on_move',
      shared: {
        ply: null,
        noDrop: false,
        bishopExchange: null,
        igyoku: null,
        regions: [{ owner: 'self', pieces: ['R'], files: [6, 6], ranks: [1, 9] }],
        hands: [],
        unmoved: [],
        paths: [],
        finishMoves: [],
      },
      variants: [
        {
          label: null,
          constraints: {
            ply: null,
            noDrop: false,
            bishopExchange: null,
            igyoku: null,
            regions: [],
            hands: [],
            unmoved: [],
            paths: [],
            finishMoves: [],
          },
          cells: [],
          gridOrGroups: [],
        },
      ],
    })
  })

  test('recapture_within defaults to 3, or unbounded for never', () => {
    const ir = irOf(
      strategy(
        '=== name: 甲\nbishop_exchange: any\n\n=== name: 乙\nbishop_exchange: never\nwhere: B in board\n',
      ),
    )
    const rules = ir.entries.map((e) => (e as FormationIR).shared.bishopExchange)
    expect(rules).toEqual([
      { initiator: 'any', recaptureWithin: 3, maxPly: null },
      { initiator: 'never', recaptureWithin: null, maxPly: null },
    ])
  })

  test('formatting an IR the text cannot express throws V2Error', async () => {
    await expect(formatV2Catalog(emptyCatalog('castle'))).rejects.toThrow(V2Error)
  })

  test('formatting a structurally broken IR throws V2Error naming the path', () => {
    const broken = { schemaVersion: 2, kind: 'castle', entries: [{ entryType: 'formation' }] }
    expect(() => runtime.formatCatalog(broken as unknown as CatalogIR)).toThrow('$.entries[0]')
  })

  test('an unknown catalog kind is rejected before reaching WASM', () => {
    expect(() => runtime.parseAndValidateSingle('', 'other' as CatalogKind)).toThrow(V2Error)
  })

  test('empty input is a diagnostic, not a crash', async () => {
    const { ir, diagnostics } = await parseAndValidateV2Catalog('')
    expect(ir).toBeNull()
    expect(diagnostics.map((d) => d.code)).toContain('E000')
  })
})

const read = (file: string) => readFileSync(join(import.meta.dir, '..', 'data', file), 'utf8')

// Phase 0 で直る予定の壊れた定義。直れば指摘が減るだけ
const KNOWN_BROKEN = ['E001 陽動振り飛車', 'E006 新型雁木', 'E016 戸辺流4→3戦法']

describe('v1 to v2 on the real catalogs', () => {
  let results: { kind: CatalogKind; migrated: MigrationResult; ir: CatalogIR }[]

  beforeAll(async () => {
    results = await Promise.all(
      (['castle', 'strategy'] as const).map(async (kind) => {
        const file = kind === 'castle' ? 'castles.txt' : 'strategies.txt'
        const migrated = await parseV1ToIR(read(file), kind)
        if (migrated.ir === null) throw new Error(`${file} was not migrated`)
        return { kind, migrated, ir: migrated.ir }
      }),
    )
  })

  test('every definition is carried over', () => {
    for (const { kind, ir } of results) {
      const file = kind === 'castle' ? 'castles.txt' : 'strategies.txt'
      const sections = read(file).match(/^=== name:/gm) ?? []
      expect(ir.kind).toBe(kind)
      expect(ir.entries.length).toBe(sections.length)
      expect(ir.entries.length).toBeGreaterThan(50)
    }
  })

  test('the only errors are the known broken definitions', () => {
    const errors = results.flatMap(({ migrated }) =>
      migrated.diagnostics
        .filter((d) => d.severity === 'error')
        .map((d) => `${d.code} ${d.definition}`),
    )
    for (const error of errors) expect(KNOWN_BROKEN).toContain(error)
  })

  test('diagnostics point into the v1 text', () => {
    for (const { migrated } of results) {
      for (const diagnostic of migrated.diagnostics) {
        expect(diagnostic.span?.line).toBeGreaterThan(0)
      }
    }
  })

  test('advisories carry a kind, a definition and a line', () => {
    const advisories = results.flatMap(({ migrated }) => migrated.advisories)
    expect(advisories.length).toBeGreaterThan(0)
    for (const advisory of advisories) {
      expect(advisory.definition).not.toBe('')
      expect(advisory.line).toBeGreaterThan(0)
      expect(advisory.message).not.toBe('')
    }
    expect(new Set(advisories.map((a) => a.kind))).toContain('bishop_exchange_unbounded')
  })

  test('the whole migrated catalog round-trips through canonical v2 text', async () => {
    for (const { ir } of results) {
      const text = await formatV2Catalog(ir)
      const reparsed = await parseAndValidateV2Catalog(text)
      expect(reparsed.ir).toEqual(ir)
      expect(await formatV2Catalog(reparsed.ir as CatalogIR)).toBe(text)
    }
  })

  test('every migrated definition round-trips on its own, as stored in D1', () => {
    for (const { kind, ir } of results) {
      for (const entry of ir.entries) {
        const text = runtime.formatEntry(entry)
        expect(text.startsWith('version: 2\n=== name: ')).toBe(true)
        expect(runtime.parseAndValidateSingle(text, kind).ir).toEqual(entry)
      }
    }
  })

  test('the migrated catalogs link and scan once the broken ones are removed', async () => {
    const broken = new Set(KNOWN_BROKEN.map((error) => error.slice(5)))
    const [castles, strategies] = results.map(({ ir }): CatalogIR => ({
      ...ir,
      entries: ir.entries
        .filter((entry) => !broken.has(entry.name))
        .map((entry) => {
          const belongsTo = entry.belongsTo.filter((name) => !broken.has(name))
          if (entry.entryType === 'group') return { ...entry, belongsTo }
          return {
            ...entry,
            belongsTo,
            refines: entry.refines.filter((name) => !broken.has(name)),
            requires: entry.requires.filter(({ target }) => !broken.has(target)),
          }
        }),
    }))
    if (castles === undefined || strategies === undefined) throw new Error('missing a catalog')
    const linked = await validateLinkedIR(castles, strategies)
    expect(linked.filter((d) => d.severity === 'error')).toEqual([])
    const engine = await V2Engine.create(castles, strategies)
    const game = engine.scanGame(moves('7g7f 3c3d 2g2f 5c5d 2h5h 8b5b 5i4h 5a6b 4h3h 6b7b'))
    expect(game.legalPlies).toBe(10)
    expect(game.strategies.events.length).toBeGreaterThan(0)
    engine.dispose()
  })

  test('a broken v1 text returns no IR and an error', async () => {
    const result = await parseV1ToIR('=== name: 甲\nnonsense: 1\n', 'castle')
    expect(result.ir).toBeNull()
    expect(result.advisories).toEqual([])
    expect(result.diagnostics.some((d) => d.severity === 'error')).toBe(true)
  })
})

describe('validateLinkedIR', () => {
  const requiring = strategy('=== name: 甲\nrequires: castle:美濃\nwhere: R in file 6\n')

  test('a single catalog leaves cross-catalog references unchecked', async () => {
    expect((await parseAndValidateV2Catalog(requiring)).diagnostics).toEqual([])
  })

  test('linking reports a missing cross-catalog target', async () => {
    const found = await validateLinkedIR(irOf(BOXED), irOf(requiring))
    expect(found.map((d) => [d.code, d.catalog, d.definition])).toEqual([['E006', 'strategy', '甲']])
    expect(found[0]?.span).toBeNull()
  })

  test('linking reports a cycle across the catalogs', async () => {
    const castles = irOf(castle('=== name: 美濃\nrequires: strategy:甲\nwhere: K in file 2\n'))
    const found = await validateLinkedIR(castles, irOf(requiring))
    expect(found.map((d) => d.code)).toEqual(['E007'])
  })

  test('swapped catalogs are refused', async () => {
    const found = await validateLinkedIR(irOf(requiring), irOf(BOXED))
    expect(found.map((d) => d.code)).toEqual(['E000'])
  })

  test('a clean pair has no diagnostics', async () => {
    expect(await validateLinkedIR(irOf(BOXED), irOf(RANGING))).toEqual([])
  })
})

describe('V2Engine', () => {
  test('accepts DSL text and IR alike, and numbers castles before strategies', async () => {
    for (const [castles, strategies] of [
      [BOXED, RANGING],
      [irOf(BOXED), irOf(RANGING)],
    ] as const) {
      const engine = await V2Engine.create(castles, strategies)
      expect(engine.definitions).toEqual([
        { defId: 0, kind: 'castle', id: '左の玉', name: '左の玉' },
        { defId: 1, kind: 'strategy', id: '四間飛車', name: '四間飛車' },
      ])
      const game = engine.scanGame(['2h6h'])
      expect(game.strategies.events).toEqual([
        {
          defId: 1,
          kind: 'strategy',
          id: '四間飛車',
          name: '四間飛車',
          side: 'black',
          ply: 1,
          variantIndex: 0,
        },
      ])
      engine.dispose()
    }
  })

  test('either catalog may be empty', async () => {
    const engine = await V2Engine.create(emptyCatalog('castle'), RANGING)
    expect(engine.scanGame(['2h6h']).castles.events).toEqual([])
    engine.compile(BOXED, emptyCatalog('strategy'))
    expect(engine.definitions.map((d) => d.kind)).toEqual(['castle'])
    engine.dispose()
  })

  test('compile returns the warnings', () => {
    const engine = new V2Engine(runtime)
    const warnings = engine.compile(emptyCatalog('castle'), strategy('=== name: 甲\npath: R 28\n'))
    expect(warnings.map((d) => [d.code, d.severity])).toEqual([['W001', 'warning']])
    engine.dispose()
  })

  test('compile errors throw with every diagnostic', async () => {
    const bad = strategy('=== name: 甲\nrequires: 居ない\n')
    const error = await V2Engine.create(BOXED, bad).catch((e: unknown) => e)
    expect(error).toBeInstanceOf(V2CompileError)
    expect((error as V2CompileError).diagnostics.map((d) => d.code)).toEqual(['E006'])
    expect((error as V2CompileError).message).toContain('E006')
  })

  test('syntax errors in both catalogs are reported together', () => {
    const engine = new V2Engine(runtime)
    let caught: unknown
    try {
      engine.compile('nonsense', 'nonsense')
    } catch (error) {
      caught = error
    }
    const found = (caught as V2CompileError).diagnostics.filter((d) => d.code === 'E000')
    expect(found.length).toBeGreaterThanOrEqual(2)
    expect(() => engine.scanGame([])).toThrow('no compiled catalogs')
    engine.dispose()
  })

  test('a failed recompile keeps the previous catalogs', async () => {
    const engine = await V2Engine.create(BOXED, RANGING)
    expect(() => engine.compile('nonsense', RANGING)).toThrow(V2CompileError)
    expect(engine.definitions).toHaveLength(2)
    expect(engine.scanGame(['2h6h']).strategies.events).toHaveLength(1)
    engine.dispose()
  })

  test('recompile replaces the catalogs', async () => {
    const engine = await V2Engine.create(BOXED, RANGING)
    engine.compile(BOXED, strategy('=== name: 中飛車\nwhere: R in file 5\n'))
    expect(engine.scanGame(['2h6h']).strategies.events).toEqual([])
    expect(engine.scanGame(['2h5h']).strategies.events[0]?.name).toBe('中飛車')
    engine.dispose()
  })

  test('dispose is idempotent and every later use throws', async () => {
    const engine = await V2Engine.create(BOXED, RANGING)
    expect(engine.disposed).toBe(false)
    engine.dispose()
    engine.dispose()
    expect(engine.disposed).toBe(true)
    expect(engine.definitions).toEqual([])
    expect(() => engine.scanGames([])).toThrow('disposed')
    expect(() => engine.scanGame(['2h6h'])).toThrow('disposed')
    expect(() => engine.inspectProgress([], 0, 'black')).toThrow('disposed')
    expect(() => engine.compile(BOXED, RANGING)).toThrow('disposed')
  })

  test('[Symbol.dispose] disposes', async () => {
    const engine = await V2Engine.create(BOXED, RANGING)
    engine[Symbol.dispose]()
    expect(engine.disposed).toBe(true)
  })

  test('a disposed engine never reaches the handle reused by a newer one', async () => {
    const old = await V2Engine.create(BOXED, RANGING)
    old.dispose()
    const next = await V2Engine.create(BOXED, strategy('=== name: 中飛車\nwhere: R in file 5\n'))
    expect(() => old.scanGame(['2h5h'])).toThrow('disposed')
    old.dispose()
    expect(next.scanGame(['2h5h']).strategies.events).toHaveLength(1)
    next.dispose()
  })

  test('engines are independent of each other', async () => {
    const a = await V2Engine.create(BOXED, RANGING)
    const b = await V2Engine.create(BOXED, strategy('=== name: 中飛車\nwhere: R in file 5\n'))
    expect(a.scanGame(['2h5h']).strategies.events).toEqual([])
    expect(b.scanGame(['2h5h']).strategies.events).toHaveLength(1)
    a.dispose()
    expect(b.scanGame(['2h5h']).strategies.events).toHaveLength(1)
    b.dispose()
  })
})

describe('batch scanning', () => {
  const GAMES = [
    moves('2h6h 3c3d 7g7f'),
    moves('7g7f 8b4b 2g2f'),
    moves('5i6h 3c3d'),
    moves(''),
    moves('7g7f 7g7f 2h6h'),
  ]
  const nth = (i: number) => GAMES[i % GAMES.length] as string[]
  let engine: V2Engine

  beforeAll(async () => {
    engine = await V2Engine.create(BOXED, RANGING)
  })

  for (const count of [0, 1, 10, 500, 2501]) {
    test(`${count} game(s) give the same answers as scanning one at a time`, () => {
      const single = GAMES.map((game) => engine.scanGame(game))
      const { games } = engine.scanGames(Array.from({ length: count }, (_, i) => nth(i)))
      expect(games).toHaveLength(count)
      expect(games).toEqual(Array.from({ length: count }, (_, i) => single[i % GAMES.length]!))
    })
  }

  test('scanning stops at the first illegal or unreadable move', () => {
    const { games } = engine.scanGames([nth(4), moves('2h6h xx 3c3d'), moves('9z9z')])
    expect(games.map((game) => game.legalPlies)).toEqual([1, 1, 0])
  })

  test('an empty game detects nothing', () => {
    expect(engine.scanGame([])).toEqual({
      legalPlies: 0,
      castles: { events: [], mainTags: { black: null, white: null } },
      strategies: { events: [], mainTags: { black: null, white: null } },
    })
  })

  test('rankedTags appear only when asked for', () => {
    expect(engine.scanGame(['2h6h']).strategies.rankedTags).toBeUndefined()
    const ranked = engine.scanGame(['2h6h'], { ranked: true }).strategies.rankedTags
    expect(ranked?.black.map((e) => e.name)).toEqual(['四間飛車'])
    expect(ranked?.white).toEqual([])
  })

  test('the input arrays are not modified', () => {
    const games = [moves('2h6h 3c3d')]
    const copy = structuredClone(games)
    engine.scanGames(games)
    expect(games).toEqual(copy)
  })
})
