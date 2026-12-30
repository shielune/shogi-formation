//! パーサと検証器が返す指摘 (docs/dsl-v2.md §5)。

use super::ir::CatalogKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
}

impl Severity {
    pub const fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
        }
    }
}

macro_rules! codes {
    ($($(#[$doc:meta])* $code:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Code { $($(#[$doc])* $code),+ }

        impl Code {
            pub const ALL: &'static [Code] = &[$(Code::$code),+];

            pub const fn as_str(self) -> &'static str {
                match self { $(Code::$code => stringify!($code)),+ }
            }
        }
    };
}

codes! {
    /// 文法の誤りと、専用の番号を持たない構造の壊れ (名前の重複など)
    E000,
    /// 駒の枚数が足りない
    E001,
    /// 二歩
    E002,
    /// 行き所の無い駒
    E003,
    /// 手数の窓が空
    E004,
    /// 持駒にできない駒・枚数
    E005,
    /// 参照先が居ない
    E006,
    /// 参照の循環
    E007,
    /// 分類の節は前提にも詳細化の相手にもなれない
    E008,
    /// 最終手と盤面の矛盾
    E009,
    /// 81 升すべて `.` の盤面
    E010,
    /// 分類の節に条件か盤面がある
    E011,
    /// 1 度しか書けないヘッダの重複
    E012,
    /// 同じ番号の OR 群で駒指定が食い違う
    E013,
    /// 1 升だけの OR 群
    E014,
    /// 先後の混在・役割の不一致・`unmoved:` と盤面の矛盾・成れない駒の `+`
    E015,
    /// 前提の成立が手数の窓に間に合わない
    E016,
    /// 平手の初期配置で必ず成り立つ `path:`
    W001,
    /// 平手では成り立たない `unmoved:`
    W002,
    /// 1 つだけの `--- variant:`
    W003,
    /// 盤面の駒から当たり前に従う `where:`
    W004,
    /// 条件の無い定義
    W005,
}

impl Code {
    pub fn severity(self) -> Severity {
        if self >= Code::W001 {
            Severity::Warning
        } else {
            Severity::Error
        }
    }
}

/// 元の文書の 1 行の中の範囲。行も列も 1 始まりで、列は文字 (Unicode スカラ値) で数える
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    pub line: u32,
    pub column: u32,
    pub length: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: Code,
    pub severity: Severity,
    /// どちらのカタログの話か。種別を読む前の誤りでは None
    pub catalog: Option<CatalogKind>,
    pub definition: Option<String>,
    pub variant: Option<String>,
    /// 元の文書が無い (IR を直に検証した) ときは None
    pub span: Option<Span>,
    pub message: String,
}

impl Diagnostic {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Diagnostic {
            code,
            severity: code.severity(),
            catalog: None,
            definition: None,
            variant: None,
            span: None,
            message: message.into(),
        }
    }

    pub fn line(&self) -> Option<u32> {
        self.span.map(|span| span.line)
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.severity.as_str(), self.code.as_str())?;
        if let Some(span) = self.span {
            write!(f, " {}:{}", span.line, span.column)?;
        }
        if let Some(definition) = &self.definition {
            write!(f, " [{definition}")?;
            if let Some(variant) = &self.variant {
                write!(f, " / {variant}")?;
            }
            write!(f, "]")?;
        }
        write!(f, ": {}", self.message)
    }
}

/// ヘッダの種類。元の文書での位置を引く鍵
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Name,
    Id,
    Group,
    Aliases,
    Note,
    BelongsTo,
    Role,
    Refines,
    Requires,
    Excludes,
    Evaluate,
    Ply,
    NoDrop,
    BishopExchange,
    Igyoku,
    Where,
    Hand,
    Unmoved,
    Path,
    Finish,
    /// 盤面の行。番号は段 - 1
    Grid,
    /// `--- variant:` の行
    Variant,
}

/// 1 定義の中の、項目ごとの位置
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntrySpans {
    items: Vec<(Field, Option<usize>, Span)>,
}

impl EntrySpans {
    /// 書かれた順に足す。`variant` は変化の番号で、共通の条件なら None
    pub fn push(&mut self, field: Field, variant: Option<usize>, span: Span) {
        self.items.push((field, variant, span));
    }

    /// `index` 番目の項目の位置。無ければ同じ種類の先頭、変化の行、定義の行の順に代える
    pub fn find(&self, field: Field, variant: Option<usize>, index: usize) -> Option<Span> {
        let same = |field, variant| {
            self.items
                .iter()
                .filter(move |item| item.0 == field && item.1 == variant)
                .map(|item| item.2)
        };
        same(field, variant)
            .nth(index)
            .or_else(|| same(field, variant).next())
            .or_else(|| same(Field::Variant, variant).next())
            .or_else(|| same(Field::Name, None).next())
    }

    /// 変化が 1 つだけのとき、変化の中の位置を共通の条件の位置に均す
    pub(super) fn flatten_variant(&mut self) {
        for item in &mut self.items {
            item.1 = None;
        }
    }
}

/// カタログの項目と同じ並びの位置の表
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceMap {
    pub entries: Vec<EntrySpans>,
}
