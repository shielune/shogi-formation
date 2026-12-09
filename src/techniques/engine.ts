import { type ImmutablePosition, type Move, Position } from 'tsshogi'
import type { Expr } from './ast.ts'
import { KNOWN_TECHNIQUE_DEFINITIONS } from './definitions.gen.ts'
import { evaluateExpression } from './evaluator.ts'
import { parseExpressionWithSpans } from './parser.ts'
import type {
  EvaluationContext,
  PlyTechniqueDetection,
  TechniqueDefinition,
  TechniqueHit,
} from './types.ts'
import { ExpressionSemanticError } from './types.ts'
import { collectExpressionIssues } from './validate.ts'

export interface CompiledTechniqueDefinition {
  readonly definition: TechniqueDefinition
  readonly expr: Expr
}

/**
 * DSLをparseして検査する。不正ならExpressionSyntaxError / ExpressionSemanticErrorを投げる。
 */
export const compileTechniqueDefinition = (
  definition: TechniqueDefinition,
): CompiledTechniqueDefinition => {
  const parsed = parseExpressionWithSpans(definition.expression)
  const [issue] = collectExpressionIssues(parsed)
  if (issue !== undefined) throw new ExpressionSemanticError(issue.message)
  return { definition, expr: parsed.expr }
}

export const compileTechniqueDefinitions = (
  definitions: readonly TechniqueDefinition[],
): CompiledTechniqueDefinition[] => definitions.map(compileTechniqueDefinition)

const toHit = (definition: CompiledTechniqueDefinition): TechniqueHit => ({
  techniqueId: definition.definition.id,
  name: definition.definition.name,
  kind: definition.definition.kind,
  relation: definition.definition.relation,
})

/**
 * enabledな定義集合を1手に対して評価する。techniqueを先に評価し、そのヒット名
 * (aliases込み) をtechniqueNamesへ合成してからproverbを評価するので、
 * proverbはtechnique(名前)で同じ手の手筋判定を参照できる。
 */
export const evaluateTechniqueDefinitions = (
  definitions: readonly CompiledTechniqueDefinition[],
  context: EvaluationContext,
): TechniqueHit[] => {
  const enabled = definitions.filter((definition) => definition.definition.enabled)
  const techniques = enabled.filter((definition) => definition.definition.kind === 'technique')
  const proverbs = enabled.filter((definition) => definition.definition.kind === 'proverb')

  const techniqueHits = techniques.filter((definition) =>
    evaluateExpression(definition.expr, context),
  )
  const detectedNames = new Set([
    ...context.techniqueNames,
    ...techniqueHits.flatMap((definition) => [
      definition.definition.name,
      ...definition.definition.aliases,
    ]),
  ])
  const proverbContext: EvaluationContext = { ...context, techniqueNames: detectedNames }
  const proverbHits = proverbs.filter((definition) =>
    evaluateExpression(definition.expr, proverbContext),
  )

  return [...techniqueHits, ...proverbHits].map(toHit)
}

let cachedKnownCompiled: readonly CompiledTechniqueDefinition[] | null = null

/** 組み込み126定義を初回呼び出し時にコンパイルしてキャッシュする。 */
export const getKnownCompiledTechniques = (): readonly CompiledTechniqueDefinition[] => {
  if (cachedKnownCompiled === null) {
    cachedKnownCompiled = compileTechniqueDefinitions(KNOWN_TECHNIQUE_DEFINITIONS)
  }
  return cachedKnownCompiled
}

/**
 * 1手に対して手筋・格言DSL定義を評価する。
 * definitions を省略すると組み込み126定義を使う。
 */
export const detectTechniqueRulesAtMove = (
  move: Move,
  before: ImmutablePosition,
  after: ImmutablePosition,
  options?: {
    history?: readonly Move[]
    definitions?: readonly CompiledTechniqueDefinition[]
  },
): TechniqueHit[] => {
  const definitions = options?.definitions ?? getKnownCompiledTechniques()
  const context: EvaluationContext = {
    move,
    before,
    after,
    history: options?.history ?? [],
    techniqueNames: new Set(),
  }
  return evaluateTechniqueDefinitions(definitions, context)
}

/**
 * 棋譜全体 (Move列またはUSI文字列列) を初期局面から指し継ぎながら全手を判定する。
 * history を積むため、継ぎ歩・連打の歩のような履歴依存定義も発火する。
 */
export const recordTechniqueRules = (
  moves: readonly (Move | string)[],
  options?: {
    initial?: ImmutablePosition
    definitions?: readonly CompiledTechniqueDefinition[]
  },
): PlyTechniqueDetection[] => {
  const definitions = options?.definitions ?? getKnownCompiledTechniques()
  const position = (options?.initial ?? new Position()).clone()
  const history: Move[] = []
  const detections: PlyTechniqueDetection[] = []

  for (const [index, entry] of moves.entries()) {
    const move = typeof entry === 'string' ? position.createMoveByUSI(entry) : entry
    if (move === null) break
    const before = position.clone()
    if (!position.doMove(move, { ignoreValidation: true })) break
    const hits = evaluateTechniqueDefinitions(definitions, {
      move,
      before,
      after: position.clone(),
      history,
      techniqueNames: new Set(),
    })
    history.push(move)
    if (hits.length === 0) continue
    detections.push({
      ply: index + 1,
      color: move.color,
      hits,
      techniques: hits.filter((hit) => hit.kind === 'technique').map((hit) => hit.name),
      proverbs: hits.filter((hit) => hit.kind === 'proverb').map((hit) => hit.name),
    })
  }

  return detections
}
