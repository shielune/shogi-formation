export type { AndExpr, CallExpr, Expr, ExprArg, NotExpr, OrExpr } from './ast.ts'
export { KNOWN_TECHNIQUE_DEFINITIONS } from './definitions.gen.ts'
export {
  type CompiledTechniqueDefinition,
  compileTechniqueDefinition,
  compileTechniqueDefinitions,
  detectTechniqueRulesAtMove,
  evaluateTechniqueDefinitions,
  getKnownCompiledTechniques,
  recordTechniqueRules,
} from './engine.ts'
export { evaluateExpression } from './evaluator.ts'
export {
  type CallSpan,
  type ParsedExpression,
  parseExpression,
  parseExpressionWithSpans,
  type TextSpan,
} from './parser.ts'
export {
  type ExprParamKind,
  type PredicateDefinition,
  predicateRegistry,
} from './predicates.ts'
export {
  type AnchorNote,
  type AnchorPlacement,
  type BoardSquare,
  dnfTerms,
  type ExprLiteral,
  type GhostPlacement,
  MAX_TERMS,
  type PositionPhase,
  PROJECTION_KINDS,
  type ProjectionKind,
  projectTechnique,
  projectTerm,
  type RayPlacement,
  type RegionPlacement,
  type SideRef,
  type SquareConflict,
  type SquareNote,
  type SquarePlacement,
  type TechniqueProjection,
  type TermProjection,
} from './projection.ts'
export {
  countSkewered,
  fileFull,
  firstPieceOnRay,
  kingPieceClose,
  listLongChecks,
  type LongCheck,
  nextKnightCheck,
  noFriendlyAround,
  pinsToKing,
  type RayHit,
} from './rays.ts'
export { canCaptureWithoutLoss, countAttackers, pieceValue, staticExchangeGain } from './see.ts'
export {
  CAMP_SYMBOLS,
  COLOR_SYMBOLS,
  DIRECTION_OFFSETS,
  DIRECTION_SYMBOL_DOCS,
  findKingSquare,
  type MoveOffset,
  PIECE_CLASS_SYMBOL_DOCS,
  PIECE_SYMBOL_DOCS,
  POSITION_SYMBOLS,
  resolveColorSymbol,
  resolveDirectionSymbol,
  resolvePieceSetSymbol,
  resolvePieceSymbol,
  resolvePositionSymbol,
  resolveSquareSymbol,
  SQUARE_OFFSETS,
  SQUARE_SYMBOL_DOCS,
} from './symbols.ts'
export {
  ExpressionSyntaxError,
  type Token,
  type TokenType,
  tokenizeExpressionSource,
} from './tokenizer.ts'
export {
  type EvaluationContext,
  ExpressionSemanticError,
  type PlyTechniqueDetection,
  type ProverbRelation,
  type TechniqueDefinition,
  type TechniqueHit,
  type TechniqueKind,
  type TechniqueRelation,
} from './types.ts'
export {
  collectExpressionIssues,
  type ExpressionIssue,
  signatureOf,
  symbolsForParam,
  validateExpressionSource,
} from './validate.ts'
