export type ExprArg = string | number

export interface CallExpr {
  type: 'call'
  name: string
  args: ExprArg[]
}

export interface NotExpr {
  type: 'not'
  operand: Expr
}

export interface AndExpr {
  type: 'and'
  operands: Expr[]
}

export interface OrExpr {
  type: 'or'
  operands: Expr[]
}

export type Expr = CallExpr | NotExpr | AndExpr | OrExpr
