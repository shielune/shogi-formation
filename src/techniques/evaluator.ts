import type { Expr } from './ast.ts'
import { predicateRegistry } from './predicates.ts'
import { type EvaluationContext, ExpressionSemanticError } from './types.ts'

export const evaluateExpression = (expr: Expr, context: EvaluationContext): boolean => {
  switch (expr.type) {
    case 'call': {
      const definition = predicateRegistry[expr.name]
      if (definition === undefined) {
        throw new ExpressionSemanticError(`unknown predicate: ${expr.name}`)
      }
      if (expr.args.length !== definition.params.length) {
        throw new ExpressionSemanticError(
          `${expr.name} expects ${definition.params.length} argument(s) but got ${expr.args.length}`,
        )
      }
      return definition.evaluate(context, expr.args)
    }
    case 'not':
      return !evaluateExpression(expr.operand, context)
    case 'and':
      return expr.operands.every((operand) => evaluateExpression(operand, context))
    case 'or':
      return expr.operands.some((operand) => evaluateExpression(operand, context))
  }
}
