//! Reads an Excel formula (the text of a worksheet's `<f>` element) and calculates it, so a
//! cell a formula reads can change and the formula's saved result can be made right again.
//!
//! Three questions are answered here. `Formula::reads` says which cells a formula can read.
//! `Formula::moved` gives a shared formula as it applies to another cell of its range.
//! `Formula::value` says what the formula comes to over the cells it is given.
//!
//! Nothing is guessed. `parse` gives `None` for text it cannot read exactly (a defined name, a
//! table reference, an array constant), and `value` gives `None` for a function it does not
//! calculate and for every case where what Excel would answer is in doubt. The caller then
//! leaves the workbook alone. Numbers are plain `f64`, as Excel's are; where Excel's answer
//! depends on its keeping 15 significant digits and the plain answer could differ, the answer
//! is `None`.

use super::spreadsheet::is_decimal;
use std::cmp::Ordering;
use std::ops::RangeInclusive;

// --- Limits and Excel's fixed numbers -----------------------------------------------------------

/// The longest formula Excel stores, in bytes here; longer text is refused.
const MAX_FORMULA_BYTES: usize = 8192;
/// How deep parentheses and calls may nest, which is Excel's own limit for calls.
const MAX_NESTING_DEPTH: usize = 64;
/// How tall a formula's syntax tree may be. A long chain such as `A1+A2+A3` is one level per
/// operator, and calculating walks down it.
const MAX_TREE_DEPTH: usize = 256;
/// The most cells one area may make a calculation visit; past it `value` gives `None`.
const MAX_AREA_CELLS: usize = 1 << 21;
/// The rows of a worksheet.
const SHEET_ROWS: usize = 1_048_576;
/// The columns of a worksheet (`A` to `XFD`).
const SHEET_COLUMNS: usize = 16_384;
/// The letters of the alphabet a column name counts in.
const COLUMN_LETTERS: usize = 26;
/// The digits of a number Excel keeps and shows.
const SIGNIFICANT_DIGITS: usize = 15;
/// Two numbers closer than this, relative to the larger, may be one number to Excel.
const DOUBT_RATIO: f64 = 1e-14;
/// The power of ten from which a number turned into text takes exponent form (`1E+15`).
const TEXT_EXPONENT_END: i32 = 15;
/// The power of ten below which a number turned into text takes exponent form (`1E-05`).
const TEXT_EXPONENT_START: i32 = -4;
/// What a percent sign divides by.
const PERCENT: f64 = 100.0;
/// The most characters a cell's text holds.
const MAX_TEXT_CHARS: usize = 32_767;
/// The most decimal places, either side of the point, that rounding scales by exactly.
const MAX_ROUNDING_PLACES: f64 = 22.0;
/// The quotient from which older Excel versions answer `MOD` with `#NUM!`.
const MOD_QUOTIENT_LIMIT: f64 = 134_217_728.0;
/// The prefix Excel writes before the name of a function newer than the file format.
const FUNCTION_PREFIX: &str = "_XLFN.";
/// How the two truth values are written.
const TRUE_TEXT: &str = "TRUE";
const FALSE_TEXT: &str = "FALSE";
/// Characters a sheet's name cannot hold; in a quoted name they mean another workbook or a
/// run of sheets.
const SHEET_NAME_FORBIDDEN: [char; 7] = ['[', ']', ':', '*', '?', '/', '\\'];
/// Characters, besides digits, that text Excel may read as a number, date or time is made of.
const NUMBER_MARKS: &str = " +-.,/:%$()eE€£¥";
/// How English month names start; text with a digit and one of these may be a date to Excel.
const MONTH_STARTS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
/// How a time of day's text ends.
const HALF_DAY_ENDS: [&str; 2] = ["am", "pm"];

// --- Values --------------------------------------------------------------------------------------

/// What a formula or a cell comes to.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// A cell that holds nothing.
    Empty,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(Wrong),
}

/// An Excel error value: `#DIV/0!`, `#VALUE!`, `#REF!`, `#NAME?`, `#NUM!`, `#N/A`, `#NULL!`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    DivideByZero,
    Value,
    Reference,
    Name,
    Number,
    NotAvailable,
    Null,
}

impl Wrong {
    /// Every error value.
    const ALL: [Wrong; 7] = [
        Wrong::DivideByZero,
        Wrong::Value,
        Wrong::Reference,
        Wrong::Name,
        Wrong::Number,
        Wrong::NotAvailable,
        Wrong::Null,
    ];

    /// The error as Excel writes it.
    pub fn text(self) -> &'static str {
        match self {
            Wrong::DivideByZero => "#DIV/0!",
            Wrong::Value => "#VALUE!",
            Wrong::Reference => "#REF!",
            Wrong::Name => "#NAME?",
            Wrong::Number => "#NUM!",
            Wrong::NotAvailable => "#N/A",
            Wrong::Null => "#NULL!",
        }
    }

    /// The error `text` writes, in either case.
    pub fn named(text: &str) -> Option<Self> {
        Wrong::ALL
            .into_iter()
            .find(|wrong| wrong.text().eq_ignore_ascii_case(text))
    }
}

/// A block of cells a formula reads: zero-based, inclusive. A whole column or row reaches
/// `usize::MAX`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    /// The sheet as the formula names it; `None` for the formula's own sheet.
    pub sheet: Option<String>,
    pub rows: RangeInclusive<usize>,
    pub columns: RangeInclusive<usize>,
}

/// The cells a formula is calculated from. `sheet` is `None` for the formula's own sheet, and
/// otherwise the name as the formula writes it.
pub trait Cells {
    /// What the cell holds; `Value::Empty` for a cell that holds nothing.
    fn value(&self, sheet: Option<&str>, row: usize, column: usize) -> Value;
    /// How many rows and columns the sheet holds, which bounds a whole-column or whole-row
    /// area. `None` for a sheet the workbook does not have.
    fn extent(&self, sheet: Option<&str>) -> Option<(usize, usize)>;
}

// --- The syntax tree -----------------------------------------------------------------------------

/// A parsed Excel formula (the text of an `<f>` element, no leading `=`).
#[derive(Clone, Debug, PartialEq)]
pub struct Formula {
    root: Expr,
}

/// One node of a formula.
#[derive(Clone, Debug, PartialEq)]
enum Expr {
    Number(f64),
    Text(String),
    Bool(bool),
    Error(Wrong),
    /// An argument left out between two commas, as in `IF(A1,,2)`.
    Omitted,
    Area(Reference),
    Negated(Box<Expr>),
    Percent(Box<Expr>),
    Binary(Operator, Box<Expr>, Box<Expr>),
    Call(Function, Vec<Expr>),
}

impl Expr {
    /// The nodes directly under this one, in the order they are written.
    fn children(&self) -> Vec<&Expr> {
        match self {
            Expr::Number(_)
            | Expr::Text(_)
            | Expr::Bool(_)
            | Expr::Error(_)
            | Expr::Omitted
            | Expr::Area(_) => Vec::new(),
            Expr::Negated(operand) | Expr::Percent(operand) => vec![operand],
            Expr::Binary(_, left, right) => vec![left, right],
            Expr::Call(_, arguments) => arguments.iter().collect(),
        }
    }

    /// The node as it reads `rows` down and `columns` right; `None` when a reference would
    /// leave the sheet.
    fn moved(&self, rows: isize, columns: isize) -> Option<Expr> {
        let moved_box = |operand: &Expr| Some(Box::new(operand.moved(rows, columns)?));
        Some(match self {
            Expr::Number(_) | Expr::Text(_) | Expr::Bool(_) | Expr::Error(_) | Expr::Omitted => {
                self.clone()
            }
            Expr::Area(reference) => Expr::Area(reference.moved(rows, columns)?),
            Expr::Negated(operand) => Expr::Negated(moved_box(operand)?),
            Expr::Percent(operand) => Expr::Percent(moved_box(operand)?),
            Expr::Binary(operator, left, right) => {
                Expr::Binary(*operator, moved_box(left)?, moved_box(right)?)
            }
            Expr::Call(function, arguments) => Expr::Call(
                *function,
                arguments
                    .iter()
                    .map(|argument| argument.moved(rows, columns))
                    .collect::<Option<_>>()?,
            ),
        })
    }
}

/// Whether a tree under `root` is taller than `MAX_TREE_DEPTH`.
fn is_too_deep(root: &Expr) -> bool {
    let mut pending = vec![(root, 1)];
    while let Some((expr, depth)) = pending.pop() {
        if depth > MAX_TREE_DEPTH {
            return true;
        }
        pending.extend(expr.children().into_iter().map(|child| (child, depth + 1)));
    }
    false
}

/// An operator between two operands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operator {
    Arithmetic(Arithmetic),
    /// `&`, which joins two texts.
    Join,
    Compare(Comparison),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arithmetic {
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Comparison {
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

impl Comparison {
    /// Whether the comparison holds for two things in this order.
    fn holds(self, ordering: Ordering) -> bool {
        match self {
            Comparison::Equal => ordering == Ordering::Equal,
            Comparison::NotEqual => ordering != Ordering::Equal,
            Comparison::Less => ordering == Ordering::Less,
            Comparison::LessOrEqual => ordering != Ordering::Greater,
            Comparison::Greater => ordering == Ordering::Greater,
            Comparison::GreaterOrEqual => ordering != Ordering::Less,
        }
    }

    /// Whether the comparison holds when all that is known is whether two things are the
    /// same; unknown for a comparison that needs an order.
    fn holds_for_sameness(self, same: bool) -> Calculated<bool> {
        match self {
            Comparison::Equal => Ok(same),
            Comparison::NotEqual => Ok(!same),
            Comparison::Less
            | Comparison::LessOrEqual
            | Comparison::Greater
            | Comparison::GreaterOrEqual => Err(Halt::Unknown),
        }
    }
}

/// The comparison signs, the two-character ones first so `<` does not take half of `<>`.
const COMPARISONS: [(&str, Comparison); 6] = [
    ("<>", Comparison::NotEqual),
    ("<=", Comparison::LessOrEqual),
    (">=", Comparison::GreaterOrEqual),
    ("<", Comparison::Less),
    (">", Comparison::Greater),
    ("=", Comparison::Equal),
];

/// The operators of each precedence level, loosest first.
const COMPARING: [(&str, Operator); 6] = [
    (COMPARISONS[0].0, Operator::Compare(COMPARISONS[0].1)),
    (COMPARISONS[1].0, Operator::Compare(COMPARISONS[1].1)),
    (COMPARISONS[2].0, Operator::Compare(COMPARISONS[2].1)),
    (COMPARISONS[3].0, Operator::Compare(COMPARISONS[3].1)),
    (COMPARISONS[4].0, Operator::Compare(COMPARISONS[4].1)),
    (COMPARISONS[5].0, Operator::Compare(COMPARISONS[5].1)),
];
const JOINING: [(&str, Operator); 1] = [("&", Operator::Join)];
const ADDING: [(&str, Operator); 2] = [
    ("+", Operator::Arithmetic(Arithmetic::Add)),
    ("-", Operator::Arithmetic(Arithmetic::Subtract)),
];
const MULTIPLYING: [(&str, Operator); 2] = [
    ("*", Operator::Arithmetic(Arithmetic::Multiply)),
    ("/", Operator::Arithmetic(Arithmetic::Divide)),
];
const RAISING: [(&str, Operator); 1] = [("^", Operator::Arithmetic(Arithmetic::Power))];

/// A function a formula calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Function {
    Sum,
    Average,
    Min,
    Max,
    Count,
    CountA,
    CountBlank,
    Product,
    Median,
    If,
    IfError,
    IfNa,
    And,
    Or,
    Not,
    True,
    False,
    Round,
    RoundUp,
    RoundDown,
    Int,
    Trunc,
    Abs,
    Sqrt,
    Power,
    Mod,
    Sign,
    Pi,
    Concatenate,
    Concat,
    Len,
    Left,
    Right,
    Mid,
    Upper,
    Lower,
    Trim,
    Exact,
    IsBlank,
    IsNumber,
    IsText,
    IsError,
    IsNa,
    SumIf,
    CountIf,
    AverageIf,
    SumIfs,
    CountIfs,
    AverageIfs,
    SumProduct,
    VLookup,
    HLookup,
    Index,
    Match,
    /// A function that reads cells its arguments do not name (`INDIRECT`, `OFFSET`, `CELL`).
    Reaching,
    /// Any other function: it parses, so what it reads is known, and is not calculated.
    NotCalculated,
}

/// Every function this module knows, by its name in capitals.
const FUNCTIONS: [(&str, Function); 57] = [
    ("SUM", Function::Sum),
    ("AVERAGE", Function::Average),
    ("MIN", Function::Min),
    ("MAX", Function::Max),
    ("COUNT", Function::Count),
    ("COUNTA", Function::CountA),
    ("COUNTBLANK", Function::CountBlank),
    ("PRODUCT", Function::Product),
    ("MEDIAN", Function::Median),
    ("IF", Function::If),
    ("IFERROR", Function::IfError),
    ("IFNA", Function::IfNa),
    ("AND", Function::And),
    ("OR", Function::Or),
    ("NOT", Function::Not),
    (TRUE_TEXT, Function::True),
    (FALSE_TEXT, Function::False),
    ("ROUND", Function::Round),
    ("ROUNDUP", Function::RoundUp),
    ("ROUNDDOWN", Function::RoundDown),
    ("INT", Function::Int),
    ("TRUNC", Function::Trunc),
    ("ABS", Function::Abs),
    ("SQRT", Function::Sqrt),
    ("POWER", Function::Power),
    ("MOD", Function::Mod),
    ("SIGN", Function::Sign),
    ("PI", Function::Pi),
    ("CONCATENATE", Function::Concatenate),
    ("CONCAT", Function::Concat),
    ("LEN", Function::Len),
    ("LEFT", Function::Left),
    ("RIGHT", Function::Right),
    ("MID", Function::Mid),
    ("UPPER", Function::Upper),
    ("LOWER", Function::Lower),
    ("TRIM", Function::Trim),
    ("EXACT", Function::Exact),
    ("ISBLANK", Function::IsBlank),
    ("ISNUMBER", Function::IsNumber),
    ("ISTEXT", Function::IsText),
    ("ISERROR", Function::IsError),
    ("ISNA", Function::IsNa),
    ("SUMIF", Function::SumIf),
    ("COUNTIF", Function::CountIf),
    ("AVERAGEIF", Function::AverageIf),
    ("SUMIFS", Function::SumIfs),
    ("COUNTIFS", Function::CountIfs),
    ("AVERAGEIFS", Function::AverageIfs),
    ("SUMPRODUCT", Function::SumProduct),
    ("VLOOKUP", Function::VLookup),
    ("HLOOKUP", Function::HLookup),
    ("INDEX", Function::Index),
    ("MATCH", Function::Match),
    ("INDIRECT", Function::Reaching),
    ("OFFSET", Function::Reaching),
    ("CELL", Function::Reaching),
];

impl Function {
    /// The function a formula writes as `name`, in either case and with or without the
    /// prefix of a newer function.
    fn named(name: &str) -> Function {
        let capitals = name.to_uppercase();
        let known = capitals.strip_prefix(FUNCTION_PREFIX).unwrap_or(&capitals);
        FUNCTIONS
            .iter()
            .find(|(name, _)| *name == known)
            .map_or(Function::NotCalculated, |(_, function)| *function)
    }
}

// --- References ----------------------------------------------------------------------------------

/// Whether a row or column number moves with the formula or was fixed with `$`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Anchor {
    Relative,
    Fixed,
}

/// One row or column number of a reference, zero-based.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Axis {
    index: usize,
    anchor: Anchor,
}

impl Axis {
    /// The number `by` further along a sheet of `limit` rows or columns; a fixed one stays.
    fn moved(self, by: isize, limit: usize) -> Option<Axis> {
        match self.anchor {
            Anchor::Fixed => Some(self),
            Anchor::Relative => {
                let index = self.index.checked_add_signed(by)?;
                (index < limit).then_some(Axis { index, ..self })
            }
        }
    }
}

/// The rows, or the columns, a reference covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    /// All of them, as the rows of `A:C`.
    Whole,
    /// From one to the other, in either order.
    Between(Axis, Axis),
}

impl Reach {
    /// The first and last number covered, on a sheet of `limit` rows or columns.
    fn bounds(self, limit: usize) -> (usize, usize) {
        match self {
            Reach::Whole => (0, limit - 1),
            Reach::Between(one, other) => (one.index.min(other.index), one.index.max(other.index)),
        }
    }

    /// The numbers covered, a whole reach running to `usize::MAX`.
    fn range(self) -> RangeInclusive<usize> {
        match self {
            Reach::Whole => 0..=usize::MAX,
            Reach::Between(..) => {
                let (first, last) = self.bounds(usize::MAX);
                first..=last
            }
        }
    }

    /// The reach `by` further along a sheet of `limit` rows or columns.
    fn moved(self, by: isize, limit: usize) -> Option<Reach> {
        match self {
            Reach::Whole => Some(Reach::Whole),
            Reach::Between(one, other) => Some(Reach::Between(
                one.moved(by, limit)?,
                other.moved(by, limit)?,
            )),
        }
    }
}

/// A cell, a range, whole columns or whole rows, as a formula writes them.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Reference {
    sheet: Option<String>,
    rows: Reach,
    columns: Reach,
}

impl Reference {
    /// The block of cells the reference names.
    fn area(&self) -> Area {
        Area {
            sheet: self.sheet.clone(),
            rows: self.rows.range(),
            columns: self.columns.range(),
        }
    }

    /// The reference `rows` down and `columns` right.
    fn moved(&self, rows: isize, columns: isize) -> Option<Reference> {
        Some(Reference {
            sheet: self.sheet.clone(),
            rows: self.rows.moved(rows, SHEET_ROWS)?,
            columns: self.columns.moved(columns, SHEET_COLUMNS)?,
        })
    }
}

/// One end of a reference as written: `B2`, `B` or `2`.
enum End {
    Cell { row: Axis, column: Axis },
    Column(Axis),
    Row(Axis),
}

/// Reads an optional `$` and then the characters `is_part` accepts, giving the anchor, those
/// characters and what follows them.
fn scan_anchored(text: &str, is_part: fn(char) -> bool) -> (Anchor, &str, &str) {
    let (anchor, body) = match text.strip_prefix('$') {
        Some(body) => (Anchor::Fixed, body),
        None => (Anchor::Relative, text),
    };
    let length = body.find(|c| !is_part(c)).unwrap_or(body.len());
    let (part, rest) = body.split_at(length);
    (anchor, part, rest)
}

/// Reads a column name (`B`, `$AA`) at the start of `text`; `None` when there is none on the
/// sheet.
fn scan_column(text: &str) -> Option<(Axis, &str)> {
    let (anchor, letters, rest) = scan_anchored(text, |c| c.is_ascii_alphabetic());
    let mut number = 0usize;
    for letter in letters.bytes() {
        let digit = usize::from(letter.to_ascii_uppercase() - b'A') + 1;
        number = number.checked_mul(COLUMN_LETTERS)?.checked_add(digit)?;
    }
    let index = number
        .checked_sub(1)
        .filter(|index| *index < SHEET_COLUMNS)?;
    Some((Axis { index, anchor }, rest))
}

/// Reads a row number (`2`, `$10`) at the start of `text`; `None` when there is none on the
/// sheet.
fn scan_row(text: &str) -> Option<(Axis, &str)> {
    let (anchor, digits, rest) = scan_anchored(text, |c| c.is_ascii_digit());
    let number: usize = digits.parse().ok()?;
    let index = number.checked_sub(1).filter(|index| *index < SHEET_ROWS)?;
    Some((Axis { index, anchor }, rest))
}

/// Reads one end of a reference at the start of `text`.
fn scan_end(text: &str) -> Option<(End, &str)> {
    let Some((column, rest)) = scan_column(text) else {
        return scan_row(text).map(|(row, rest)| (End::Row(row), rest));
    };
    match scan_row(rest) {
        Some((row, rest)) => Some((End::Cell { row, column }, rest)),
        None => Some((End::Column(column), rest)),
    }
}

/// The rows and columns between two ends. A lone end must be a cell, and two ends must be of
/// one kind.
fn span_ends(first: End, second: Option<End>) -> Option<(Reach, Reach)> {
    match (first, second) {
        (End::Cell { row, column }, None) => {
            Some((Reach::Between(row, row), Reach::Between(column, column)))
        }
        (
            End::Cell { row, column },
            Some(End::Cell {
                row: last_row,
                column: last_column,
            }),
        ) => Some((
            Reach::Between(row, last_row),
            Reach::Between(column, last_column),
        )),
        (End::Column(first), Some(End::Column(last))) => {
            Some((Reach::Whole, Reach::Between(first, last)))
        }
        (End::Row(first), Some(End::Row(last))) => {
            Some((Reach::Between(first, last), Reach::Whole))
        }
        (End::Cell { .. } | End::Column(_) | End::Row(_), _) => None,
    }
}

/// Whether `c` can be part of a function's, a sheet's or a defined name.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '.'
}

/// Whether what follows a reference shows it was not one: more of a name, a `$`, a sheet's
/// `!` or a second range colon.
fn continues_past_reference(rest: &str) -> bool {
    rest.starts_with(|c| is_word_char(c) || matches!(c, '$' | '!' | ':'))
}

/// Reads a reference without its sheet at the start of `text`: `A1`, `$A$1:B2`, `A:C`, `1:3`.
fn scan_reference(text: &str) -> Option<(Reach, Reach, &str)> {
    let (first, rest) = scan_end(text)?;
    let (second, rest) = match rest.strip_prefix(':') {
        Some(after) => {
            let (end, rest) = scan_end(after)?;
            (Some(end), rest)
        }
        None => (None, rest),
    };
    if continues_past_reference(rest) {
        return None;
    }
    let (rows, columns) = span_ends(first, second)?;
    Some((rows, columns, rest))
}

// --- Reading a formula's text --------------------------------------------------------------------

/// Reads a formula's text. `None` for text that is not a formula this module reads: one with
/// a defined name, a table reference, an array constant, the space or comma reference
/// operators, a reference to several sheets or to another workbook, or anything malformed.
pub fn parse(text: &str) -> Option<Formula> {
    if text.len() > MAX_FORMULA_BYTES {
        return None;
    }
    let body = text.trim_start();
    let mut parser = Parser {
        rest: body.strip_prefix('=').unwrap_or(body),
        depth: 0,
    };
    let root = parser.expression()?;
    parser.skip_spaces();
    if !parser.rest.is_empty() || is_too_deep(&root) {
        return None;
    }
    Some(Formula { root })
}

/// Reads a formula from the front of `rest`, one precedence level per method.
struct Parser<'a> {
    /// The text not yet read.
    rest: &'a str,
    /// How many parentheses and calls enclose the place being read.
    depth: usize,
}

impl<'a> Parser<'a> {
    /// Passes over spaces, tabs and line breaks.
    fn skip_spaces(&mut self) {
        self.rest = self.rest.trim_start();
    }

    /// Takes `token` from the front, saying whether it was there.
    fn take(&mut self, token: &str) -> bool {
        match self.rest.strip_prefix(token) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    /// Takes whichever of `operators` comes next, after any spaces.
    fn take_operator(&mut self, operators: &[(&str, Operator)]) -> Option<Operator> {
        self.skip_spaces();
        operators
            .iter()
            .find(|(sign, _)| self.take(sign))
            .map(|(_, operator)| *operator)
    }

    /// Reads operands joined left to right by any of `operators`.
    fn chain(
        &mut self,
        operators: &[(&str, Operator)],
        operand: fn(&mut Self) -> Option<Expr>,
    ) -> Option<Expr> {
        let mut left = operand(self)?;
        while let Some(operator) = self.take_operator(operators) {
            let right = operand(self)?;
            left = Expr::Binary(operator, Box::new(left), Box::new(right));
        }
        Some(left)
    }

    /// A whole expression: comparisons, which bind loosest.
    fn expression(&mut self) -> Option<Expr> {
        self.chain(&COMPARING, Self::joined)
    }

    fn joined(&mut self) -> Option<Expr> {
        self.chain(&JOINING, Self::added)
    }

    fn added(&mut self) -> Option<Expr> {
        self.chain(&ADDING, Self::multiplied)
    }

    fn multiplied(&mut self) -> Option<Expr> {
        self.chain(&MULTIPLYING, Self::raised)
    }

    fn raised(&mut self) -> Option<Expr> {
        self.chain(&RAISING, Self::percented)
    }

    /// An operand and the percent signs after it.
    fn percented(&mut self) -> Option<Expr> {
        let mut operand = self.signed()?;
        loop {
            self.skip_spaces();
            if !self.take("%") {
                return Some(operand);
            }
            operand = Expr::Percent(Box::new(operand));
        }
    }

    /// An operand and the signs before it. A minus binds tighter than `^`, so `-2^2` is 4; a
    /// plus changes nothing.
    fn signed(&mut self) -> Option<Expr> {
        let mut negations = 0;
        loop {
            self.skip_spaces();
            if self.take("-") {
                negations += 1;
            } else if !self.take("+") {
                break;
            }
        }
        let mut operand = self.operand()?;
        for _ in 0..negations {
            operand = Expr::Negated(Box::new(operand));
        }
        Some(operand)
    }

    /// One operand: a literal, a reference, a call or an expression in parentheses.
    fn operand(&mut self) -> Option<Expr> {
        match self.rest.chars().next()? {
            '(' => self.parenthesised(),
            '"' => self.quoted('"').map(Expr::Text),
            '#' => self.error_literal(),
            '\'' => self.quoted_sheet_area(),
            '$' => self.area(None),
            first if first.is_ascii_digit() || first == '.' => self.rows_or_number(),
            first if first.is_alphabetic() || first == '_' => self.word(),
            _ => None,
        }
    }

    /// An expression one level deeper, refused past `MAX_NESTING_DEPTH`.
    fn nested(&mut self) -> Option<Expr> {
        if self.depth == MAX_NESTING_DEPTH {
            return None;
        }
        self.depth += 1;
        let inner = self.expression();
        self.depth -= 1;
        inner
    }

    fn parenthesised(&mut self) -> Option<Expr> {
        self.rest = self.rest.strip_prefix('(')?;
        let inner = self.nested()?;
        self.skip_spaces();
        self.take(")").then_some(inner)
    }

    /// Text between two `quote` characters, where the quote written twice stands for itself.
    fn quoted(&mut self, quote: char) -> Option<String> {
        self.rest = self.rest.strip_prefix(quote)?;
        let mut text = String::new();
        loop {
            let close = self.rest.find(quote)?;
            text.push_str(&self.rest[..close]);
            self.rest = &self.rest[close + quote.len_utf8()..];
            if !self.rest.starts_with(quote) {
                return Some(text);
            }
            self.rest = &self.rest[quote.len_utf8()..];
            text.push(quote);
        }
    }

    /// An error value written out, such as `#N/A`.
    fn error_literal(&mut self) -> Option<Expr> {
        let wrong = Wrong::ALL.into_iter().find(|wrong| {
            let written = self.rest.get(..wrong.text().len());
            written.is_some_and(|written| written.eq_ignore_ascii_case(wrong.text()))
        })?;
        self.rest = &self.rest[wrong.text().len()..];
        Some(Expr::Error(wrong))
    }

    /// A reference on a sheet whose name is quoted: `'My sheet'!A1`.
    fn quoted_sheet_area(&mut self) -> Option<Expr> {
        let sheet = self.quoted('\'')?;
        if sheet.is_empty() || sheet.contains(SHEET_NAME_FORBIDDEN) || !self.take("!") {
            return None;
        }
        self.area(Some(sheet))
    }

    /// A reference on `sheet`, or on the formula's own sheet.
    fn area(&mut self, sheet: Option<String>) -> Option<Expr> {
        let (rows, columns, rest) = scan_reference(self.rest)?;
        self.rest = rest;
        Some(Expr::Area(Reference {
            sheet,
            rows,
            columns,
        }))
    }

    /// Whole rows (`1:3`) or, failing that, a number.
    fn rows_or_number(&mut self) -> Option<Expr> {
        self.area(None).or_else(|| self.number())
    }

    fn number(&mut self) -> Option<Expr> {
        let (literal, rest) = self.rest.split_at(number_length(self.rest));
        let number = literal
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())?;
        self.rest = rest;
        Some(Expr::Number(number))
    }

    /// Something that starts with a letter: a call, a sheet's name before `!`, `TRUE`, `FALSE`
    /// or a reference. A defined name is none of these and is refused.
    fn word(&mut self) -> Option<Expr> {
        let length = self
            .rest
            .find(|c| !is_word_char(c))
            .unwrap_or(self.rest.len());
        let (word, after) = self.rest.split_at(length);
        if let Some(arguments) = after.strip_prefix('(') {
            self.rest = arguments;
            return self.call(word);
        }
        if let Some(reference) = after.strip_prefix('!') {
            self.rest = reference;
            return self.area(Some(word.to_owned()));
        }
        let truth = [(TRUE_TEXT, true), (FALSE_TEXT, false)]
            .into_iter()
            .find(|(written, _)| word.eq_ignore_ascii_case(written));
        match truth {
            Some((_, truth)) => {
                self.rest = after;
                Some(Expr::Bool(truth))
            }
            None => self.area(None),
        }
    }

    /// The arguments of a call to `name`, the opening parenthesis already read.
    fn call(&mut self, name: &str) -> Option<Expr> {
        let function = Function::named(name);
        let mut arguments = Vec::new();
        self.skip_spaces();
        if self.take(")") {
            return Some(Expr::Call(function, arguments));
        }
        loop {
            arguments.push(self.argument()?);
            self.skip_spaces();
            if self.take(")") {
                return Some(Expr::Call(function, arguments));
            }
            if !self.take(",") {
                return None;
            }
        }
    }

    /// One argument, which may be left out.
    fn argument(&mut self) -> Option<Expr> {
        self.skip_spaces();
        if self.rest.starts_with([',', ')']) {
            return Some(Expr::Omitted);
        }
        self.nested()
    }
}

/// How many bytes at the start of `text` write a number: digits, a point and digits, and an
/// exponent when digits follow its `E`.
fn number_length(text: &str) -> usize {
    let digits =
        |text: &str| text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let mut length = digits(text);
    if let Some(fraction) = text[length..].strip_prefix('.') {
        length += 1 + digits(fraction);
    }
    let exponent = &text[length..];
    let Some(power) = exponent.strip_prefix(['e', 'E']) else {
        return length;
    };
    let power = power.strip_prefix(['+', '-']).unwrap_or(power);
    match digits(power) {
        0 => length,
        count => length + exponent.len() - power.len() + count,
    }
}

impl Formula {
    /// Every area the formula can read, in the order written. `None` when it can read cells
    /// its text does not name (`INDIRECT`, `OFFSET`, `CELL`), so it must be taken to read
    /// everything.
    pub fn reads(&self) -> Option<Vec<Area>> {
        let mut areas = Vec::new();
        let mut pending = vec![&self.root];
        while let Some(expr) = pending.pop() {
            if let Expr::Call(Function::Reaching, _) = expr {
                return None;
            }
            if let Expr::Area(reference) = expr {
                areas.push(reference.area());
            }
            pending.extend(expr.children().into_iter().rev());
        }
        Some(areas)
    }

    /// The formula as it reads `rows` down and `columns` right of where it was written:
    /// relative references move, `$` ones stay. This is how a shared formula
    /// (`<f t="shared">`) applies to the other cells of its range. `None` when a reference
    /// would leave the sheet.
    pub fn moved(&self, rows: isize, columns: isize) -> Option<Formula> {
        Some(Formula {
            root: self.root.moved(rows, columns)?,
        })
    }

    /// What the formula comes to. `None` when it uses something this module does not
    /// calculate, or when Excel's answer is in doubt; the caller then leaves the workbook
    /// alone. A formula that comes to an empty cell comes to 0, as in Excel.
    pub fn value(&self, cells: &dyn Cells) -> Option<Value> {
        match (Calculation { cells }).scalar(&self.root) {
            Ok(Value::Empty) => Some(Value::Number(0.0)),
            // Adding zero turns a negative zero into zero.
            Ok(Value::Number(number)) => Some(Value::Number(number + 0.0)),
            Ok(value) => Some(value),
            Err(Halt::Wrong(wrong)) => Some(Value::Error(wrong)),
            Err(Halt::Unknown) => None,
        }
    }
}

// --- Calculating: values and what they turn into -------------------------------------------------

/// Why a calculation stopped before reaching a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Halt {
    /// It came to an Excel error, which is the formula's value unless something catches it.
    Wrong(Wrong),
    /// It met something this module does not calculate, or a case where Excel's answer is in
    /// doubt.
    Unknown,
}

/// A step of a calculation. A `Value` inside `Ok` is never `Value::Error`, except among the
/// cells read straight from a `Block`.
type Calculated<T> = Result<T, Halt>;
/// The ranges a function tests, each with its criterion, and the rows and columns they hold.
type Tests<'a> = (Vec<(Block<'a>, Criterion)>, (usize, usize));

/// A calculation stopped by the error `wrong`.
fn wrong<T>(wrong: Wrong) -> Calculated<T> {
    Err(Halt::Wrong(wrong))
}

/// A cell's value as a step: an error value stops the calculation.
fn settled(value: Value) -> Calculated<Value> {
    match value {
        Value::Error(error) => wrong(error),
        Value::Empty | Value::Number(_) | Value::Text(_) | Value::Bool(_) => Ok(value),
    }
}

/// A number that must be finite to be a value; otherwise `#NUM!`.
fn finite(number: f64) -> Calculated<f64> {
    if number.is_finite() {
        Ok(number)
    } else {
        wrong(Wrong::Number)
    }
}

/// What text is, read as a number.
enum Reading {
    Number(f64),
    /// Text no version of Excel reads as a number.
    Words,
    /// Text Excel may read as a number, a date or a time (`1,000`, `5%`, `1/2/2024`).
    Unsure,
}

/// Reads text as Excel's arithmetic would, as far as that is certain.
fn read_number(text: &str) -> Reading {
    let trimmed = text.trim();
    let plain = is_decimal(trimmed)
        .then(|| trimmed.parse::<f64>().ok())
        .flatten()
        .filter(|number| number.is_finite());
    match plain {
        Some(number) => Reading::Number(number),
        None if may_read_as_number(trimmed) => Reading::Unsure,
        None => Reading::Words,
    }
}

/// Whether Excel may take `text` for a number, a date or a time: it has a digit, and is made
/// only of what numbers are written with or names a month or half of the day.
fn may_read_as_number(text: &str) -> bool {
    if !text.contains(|c: char| c.is_ascii_digit()) {
        return false;
    }
    let lowered = text.to_lowercase();
    text.chars()
        .all(|c| c.is_ascii_digit() || NUMBER_MARKS.contains(c))
        || MONTH_STARTS.iter().any(|month| lowered.contains(month))
        || HALF_DAY_ENDS.iter().any(|half| lowered.ends_with(half))
}

/// A value as a number in arithmetic: an empty cell is 0, a truth value 1 or 0, text the
/// number it writes or else `#VALUE!`.
fn as_number(value: &Value) -> Calculated<f64> {
    match value {
        Value::Empty => Ok(0.0),
        Value::Number(number) => Ok(*number),
        Value::Bool(truth) => Ok(f64::from(u8::from(*truth))),
        Value::Text(text) => match read_number(text) {
            Reading::Number(number) => Ok(number),
            Reading::Words => wrong(Wrong::Value),
            Reading::Unsure => Err(Halt::Unknown),
        },
        Value::Error(error) => wrong(*error),
    }
}

/// A value as text: a number the way the General format writes it, a truth value as its word.
fn as_text(value: &Value) -> Calculated<String> {
    match value {
        Value::Empty => Ok(String::new()),
        Value::Number(number) => write_general(*number),
        Value::Text(text) => Ok(text.clone()),
        Value::Bool(true) => Ok(TRUE_TEXT.to_owned()),
        Value::Bool(false) => Ok(FALSE_TEXT.to_owned()),
        Value::Error(error) => wrong(*error),
    }
}

/// A value as a truth: a number is true unless 0, text only when it writes `TRUE` or `FALSE`.
fn as_truth(value: &Value) -> Calculated<bool> {
    match value {
        Value::Empty => Ok(false),
        Value::Number(number) => Ok(*number != 0.0),
        Value::Bool(truth) => Ok(*truth),
        Value::Text(text) if text.eq_ignore_ascii_case(TRUE_TEXT) => Ok(true),
        Value::Text(text) if text.eq_ignore_ascii_case(FALSE_TEXT) => Ok(false),
        Value::Text(_) => wrong(Wrong::Value),
        Value::Error(error) => wrong(*error),
    }
}

/// A number rounded to the 15 significant digits Excel keeps, as its digits without the point
/// and its power of ten.
fn significant_digits(magnitude: f64) -> Calculated<(String, i32)> {
    let written = format!("{:.*e}", SIGNIFICANT_DIGITS - 1, magnitude);
    let (mantissa, exponent) = written.split_once('e').ok_or(Halt::Unknown)?;
    let exponent = exponent.parse().map_err(|_| Halt::Unknown)?;
    Ok((mantissa.replace('.', ""), exponent))
}

/// A number rounded to 15 significant digits.
fn to_significant(number: f64) -> Calculated<f64> {
    let written = format!("{:.*e}", SIGNIFICANT_DIGITS - 1, number);
    written.parse().map_err(|_| Halt::Unknown)
}

/// A number as the General format writes it when it becomes text: up to 15 significant
/// digits and no trailing zeros. Unknown for a number Excel writes with an exponent.
fn write_general(number: f64) -> Calculated<String> {
    if number == 0.0 {
        return Ok("0".to_owned());
    }
    let (digits, exponent) = significant_digits(number.abs())?;
    if !(TEXT_EXPONENT_START..TEXT_EXPONENT_END).contains(&exponent) {
        return Err(Halt::Unknown);
    }
    let digits = digits.trim_end_matches('0');
    let sign = if number < 0.0 { "-" } else { "" };
    Ok(format!("{sign}{}", place_point(digits, exponent)))
}

/// Digits with the decimal point put where the power of ten says.
fn place_point(digits: &str, exponent: i32) -> String {
    let Ok(last_whole) = usize::try_from(exponent) else {
        let zeros = "0".repeat(exponent.unsigned_abs() as usize - 1);
        return format!("0.{zeros}{digits}");
    };
    let whole_length = last_whole + 1;
    if digits.len() <= whole_length {
        return format!("{digits}{}", "0".repeat(whole_length - digits.len()));
    }
    let (whole, fraction) = digits.split_at(whole_length);
    format!("{whole}.{fraction}")
}

/// Text that fits in a cell; longer text is unknown.
fn fitting(text: String) -> Calculated<String> {
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(Halt::Unknown);
    }
    Ok(text)
}

// --- Calculating: arithmetic and comparison ------------------------------------------------------

/// The order of two numbers. Unknown when they differ by less than Excel's 15 digits tell
/// apart.
fn order_numbers(left: f64, right: f64) -> Calculated<Ordering> {
    if left == right {
        return Ok(Ordering::Equal);
    }
    if (left - right).abs() <= left.abs().max(right.abs()) * DOUBT_RATIO {
        return Err(Halt::Unknown);
    }
    left.partial_cmp(&right).ok_or(Halt::Unknown)
}

/// The sum of two numbers. Unknown when they all but cancel, where Excel may answer 0.
fn add(left: f64, right: f64) -> Calculated<f64> {
    let sum = left + right;
    if sum != 0.0 && sum.abs() < left.abs().max(right.abs()) * DOUBT_RATIO {
        return Err(Halt::Unknown);
    }
    finite(sum)
}

/// `base` to the power `exponent`. Unknown for a root of a negative number, some of which
/// Excel answers.
fn raise(base: f64, exponent: f64) -> Calculated<f64> {
    if base == 0.0 && exponent == 0.0 {
        return wrong(Wrong::Number);
    }
    if base == 0.0 && exponent < 0.0 {
        return wrong(Wrong::DivideByZero);
    }
    if base < 0.0 && exponent.fract() != 0.0 {
        return Err(Halt::Unknown);
    }
    finite(base.powf(exponent))
}

/// `left` divided by `right`.
fn divide(left: f64, right: f64) -> Calculated<f64> {
    if right == 0.0 {
        return wrong(Wrong::DivideByZero);
    }
    finite(left / right)
}

/// What an arithmetic operator makes of two numbers.
fn calculate(operator: Arithmetic, left: f64, right: f64) -> Calculated<f64> {
    match operator {
        Arithmetic::Add => add(left, right),
        Arithmetic::Subtract => add(left, -right),
        Arithmetic::Multiply => finite(left * right),
        Arithmetic::Divide => divide(left, right),
        Arithmetic::Power => raise(left, right),
    }
}

/// Whether text is ordered the same by every collation: letters, digits and spaces of ASCII.
fn is_plainly_ordered(text: &str) -> bool {
    text.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ')
}

/// Whether a comparison holds between two texts, whatever their case. Unknown for an order
/// between texts with other characters than ASCII letters, digits and spaces, which Excel
/// orders by the language of the machine.
fn compare_texts(comparison: Comparison, left: &str, right: &str) -> Calculated<bool> {
    let (left, right) = (left.to_lowercase(), right.to_lowercase());
    if left == right {
        return Ok(comparison.holds(Ordering::Equal));
    }
    if !is_plainly_ordered(&left) || !is_plainly_ordered(&right) {
        return comparison.holds_for_sameness(false);
    }
    Ok(comparison.holds(left.cmp(&right)))
}

/// An empty value as the nothing of `other`'s kind: 0 beside a number, no text beside text,
/// false beside a truth value.
fn filled(value: &Value, other: &Value) -> Value {
    match (value, other) {
        (Value::Empty, Value::Text(_)) => Value::Text(String::new()),
        (Value::Empty, Value::Bool(_)) => Value::Bool(false),
        (Value::Empty, Value::Empty | Value::Number(_) | Value::Error(_)) => Value::Number(0.0),
        (Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Error(_), _) => value.clone(),
    }
}

/// Whether a comparison holds between two values: every number is less than any text, and
/// every text less than either truth value.
fn compare(comparison: Comparison, left: &Value, right: &Value) -> Calculated<bool> {
    match (filled(left, right), filled(right, left)) {
        (Value::Number(left), Value::Number(right)) => {
            Ok(comparison.holds(order_numbers(left, right)?))
        }
        (Value::Text(left), Value::Text(right)) => compare_texts(comparison, &left, &right),
        (Value::Bool(left), Value::Bool(right)) => Ok(comparison.holds(left.cmp(&right))),
        (Value::Number(_), Value::Text(_) | Value::Bool(_)) | (Value::Text(_), Value::Bool(_)) => {
            Ok(comparison.holds(Ordering::Less))
        }
        (Value::Text(_) | Value::Bool(_), Value::Number(_)) | (Value::Bool(_), Value::Text(_)) => {
            Ok(comparison.holds(Ordering::Greater))
        }
        (Value::Empty | Value::Error(_), _) | (_, Value::Empty | Value::Error(_)) => {
            Err(Halt::Unknown)
        }
    }
}

// --- Calculating: rounding and remainders --------------------------------------------------------

/// Which whole number a rounding goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rounding {
    /// The nearest, a half going away from zero (`ROUND`).
    Nearest,
    /// Away from zero (`ROUNDUP`).
    Away,
    /// Toward zero (`ROUNDDOWN`, `TRUNC`).
    TowardZero,
    /// Down (`INT`).
    Down,
}

impl Rounding {
    fn apply(self, number: f64) -> f64 {
        match self {
            Rounding::Nearest => number.round(),
            Rounding::Away => number.abs().ceil().copysign(number),
            Rounding::TowardZero => number.trunc(),
            Rounding::Down => number.floor(),
        }
    }
}

/// `number` rounded at `digits` decimal places, which may be negative. Excel rounds the 15
/// digits it keeps, so `ROUND(1.005,2)` is 1.01 though the nearest `f64` to 1.005 is below
/// it. Unknown when that and plain rounding disagree for a number that itself has more than
/// 15 digits.
fn round_at(number: f64, digits: f64, rounding: Rounding) -> Calculated<f64> {
    let places = digits.trunc();
    if places.abs() > MAX_ROUNDING_PLACES {
        return Err(Halt::Unknown);
    }
    let power = 10f64.powf(places.abs());
    let scaled = if places < 0.0 {
        number / power
    } else {
        number * power
    };
    if !scaled.is_finite() {
        return Err(Halt::Unknown);
    }
    let whole = rounding.apply(to_significant(scaled)?);
    if whole != rounding.apply(scaled) && to_significant(number)? != number {
        return Err(Halt::Unknown);
    }
    finite(if places < 0.0 {
        whole * power
    } else {
        whole / power
    })
}

/// What is left of `number` after dividing by `divisor`, with the divisor's sign (`MOD`).
/// Unknown when the quotient is a whole number only within rounding, or is very large.
fn remainder(number: f64, divisor: f64) -> Calculated<f64> {
    if divisor == 0.0 {
        return wrong(Wrong::DivideByZero);
    }
    let quotient = number / divisor;
    if quotient.abs() >= MOD_QUOTIENT_LIMIT {
        return Err(Halt::Unknown);
    }
    // Between whole numbers the quotient is exact; otherwise one that is, or nearly is, whole
    // may fall either side of it.
    let both_whole = number.fract() == 0.0 && divisor.fract() == 0.0;
    let clearly_apart = matches!(
        order_numbers(quotient, quotient.round()),
        Ok(Ordering::Less | Ordering::Greater)
    );
    if !both_whole && !clearly_apart {
        return Err(Halt::Unknown);
    }
    finite(number - divisor * quotient.floor())
}

/// The square root; `#NUM!` for a negative number.
fn square_root(number: f64) -> Calculated<f64> {
    if number < 0.0 {
        return wrong(Wrong::Number);
    }
    Ok(number.sqrt())
}

/// 1, 0 or -1 as the number is above, at or below zero.
fn sign(number: f64) -> Calculated<f64> {
    Ok(if number == 0.0 { 0.0 } else { number.signum() })
}

// --- Calculating: aggregates ---------------------------------------------------------------------

fn total(numbers: &[f64]) -> Calculated<f64> {
    finite(numbers.iter().sum())
}

/// The mean; `#DIV/0!` of no numbers.
fn mean(numbers: &[f64]) -> Calculated<f64> {
    if numbers.is_empty() {
        return wrong(Wrong::DivideByZero);
    }
    finite(numbers.iter().sum::<f64>() / numbers.len() as f64)
}

/// The least; 0 of no numbers.
fn least(numbers: &[f64]) -> Calculated<f64> {
    Ok(numbers.iter().copied().reduce(f64::min).unwrap_or(0.0))
}

/// The greatest; 0 of no numbers.
fn greatest(numbers: &[f64]) -> Calculated<f64> {
    Ok(numbers.iter().copied().reduce(f64::max).unwrap_or(0.0))
}

/// The product; 0 of no numbers.
fn multiply_all(numbers: &[f64]) -> Calculated<f64> {
    if numbers.is_empty() {
        return Ok(0.0);
    }
    finite(numbers.iter().product())
}

/// The middle number, or the mean of the two middle ones; `#NUM!` of no numbers.
fn median(numbers: &[f64]) -> Calculated<f64> {
    let mut sorted = numbers.to_vec();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    match (sorted.get(middle), sorted.len() % 2) {
        (None, _) => wrong(Wrong::Number),
        (Some(upper), 1) => Ok(*upper),
        (Some(upper), _) => finite(sorted[middle - 1] / 2.0 + upper / 2.0),
    }
}

// --- Calculating: text ---------------------------------------------------------------------------

/// How many characters a text function is asked for; `#VALUE!` below `least`.
fn character_count(number: f64, least: f64) -> Calculated<usize> {
    let whole = number.trunc();
    if whole < least {
        return wrong(Wrong::Value);
    }
    // A count past `usize::MAX` saturates, which takes the whole text as it should.
    Ok(whole as usize)
}

/// Text that the functions cutting text can cut. Excel counts in UTF-16 units, so cutting
/// text with a character of two units is unknown.
fn cuttable(text: String) -> Calculated<String> {
    if text.chars().any(|c| c.len_utf16() > 1) {
        return Err(Halt::Unknown);
    }
    Ok(text)
}

/// The capital of `c`, when it is one character.
fn capital(c: char) -> Option<char> {
    let mut capitals = c.to_uppercase();
    capitals.next().filter(|_| capitals.next().is_none())
}

/// The small letter of `c`, when it is one character.
fn small(c: char) -> Option<char> {
    let mut smalls = c.to_lowercase();
    smalls.next().filter(|_| smalls.next().is_none())
}

/// Text with each character put through `recase`. Unknown for a character whose other case
/// is more than one character, which Excel may leave alone.
fn recase(text: &str, recase: fn(char) -> Option<char>) -> Calculated<String> {
    text.chars()
        .map(|c| recase(c).ok_or(Halt::Unknown))
        .collect()
}

/// Text without spaces at its ends and with one space where it had several (`TRIM`).
fn trim_spaces(text: &str) -> String {
    let words: Vec<&str> = text.split(' ').filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

// --- Calculating: criteria and wildcards ---------------------------------------------------------

/// One step of a wildcard pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Glob {
    /// `*`: any run of characters.
    Any,
    /// `?`: any one character.
    One,
    Exactly(char),
}

/// The pattern `text` writes: `*` and `?` are wildcards unless `~` comes before. Unknown for
/// a `~` before anything else.
fn read_globs(text: &str) -> Calculated<Vec<Glob>> {
    let mut globs = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        globs.push(match (c, chars.clone().next()) {
            ('*', _) => Glob::Any,
            ('?', _) => Glob::One,
            ('~', Some(escaped @ ('*' | '?' | '~'))) => {
                chars.next();
                Glob::Exactly(escaped)
            }
            ('~', _) => return Err(Halt::Unknown),
            (other, _) => Glob::Exactly(other),
        });
    }
    Ok(globs)
}

/// Which lengths of `text`'s start a pattern matches once `glob` is added to it, given the
/// lengths it matched before.
fn advance_glob(glob: Glob, reached: &[bool], text: &[char]) -> Vec<bool> {
    let mut next = vec![false; reached.len()];
    match glob {
        Glob::Any => {
            let mut seen = false;
            for (length, was_reached) in reached.iter().enumerate() {
                seen |= was_reached;
                next[length] = seen;
            }
        }
        Glob::One => next[1..].copy_from_slice(&reached[..text.len()]),
        Glob::Exactly(wanted) => {
            for (length, c) in text.iter().enumerate() {
                next[length + 1] = reached[length] && *c == wanted;
            }
        }
    }
    next
}

/// Whether the whole of `text` matches the pattern, whatever its case. The pattern is
/// already in small letters.
fn matches_globs(globs: &[Glob], text: &str) -> bool {
    let text: Vec<char> = text.to_lowercase().chars().collect();
    let mut reached = vec![false; text.len() + 1];
    reached[0] = true;
    for glob in globs {
        reached = advance_glob(*glob, &reached, &text);
    }
    reached[text.len()]
}

/// What a criterion compares cells with.
enum Target {
    Number(f64),
    /// Text, as written and as a wildcard pattern.
    Text {
        written: String,
        globs: Vec<Glob>,
    },
    Bool(bool),
    /// Nothing: the criterion is about cells being empty.
    Blank,
}

/// The test `SUMIF`, `COUNTIF` and `AVERAGEIF` put each cell to.
struct Criterion {
    comparison: Comparison,
    target: Target,
}

impl Criterion {
    /// The criterion a value gives: a number or truth value asks for its equal, and text may
    /// start with a comparison sign. Unknown for an empty or error value.
    fn read(value: &Value) -> Calculated<Criterion> {
        let equal = |target| Criterion {
            comparison: Comparison::Equal,
            target,
        };
        match value {
            Value::Number(number) => Ok(equal(Target::Number(*number))),
            Value::Bool(truth) => Ok(equal(Target::Bool(*truth))),
            Value::Text(text) => Criterion::read_text(text),
            Value::Empty | Value::Error(_) => Err(Halt::Unknown),
        }
    }

    /// The criterion text writes, such as `>5`, `<>x` or `a*`.
    fn read_text(text: &str) -> Calculated<Criterion> {
        let (comparison, operand) = COMPARISONS
            .iter()
            .find_map(|(sign, comparison)| Some((*comparison, text.strip_prefix(sign)?)))
            .unwrap_or((Comparison::Equal, text));
        let target = read_target(operand)?;
        if matches!(target, Target::Blank) {
            // Only "is empty" and "is not empty" are certain of nothing.
            comparison.holds_for_sameness(true)?;
        }
        Ok(Criterion { comparison, target })
    }

    /// Whether a cell passes the test.
    fn admits(&self, cell: &Value) -> Calculated<bool> {
        match (&self.target, cell) {
            // An error cell passes no test; whether it is "not equal" to something is unknown.
            (_, Value::Error(_)) => match self.comparison {
                Comparison::NotEqual => Err(Halt::Unknown),
                Comparison::Equal
                | Comparison::Less
                | Comparison::LessOrEqual
                | Comparison::Greater
                | Comparison::GreaterOrEqual => Ok(false),
            },
            (Target::Number(wanted), _) => self.admits_number(*wanted, cell),
            (Target::Text { written, globs }, Value::Text(text)) => match self.comparison {
                Comparison::Equal | Comparison::NotEqual => self
                    .comparison
                    .holds_for_sameness(matches_globs(globs, text)),
                Comparison::Less
                | Comparison::LessOrEqual
                | Comparison::Greater
                | Comparison::GreaterOrEqual => compare_texts(self.comparison, text, written),
            },
            (Target::Text { .. }, _) => Ok(self.comparison == Comparison::NotEqual),
            (Target::Bool(wanted), _) => self.admits_truth(*wanted, cell),
            (Target::Blank, _) => self.admits_blank(cell),
        }
    }

    /// Whether a cell passes a test against a number. Text that writes a number is that
    /// number for "equal" and "not equal"; how it orders is unknown.
    fn admits_number(&self, wanted: f64, cell: &Value) -> Calculated<bool> {
        let held = match cell {
            Value::Number(number) => Some(*number),
            Value::Text(text) => match read_number(text) {
                Reading::Number(number) => {
                    self.comparison.holds_for_sameness(true)?;
                    Some(number)
                }
                Reading::Words => None,
                Reading::Unsure => return Err(Halt::Unknown),
            },
            Value::Empty | Value::Bool(_) | Value::Error(_) => None,
        };
        match held {
            Some(number) => Ok(self.comparison.holds(order_numbers(number, wanted)?)),
            None => Ok(self.comparison == Comparison::NotEqual),
        }
    }

    /// Whether a cell passes a test against a truth value. Unknown for text that writes one.
    fn admits_truth(&self, wanted: bool, cell: &Value) -> Calculated<bool> {
        match cell {
            Value::Bool(truth) => self.comparison.holds_for_sameness(*truth == wanted),
            Value::Text(text) if as_truth(cell).is_ok() && !text.is_empty() => Err(Halt::Unknown),
            Value::Empty | Value::Number(_) | Value::Text(_) | Value::Error(_) => {
                self.comparison.holds_for_sameness(false)
            }
        }
    }

    /// Whether a cell passes a test for being empty. Unknown for a cell holding text of no
    /// characters, which Excel counts as empty in some criteria and not in others.
    fn admits_blank(&self, cell: &Value) -> Calculated<bool> {
        match cell {
            Value::Empty => self.comparison.holds_for_sameness(true),
            Value::Text(text) if text.is_empty() => Err(Halt::Unknown),
            Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Error(_) => {
                self.comparison.holds_for_sameness(false)
            }
        }
    }
}

/// What the part of a criterion after its comparison sign asks for.
fn read_target(operand: &str) -> Calculated<Target> {
    if operand.is_empty() {
        return Ok(Target::Blank);
    }
    if let Ok(truth) = as_truth(&Value::Text(operand.to_owned())) {
        return Ok(Target::Bool(truth));
    }
    match read_number(operand) {
        Reading::Number(number) => Ok(Target::Number(number)),
        Reading::Unsure => Err(Halt::Unknown),
        Reading::Words => Ok(Target::Text {
            written: operand.to_owned(),
            globs: read_globs(&operand.to_lowercase())?,
        }),
    }
}

// --- Calculating: looking a value up -------------------------------------------------------------

/// How a lookup picks its cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seek {
    /// The first cell equal to the value.
    Exact,
    /// The last cell not above the value, in cells sorted upward.
    AtMost,
    /// The last cell not below the value, in cells sorted downward.
    AtLeast,
}

/// Whether two values are of one kind.
fn is_same_kind(one: &Value, other: &Value) -> bool {
    std::mem::discriminant(one) == std::mem::discriminant(other)
}

/// Where in `line` a value is found.
fn find(lookup: &Value, line: &[Value], seek: Seek) -> Calculated<Option<usize>> {
    match seek {
        Seek::Exact => find_exact(lookup, line),
        Seek::AtMost => {
            let filled = line.iter().rposition(|cell| *cell != Value::Empty);
            let line = &line[..filled.map_or(0, |last| last + 1)];
            find_bound(lookup, line, Comparison::LessOrEqual)
        }
        Seek::AtLeast => find_bound(lookup, line, Comparison::GreaterOrEqual),
    }
}

/// The first place in `line` equal to the value: the same number, text matching whatever its
/// case and with wildcards, or the same truth value.
fn find_exact(lookup: &Value, line: &[Value]) -> Calculated<Option<usize>> {
    let globs = match lookup {
        Value::Text(text) => read_globs(&text.to_lowercase())?,
        Value::Number(_) | Value::Bool(_) => Vec::new(),
        Value::Empty | Value::Error(_) => return Err(Halt::Unknown),
    };
    for (position, cell) in line.iter().enumerate() {
        let found = match (lookup, cell) {
            (Value::Number(wanted), Value::Number(held)) => {
                order_numbers(*held, *wanted)? == Ordering::Equal
            }
            (Value::Text(_), Value::Text(held)) => matches_globs(&globs, held),
            (wanted, held) => matches!(wanted, Value::Bool(_)) && wanted == held,
        };
        if found {
            return Ok(Some(position));
        }
    }
    Ok(None)
}

/// The last place in a sorted `line` where `comparison` holds between the cell and the
/// value. Excel searches by halving, so on anything but sorted cells of the value's own kind
/// its answer depends on the search; that is unknown here.
fn find_bound(lookup: &Value, line: &[Value], comparison: Comparison) -> Calculated<Option<usize>> {
    if *lookup == Value::Empty || line.iter().any(|cell| !is_same_kind(cell, lookup)) {
        return Err(Halt::Unknown);
    }
    for pair in line.windows(2) {
        if !compare(comparison, &pair[0], &pair[1])? {
            return Err(Halt::Unknown);
        }
    }
    let mut found = None;
    for (position, cell) in line.iter().enumerate() {
        if !compare(comparison, cell, lookup)? {
            break;
        }
        found = Some(position);
    }
    Ok(found)
}

/// A one-based index as an offset into `size` rows or columns. An index of 0 means the only
/// one there is; where there are several it means all of them, which no single value is.
fn offset_within(index: f64, size: usize) -> Calculated<usize> {
    if index < 0.0 {
        return wrong(Wrong::Value);
    }
    if index == 0.0 {
        return if size == 1 { Ok(0) } else { Err(Halt::Unknown) };
    }
    if index > size as f64 {
        return wrong(Wrong::Reference);
    }
    Ok(index as usize - 1)
}

// --- Calculating: blocks of cells ----------------------------------------------------------------

/// Every row and column offset of a block `height` by `width`, row by row.
fn positions(height: usize, width: usize) -> impl Iterator<Item = (usize, usize)> {
    (0..height).flat_map(move |row| (0..width).map(move |column| (row, column)))
}

/// Refuses to visit more cells than `MAX_AREA_CELLS`.
fn check_visit(height: usize, width: usize) -> Calculated<()> {
    match height.checked_mul(width) {
        Some(count) if count <= MAX_AREA_CELLS => Ok(()),
        Some(_) | None => Err(Halt::Unknown),
    }
}

/// An area on a sheet the workbook has. Its shape is the one Excel gives it, so a whole
/// column is 1,048,576 rows tall; the cells past what the sheet holds are empty and are
/// never asked for.
#[derive(Clone, Copy)]
struct Block<'a> {
    cells: &'a dyn Cells,
    sheet: Option<&'a str>,
    top: usize,
    left: usize,
    height: usize,
    width: usize,
    /// How many rows and columns the sheet holds.
    sheet_rows: usize,
    sheet_columns: usize,
}

impl<'a> Block<'a> {
    /// How many of the block's rows the sheet holds.
    fn held_height(&self) -> usize {
        self.sheet_rows.saturating_sub(self.top).min(self.height)
    }

    /// How many of the block's columns the sheet holds.
    fn held_width(&self) -> usize {
        self.sheet_columns.saturating_sub(self.left).min(self.width)
    }

    /// The cell `row` down and `column` right of the block's first.
    fn at(&self, row: usize, column: usize) -> Value {
        if row >= self.held_height() || column >= self.held_width() {
            return Value::Empty;
        }
        self.cells
            .value(self.sheet, self.top + row, self.left + column)
    }

    /// The cells the sheet holds, row by row.
    fn values(self) -> Calculated<impl Iterator<Item = Value> + 'a> {
        let (height, width) = (self.held_height(), self.held_width());
        check_visit(height, width)?;
        Ok(positions(height, width).map(move |(row, column)| self.at(row, column)))
    }

    /// How many of the block's cells lie past what the sheet holds, all of them empty.
    fn cells_past_sheet(&self) -> f64 {
        let all = self.height as f64 * self.width as f64;
        all - self.held_height() as f64 * self.held_width() as f64
    }

    /// The held cells of one column, top to bottom.
    fn column(&self, column: usize) -> Calculated<Vec<Value>> {
        check_visit(self.held_height(), 1)?;
        Ok((0..self.held_height())
            .map(|row| self.at(row, column))
            .collect())
    }

    /// The held cells of one row, left to right.
    fn row(&self, row: usize) -> Calculated<Vec<Value>> {
        check_visit(1, self.held_width())?;
        Ok((0..self.held_width())
            .map(|column| self.at(row, column))
            .collect())
    }

    /// A block that starts where this one does and has `other`'s shape, which is how `SUMIF`
    /// reads the range it sums.
    fn shaped_like(&self, other: &Block) -> Self {
        Block {
            height: other.height,
            width: other.width,
            ..*self
        }
    }
}

/// Which way a lookup table is searched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Along {
    /// Down the first column (`VLOOKUP`).
    Column,
    /// Across the first row (`HLOOKUP`).
    Row,
}

// --- Calculating: the formula --------------------------------------------------------------------

/// One formula being calculated over the cells it was given.
struct Calculation<'a> {
    cells: &'a dyn Cells,
}

impl<'a> Calculation<'a> {
    /// What an expression comes to where one value is needed. A reference to one cell gives
    /// the cell's value; a reference to several is unknown.
    fn scalar(&self, expr: &'a Expr) -> Calculated<Value> {
        match expr {
            Expr::Number(number) => Ok(Value::Number(*number)),
            Expr::Text(text) => Ok(Value::Text(text.clone())),
            Expr::Bool(truth) => Ok(Value::Bool(*truth)),
            Expr::Error(error) => wrong(*error),
            Expr::Omitted => Err(Halt::Unknown),
            Expr::Area(reference) => self.one_cell(reference),
            Expr::Negated(operand) => Ok(Value::Number(-self.number(operand)?)),
            Expr::Percent(operand) => Ok(Value::Number(self.number(operand)? / PERCENT)),
            Expr::Binary(operator, left, right) => self.binary(*operator, left, right),
            Expr::Call(function, arguments) => self.call(*function, arguments),
        }
    }

    fn number(&self, expr: &'a Expr) -> Calculated<f64> {
        as_number(&self.scalar(expr)?)
    }

    fn text(&self, expr: &'a Expr) -> Calculated<String> {
        as_text(&self.scalar(expr)?)
    }

    fn truth(&self, expr: &'a Expr) -> Calculated<bool> {
        as_truth(&self.scalar(expr)?)
    }

    /// The cells a reference names; `#REF!` on a sheet the workbook does not have.
    fn block(&self, reference: &'a Reference) -> Calculated<Block<'a>> {
        let sheet = reference.sheet.as_deref();
        let Some((sheet_rows, sheet_columns)) = self.cells.extent(sheet) else {
            return wrong(Wrong::Reference);
        };
        let (top, bottom) = reference.rows.bounds(SHEET_ROWS);
        let (left, right) = reference.columns.bounds(SHEET_COLUMNS);
        Ok(Block {
            cells: self.cells,
            sheet,
            top,
            left,
            height: bottom - top + 1,
            width: right - left + 1,
            sheet_rows,
            sheet_columns,
        })
    }

    /// The cells of an argument that must be a reference; anything else is unknown.
    fn area(&self, argument: &'a Expr) -> Calculated<Block<'a>> {
        match argument {
            Expr::Area(reference) => self.block(reference),
            _ => Err(Halt::Unknown),
        }
    }

    fn one_cell(&self, reference: &'a Reference) -> Calculated<Value> {
        let block = self.block(reference)?;
        if (block.height, block.width) != (1, 1) {
            return Err(Halt::Unknown);
        }
        settled(block.at(0, 0))
    }

    fn binary(&self, operator: Operator, left: &'a Expr, right: &'a Expr) -> Calculated<Value> {
        match operator {
            Operator::Arithmetic(operator) => {
                self.arithmetic(operator, left, right).map(Value::Number)
            }
            Operator::Join => {
                let joined = self.text(left)? + &self.text(right)?;
                fitting(joined).map(Value::Text)
            }
            Operator::Compare(comparison) => {
                let (left, right) = (self.scalar(left)?, self.scalar(right)?);
                compare(comparison, &left, &right).map(Value::Bool)
            }
        }
    }

    /// Arithmetic on two operands. Which error Excel gives for text that is no number beside
    /// an error value is unknown.
    fn arithmetic(&self, operator: Arithmetic, left: &'a Expr, right: &'a Expr) -> Calculated<f64> {
        let left = as_number(&self.scalar(left)?);
        let right = self.scalar(right);
        if let (Err(Halt::Wrong(_)), Err(Halt::Wrong(_))) = (&left, &right) {
            return Err(Halt::Unknown);
        }
        calculate(operator, left?, as_number(&right?)?)
    }

    fn call(&self, function: Function, arguments: &'a [Expr]) -> Calculated<Value> {
        match function {
            Function::Sum => self.aggregate(arguments, total),
            Function::Average => self.aggregate(arguments, mean),
            Function::Min => self.aggregate(arguments, least),
            Function::Max => self.aggregate(arguments, greatest),
            Function::Product => self.aggregate(arguments, multiply_all),
            Function::Median => self.aggregate(arguments, median),
            Function::Count => self.count(arguments, Self::count_numbers),
            Function::CountA => self.count(arguments, Self::count_filled),
            Function::CountBlank => self.count_blank(arguments),
            Function::If => self.choose(arguments),
            Function::IfError => self.catch(arguments, |_| true),
            Function::IfNa => self.catch(arguments, |error| error == Wrong::NotAvailable),
            Function::And => self.all_truths(arguments, |truths| truths.iter().all(|truth| *truth)),
            Function::Or => self.all_truths(arguments, |truths| truths.iter().any(|truth| *truth)),
            Function::Not => {
                self.of_one_value(arguments, |value| Ok(Value::Bool(!as_truth(value)?)))
            }
            Function::True => constant(arguments, Value::Bool(true)),
            Function::False => constant(arguments, Value::Bool(false)),
            Function::Pi => constant(arguments, Value::Number(std::f64::consts::PI)),
            Function::Round => self.of_two(arguments, |n, d| round_at(n, d, Rounding::Nearest)),
            Function::RoundUp => self.of_two(arguments, |n, d| round_at(n, d, Rounding::Away)),
            Function::RoundDown => {
                self.of_two(arguments, |n, d| round_at(n, d, Rounding::TowardZero))
            }
            Function::Int => self.of_one(arguments, |n| round_at(n, 0.0, Rounding::Down)),
            Function::Trunc => self.truncate(arguments),
            Function::Abs => self.of_one(arguments, |n| Ok(n.abs())),
            Function::Sqrt => self.of_one(arguments, square_root),
            Function::Sign => self.of_one(arguments, sign),
            Function::Power => self.of_two(arguments, raise),
            Function::Mod => self.of_two(arguments, remainder),
            Function::Concatenate => self.join(arguments, Self::text),
            Function::Concat => self.join(arguments, Self::text_of_all),
            Function::Len => self.of_one_text(arguments, |text| {
                Ok(Value::Number(text.encode_utf16().count() as f64))
            }),
            Function::Left => {
                self.cut_end(arguments, |text, count| text.chars().take(count).collect())
            }
            Function::Right => self.cut_end(arguments, |text, count| {
                let skipped = text.chars().count().saturating_sub(count);
                text.chars().skip(skipped).collect()
            }),
            Function::Mid => self.cut_middle(arguments),
            Function::Upper => {
                self.of_one_text(arguments, |text| recase(text, capital).map(Value::Text))
            }
            Function::Lower => {
                self.of_one_text(arguments, |text| recase(text, small).map(Value::Text))
            }
            Function::Trim => {
                self.of_one_text(arguments, |text| Ok(Value::Text(trim_spaces(text))))
            }
            Function::Exact => self.exact(arguments),
            Function::IsBlank => self.inspect(arguments, |outcome| outcome == &Ok(Value::Empty)),
            Function::IsNumber => {
                self.inspect(arguments, |outcome| matches!(outcome, Ok(Value::Number(_))))
            }
            Function::IsText => {
                self.inspect(arguments, |outcome| matches!(outcome, Ok(Value::Text(_))))
            }
            Function::IsError => self.inspect(arguments, Result::is_err),
            Function::IsNa => {
                self.inspect(arguments, |outcome| outcome == &wrong(Wrong::NotAvailable))
            }
            Function::SumIf => self.aggregate_where(arguments, total),
            Function::AverageIf => self.aggregate_where(arguments, mean),
            Function::CountIf => self.count_where(arguments),
            Function::SumIfs => self.aggregate_where_all(arguments, total),
            Function::AverageIfs => self.aggregate_where_all(arguments, mean),
            Function::CountIfs => self.count_where_all(arguments),
            Function::SumProduct => self.sum_products(arguments),
            Function::VLookup => self.look_up(arguments, Along::Column),
            Function::HLookup => self.look_up(arguments, Along::Row),
            Function::Index => self.index(arguments),
            Function::Match => self.match_position(arguments),
            Function::Reaching | Function::NotCalculated => Err(Halt::Unknown),
        }
    }

    // --- Arguments by count ---

    fn of_one_value(
        &self,
        arguments: &'a [Expr],
        apply: impl Fn(&Value) -> Calculated<Value>,
    ) -> Calculated<Value> {
        let [argument] = arguments else {
            return Err(Halt::Unknown);
        };
        apply(&self.scalar(argument)?)
    }

    fn of_one(
        &self,
        arguments: &'a [Expr],
        apply: impl Fn(f64) -> Calculated<f64>,
    ) -> Calculated<Value> {
        self.of_one_value(arguments, |value| {
            apply(as_number(value)?).map(Value::Number)
        })
    }

    fn of_one_text(
        &self,
        arguments: &'a [Expr],
        apply: impl Fn(&str) -> Calculated<Value>,
    ) -> Calculated<Value> {
        self.of_one_value(arguments, |value| apply(&as_text(value)?))
    }

    fn of_two(
        &self,
        arguments: &'a [Expr],
        apply: impl Fn(f64, f64) -> Calculated<f64>,
    ) -> Calculated<Value> {
        let [first, second] = arguments else {
            return Err(Halt::Unknown);
        };
        let (first, second) = (self.number(first)?, self.number(second)?);
        apply(first, second).map(Value::Number)
    }

    // --- Aggregates ---

    /// The numbers an aggregate works on. A cell of a reference counts only when it holds a
    /// number; an argument given directly counts as arithmetic would read it.
    fn numbers(&self, arguments: &'a [Expr]) -> Calculated<Vec<f64>> {
        let mut numbers = Vec::new();
        for argument in arguments {
            self.gather_numbers(argument, &mut numbers)?;
        }
        Ok(numbers)
    }

    fn gather_numbers(&self, argument: &'a Expr, numbers: &mut Vec<f64>) -> Calculated<()> {
        let Expr::Area(reference) = argument else {
            numbers.push(match self.scalar(argument)? {
                // What an empty value given directly counts as differs by function.
                Value::Empty => return Err(Halt::Unknown),
                value => as_number(&value)?,
            });
            return Ok(());
        };
        for value in self.block(reference)?.values()? {
            match value {
                Value::Number(number) => numbers.push(number),
                Value::Error(error) => return wrong(error),
                Value::Empty | Value::Text(_) | Value::Bool(_) => {}
            }
        }
        Ok(())
    }

    fn aggregate(
        &self,
        arguments: &'a [Expr],
        fold: fn(&[f64]) -> Calculated<f64>,
    ) -> Calculated<Value> {
        fold(&self.numbers(arguments)?).map(Value::Number)
    }

    /// The sum of what `count_one` counts in each argument.
    fn count(
        &self,
        arguments: &'a [Expr],
        count_one: fn(&Self, &'a Expr) -> Calculated<usize>,
    ) -> Calculated<Value> {
        let mut count = 0;
        for argument in arguments {
            count += count_one(self, argument)?;
        }
        Ok(Value::Number(count as f64))
    }

    /// How many numbers an argument holds (`COUNT`): the number cells of a reference, or 1
    /// for a direct argument that reads as a number. Errors count as nothing.
    fn count_numbers(&self, argument: &'a Expr) -> Calculated<usize> {
        if let Expr::Area(reference) = argument {
            let values = self.block(reference)?.values()?;
            return Ok(values
                .filter(|value| matches!(value, Value::Number(_)))
                .count());
        }
        match self.scalar(argument) {
            Ok(Value::Number(_) | Value::Bool(_)) => Ok(1),
            Ok(Value::Text(text)) => match read_number(&text) {
                Reading::Number(_) => Ok(1),
                Reading::Words => Ok(0),
                Reading::Unsure => Err(Halt::Unknown),
            },
            Err(Halt::Wrong(_)) => Ok(0),
            Ok(Value::Empty | Value::Error(_)) | Err(Halt::Unknown) => Err(Halt::Unknown),
        }
    }

    /// How many values an argument holds (`COUNTA`): the cells of a reference that are not
    /// empty, or 1 for a direct argument, an error included.
    fn count_filled(&self, argument: &'a Expr) -> Calculated<usize> {
        if let Expr::Area(reference) = argument {
            let values = self.block(reference)?.values()?;
            return Ok(values.filter(|value| *value != Value::Empty).count());
        }
        match self.scalar(argument) {
            Ok(Value::Empty) | Err(Halt::Unknown) => Err(Halt::Unknown),
            Ok(_) | Err(Halt::Wrong(_)) => Ok(1),
        }
    }

    /// How many cells of one reference are empty or hold text of no characters.
    fn count_blank(&self, arguments: &'a [Expr]) -> Calculated<Value> {
        let [argument] = arguments else {
            return Err(Halt::Unknown);
        };
        let block = self.area(argument)?;
        let is_blank =
            |value: &Value| matches!(value, Value::Empty) || *value == Value::Text(String::new());
        let held_blanks = block.values()?.filter(is_blank).count();
        Ok(Value::Number(held_blanks as f64 + block.cells_past_sheet()))
    }

    // --- Logic ---

    /// `IF`: only the chosen branch is calculated. A branch left out between commas is 0, and
    /// no third argument at all is `FALSE`.
    fn choose(&self, arguments: &'a [Expr]) -> Calculated<Value> {
        let (condition, when_true, when_false) = match arguments {
            [condition, when_true] => (condition, when_true, None),
            [condition, when_true, when_false] => (condition, when_true, Some(when_false)),
            _ => return Err(Halt::Unknown),
        };
        let chosen = if self.truth(condition)? {
            Some(when_true)
        } else {
            when_false
        };
        match chosen {
            Some(Expr::Omitted) => Ok(Value::Number(0.0)),
            Some(branch) => self.scalar(branch),
            None => Ok(Value::Bool(false)),
        }
    }

    /// `IFERROR` and `IFNA`: the second argument when the first comes to an error `catches`
    /// accepts.
    fn catch(&self, arguments: &'a [Expr], catches: fn(Wrong) -> bool) -> Calculated<Value> {
        let [value, fallback] = arguments else {
            return Err(Halt::Unknown);
        };
        match self.scalar(value) {
            Err(Halt::Wrong(error)) if catches(error) => self.scalar(fallback),
            outcome => outcome,
        }
    }

    /// `AND` and `OR`: `fold` over every truth value the arguments hold. In a reference,
    /// numbers and truth values count and text and empty cells do not; `#VALUE!` when
    /// nothing counts.
    fn all_truths(&self, arguments: &'a [Expr], fold: fn(&[bool]) -> bool) -> Calculated<Value> {
        let mut truths = Vec::new();
        for argument in arguments {
            self.gather_truths(argument, &mut truths)?;
        }
        if truths.is_empty() {
            return wrong(Wrong::Value);
        }
        Ok(Value::Bool(fold(&truths)))
    }

    fn gather_truths(&self, argument: &'a Expr, truths: &mut Vec<bool>) -> Calculated<()> {
        let Expr::Area(reference) = argument else {
            truths.push(match self.scalar(argument)? {
                Value::Empty => return Err(Halt::Unknown),
                value => as_truth(&value)?,
            });
            return Ok(());
        };
        for value in self.block(reference)?.values()? {
            match value {
                Value::Number(number) => truths.push(number != 0.0),
                Value::Bool(truth) => truths.push(truth),
                Value::Error(error) => return wrong(error),
                Value::Empty | Value::Text(_) => {}
            }
        }
        Ok(())
    }

    /// `IS…` functions: `test` on what the argument comes to, an error included.
    fn inspect(
        &self,
        arguments: &'a [Expr],
        test: fn(&Calculated<Value>) -> bool,
    ) -> Calculated<Value> {
        let [argument] = arguments else {
            return Err(Halt::Unknown);
        };
        let outcome = self.scalar(argument);
        if outcome == Err(Halt::Unknown) {
            return Err(Halt::Unknown);
        }
        Ok(Value::Bool(test(&outcome)))
    }

    // --- Numbers ---

    /// `TRUNC`, whose count of decimal places may be left off.
    fn truncate(&self, arguments: &'a [Expr]) -> Calculated<Value> {
        match arguments {
            [_] => self.of_one(arguments, |n| round_at(n, 0.0, Rounding::TowardZero)),
            _ => self.of_two(arguments, |n, d| round_at(n, d, Rounding::TowardZero)),
        }
    }

    // --- Text ---

    /// `CONCATENATE` and `CONCAT`: the text `text_of` gives for each argument, end to end.
    fn join(
        &self,
        arguments: &'a [Expr],
        text_of: fn(&Self, &'a Expr) -> Calculated<String>,
    ) -> Calculated<Value> {
        let mut joined = String::new();
        for argument in arguments {
            joined.push_str(&text_of(self, argument)?);
        }
        fitting(joined).map(Value::Text)
    }

    /// The text of an argument that may be a reference to several cells, row by row.
    fn text_of_all(&self, argument: &'a Expr) -> Calculated<String> {
        let Expr::Area(reference) = argument else {
            return self.text(argument);
        };
        let mut joined = String::new();
        for value in self.block(reference)?.values()? {
            joined.push_str(&as_text(&value)?);
        }
        Ok(joined)
    }

    /// `LEFT` and `RIGHT`: `cut` takes a count of characters, 1 when left off, from the text.
    fn cut_end(&self, arguments: &'a [Expr], cut: fn(&str, usize) -> String) -> Calculated<Value> {
        let (text, count) = match arguments {
            [text] => (self.text(text)?, 1),
            [text, count] => (self.text(text)?, character_count(self.number(count)?, 0.0)?),
            _ => return Err(Halt::Unknown),
        };
        Ok(Value::Text(cut(&cuttable(text)?, count)))
    }

    /// `MID`: a count of characters from a one-based start.
    fn cut_middle(&self, arguments: &'a [Expr]) -> Calculated<Value> {
        let [text, start, count] = arguments else {
            return Err(Halt::Unknown);
        };
        let text = self.text(text)?;
        let start = character_count(self.number(start)?, 1.0)?;
        let count = character_count(self.number(count)?, 0.0)?;
        let cut = cuttable(text)?
            .chars()
            .skip(start - 1)
            .take(count)
            .collect();
        Ok(Value::Text(cut))
    }

    /// `EXACT`: whether two texts are the same, case and all.
    fn exact(&self, arguments: &'a [Expr]) -> Calculated<Value> {
        let [one, other] = arguments else {
            return Err(Halt::Unknown);
        };
        Ok(Value::Bool(self.text(one)? == self.text(other)?))
    }

    // --- Criteria ---

    /// The criterion an argument gives. A criterion that is an error is unknown.
    fn criterion(&self, argument: &'a Expr) -> Calculated<Criterion> {
        let value = self.scalar(argument).map_err(|_| Halt::Unknown)?;
        Criterion::read(&value)
    }

    /// `COUNTIF`: how many cells of a reference pass a criterion, the empty cells past what
    /// the sheet holds included.
    fn count_where(&self, arguments: &'a [Expr]) -> Calculated<Value> {
        let [range, criterion] = arguments else {
            return Err(Halt::Unknown);
        };
        let block = self.area(range)?;
        let criterion = self.criterion(criterion)?;
        let mut count = 0.0;
        for value in block.values()? {
            count += f64::from(u8::from(criterion.admits(&value)?));
        }
        if block.cells_past_sheet() > 0.0 && criterion.admits(&Value::Empty)? {
            count += block.cells_past_sheet();
        }
        Ok(Value::Number(count))
    }

    /// `SUMIF` and `AVERAGEIF`: `fold` over the numbers beside the cells that pass a
    /// criterion. The range summed starts at its own first cell and takes the tested range's
    /// shape.
    fn aggregate_where(
        &self,
        arguments: &'a [Expr],
        fold: fn(&[f64]) -> Calculated<f64>,
    ) -> Calculated<Value> {
        let (range, criterion, summed) = match arguments {
            [range, criterion] => (range, criterion, range),
            [range, criterion, summed] => (range, criterion, summed),
            _ => return Err(Halt::Unknown),
        };
        let tested = self.area(range)?;
        let criterion = self.criterion(criterion)?;
        let summed = self.area(summed)?.shaped_like(&tested);
        let height = tested.held_height().max(summed.held_height());
        let width = tested.held_width().max(summed.held_width());
        check_visit(height, width)?;
        let mut numbers = Vec::new();
        for (row, column) in positions(height, width) {
            if !criterion.admits(&tested.at(row, column))? {
                continue;
            }
            match summed.at(row, column) {
                Value::Number(number) => numbers.push(number),
                Value::Error(error) => return wrong(error),
                Value::Empty | Value::Text(_) | Value::Bool(_) => {}
            }
        }
        fold(&numbers).map(Value::Number)
    }

    /// The ranges and criteria `SUMIFS`, `COUNTIFS` and `AVERAGEIFS` test, written in pairs:
    /// each range with its criterion, and how many rows and columns of them the sheets hold.
    /// Ranges that are not all of `shape` are a `#VALUE!` error.
    fn tests(&self, pairs: &'a [Expr], shape: Option<(usize, usize)>) -> Calculated<Tests<'a>> {
        if pairs.is_empty() || !pairs.len().is_multiple_of(2) {
            return Err(Halt::Unknown);
        }
        let mut tests = Vec::new();
        for pair in pairs.chunks(2) {
            tests.push((self.area(&pair[0])?, self.criterion(&pair[1])?));
        }
        let shape = shape.unwrap_or((tests[0].0.height, tests[0].0.width));
        if tests
            .iter()
            .any(|(block, _)| (block.height, block.width) != shape)
        {
            return wrong(Wrong::Value);
        }
        let blocks = || tests.iter().map(|(block, _)| block);
        let height = blocks().map(Block::held_height).max().unwrap_or(0);
        let width = blocks().map(Block::held_width).max().unwrap_or(0);
        Ok((tests, (height, width)))
    }

    /// Whether the cells at one place of every tested range pass their criteria.
    fn passes(tests: &[(Block<'a>, Criterion)], row: usize, column: usize) -> Calculated<bool> {
        for (block, criterion) in tests {
            if !criterion.admits(&block.at(row, column))? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// `COUNTIFS`: how many places pass every criterion in its range, the empty cells past
    /// what the sheets hold included.
    fn count_where_all(&self, arguments: &'a [Expr]) -> Calculated<Value> {
        let (tests, (height, width)) = self.tests(arguments, None)?;
        check_visit(height, width)?;
        let mut count = 0.0;
        for (row, column) in positions(height, width) {
            count += f64::from(u8::from(Self::passes(&tests, row, column)?));
        }
        let (block, _) = &tests[0];
        let past = block.height as f64 * block.width as f64 - height as f64 * width as f64;
        if past > 0.0 {
            let mut empty_passes = true;
            for (_, criterion) in &tests {
                empty_passes = empty_passes && criterion.admits(&Value::Empty)?;
            }
            if empty_passes {
                count += past;
            }
        }
        Ok(Value::Number(count))
    }

    /// `SUMIFS` and `AVERAGEIFS`: `fold` over the numbers of the first range at the places
    /// that pass every criterion in its range.
    fn aggregate_where_all(
        &self,
        arguments: &'a [Expr],
        fold: fn(&[f64]) -> Calculated<f64>,
    ) -> Calculated<Value> {
        let (summed, pairs) = arguments.split_first().ok_or(Halt::Unknown)?;
        let summed = self.area(summed)?;
        let (tests, _) = self.tests(pairs, Some((summed.height, summed.width)))?;
        // A place past what the summed range's sheet holds has no number to add.
        let (height, width) = (summed.held_height(), summed.held_width());
        check_visit(height, width)?;
        let mut numbers = Vec::new();
        for (row, column) in positions(height, width) {
            if !Self::passes(&tests, row, column)? {
                continue;
            }
            match summed.at(row, column) {
                Value::Number(number) => numbers.push(number),
                Value::Error(error) => return wrong(error),
                Value::Empty | Value::Text(_) | Value::Bool(_) => {}
            }
        }
        fold(&numbers).map(Value::Number)
    }

    /// `SUMPRODUCT` over references of one shape: the sum of the products of the cells in the
    /// same place. A cell that holds no number is 0.
    fn sum_products(&self, arguments: &'a [Expr]) -> Calculated<Value> {
        let blocks = arguments
            .iter()
            .map(|argument| self.area(argument))
            .collect::<Calculated<Vec<_>>>()?;
        let first = blocks.first().ok_or(Halt::Unknown)?;
        if blocks
            .iter()
            .any(|block| (block.height, block.width) != (first.height, first.width))
        {
            return wrong(Wrong::Value);
        }
        let height = blocks.iter().map(Block::held_height).max().unwrap_or(0);
        let width = blocks.iter().map(Block::held_width).max().unwrap_or(0);
        check_visit(height, width)?;
        let mut sum = 0.0;
        for (row, column) in positions(height, width) {
            sum += product_at(&blocks, row, column)?;
        }
        finite(sum).map(Value::Number)
    }

    // --- Lookups ---

    /// `VLOOKUP` and `HLOOKUP`: finds a value along the first column or row of a table and
    /// gives the cell beside it in the column or row asked for.
    fn look_up(&self, arguments: &'a [Expr], along: Along) -> Calculated<Value> {
        let (lookup, table, index, approximate) = match arguments {
            [lookup, table, index] => (lookup, table, index, None),
            [lookup, table, index, approximate] => (lookup, table, index, Some(approximate)),
            _ => return Err(Halt::Unknown),
        };
        let lookup = self.scalar(lookup)?;
        let table = self.area(table)?;
        let index = self.number(index)?.trunc();
        let seek = match approximate {
            Some(approximate) if !self.truth(approximate)? => Seek::Exact,
            Some(_) | None => Seek::AtMost,
        };
        let (line, lines) = match along {
            Along::Column => (table.column(0)?, table.width),
            Along::Row => (table.row(0)?, table.height),
        };
        if index < 1.0 {
            return wrong(Wrong::Value);
        }
        if index > lines as f64 {
            return wrong(Wrong::Reference);
        }
        let across = index as usize - 1;
        let Some(position) = find(&lookup, &line, seek)? else {
            return wrong(Wrong::NotAvailable);
        };
        settled(match along {
            Along::Column => table.at(position, across),
            Along::Row => table.at(across, position),
        })
    }

    /// `MATCH`: the one-based place of a value in one row or column.
    fn match_position(&self, arguments: &'a [Expr]) -> Calculated<Value> {
        let (lookup, range, kind) = match arguments {
            [lookup, range] => (lookup, range, None),
            [lookup, range, kind] => (lookup, range, Some(kind)),
            _ => return Err(Halt::Unknown),
        };
        let lookup = self.scalar(lookup)?;
        let block = self.area(range)?;
        let kind = match kind {
            Some(kind) => self.number(kind)?,
            None => 1.0,
        };
        let seek = match kind.partial_cmp(&0.0).ok_or(Halt::Unknown)? {
            Ordering::Greater => Seek::AtMost,
            Ordering::Equal => Seek::Exact,
            Ordering::Less => Seek::AtLeast,
        };
        let line = match (block.height, block.width) {
            (_, 1) => block.column(0)?,
            (1, _) => block.row(0)?,
            _ => return wrong(Wrong::NotAvailable),
        };
        match find(&lookup, &line, seek)? {
            Some(position) => Ok(Value::Number((position + 1) as f64)),
            None => wrong(Wrong::NotAvailable),
        }
    }

    /// `INDEX` over one reference: the cell at a one-based row and column. One index alone
    /// counts along a single row or column.
    fn index(&self, arguments: &'a [Expr]) -> Calculated<Value> {
        let (area, first, second) = match arguments {
            [area, first] => (area, first, None),
            [area, first, second] => (area, first, Some(second)),
            _ => return Err(Halt::Unknown),
        };
        let block = self.area(area)?;
        let first = self.index_number(first)?;
        let (row, column) = match second {
            Some(second) => (first, self.index_number(second)?),
            None if block.height == 1 && block.width > 1 => (0.0, first),
            None => (first, 0.0),
        };
        let row = offset_within(row, block.height)?;
        let column = offset_within(column, block.width)?;
        settled(block.at(row, column))
    }

    /// A row or column number given to `INDEX`; one left out is 0.
    fn index_number(&self, argument: &'a Expr) -> Calculated<f64> {
        match argument {
            Expr::Omitted => Ok(0.0),
            _ => Ok(self.number(argument)?.trunc()),
        }
    }
}

/// A function of no arguments.
fn constant(arguments: &[Expr], value: Value) -> Calculated<Value> {
    if !arguments.is_empty() {
        return Err(Halt::Unknown);
    }
    Ok(value)
}

/// The product of the cells at one place in every block, a cell with no number being 0.
fn product_at(blocks: &[Block], row: usize, column: usize) -> Calculated<f64> {
    let mut product = 1.0;
    for block in blocks {
        product *= match block.at(row, column) {
            Value::Number(number) => number,
            Value::Error(error) => return wrong(error),
            Value::Empty | Value::Text(_) | Value::Bool(_) => 0.0,
        };
    }
    Ok(product)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A workbook in memory: the cells set, by sheet, row and column.
    #[derive(Default)]
    struct Grid {
        held: HashMap<(Option<String>, usize, usize), Value>,
    }

    impl Grid {
        /// The grid with `value` in the cell `name` writes, such as `B2` or `Other!A1`.
        fn with(mut self, name: &str, value: Value) -> Self {
            let area = parse(name).unwrap().reads().unwrap().remove(0);
            self.held.insert(
                (area.sheet, *area.rows.start(), *area.columns.start()),
                value,
            );
            self
        }

        /// The grid with `values` down a column from the cell `name` writes.
        fn with_column(mut self, name: &str, values: &[Value]) -> Self {
            let top = parse(name).unwrap();
            for (row, value) in values.iter().enumerate() {
                let area = top
                    .moved(row as isize, 0)
                    .unwrap()
                    .reads()
                    .unwrap()
                    .remove(0);
                self.held.insert(
                    (area.sheet, *area.rows.start(), *area.columns.start()),
                    value.clone(),
                );
            }
            self
        }
    }

    impl Cells for Grid {
        fn value(&self, sheet: Option<&str>, row: usize, column: usize) -> Value {
            let key = (sheet.map(str::to_owned), row, column);
            self.held.get(&key).cloned().unwrap_or(Value::Empty)
        }

        fn extent(&self, sheet: Option<&str>) -> Option<(usize, usize)> {
            let on_sheet = || {
                self.held
                    .keys()
                    .filter(|(held, _, _)| held.as_deref() == sheet)
            };
            if sheet.is_some() && on_sheet().next().is_none() {
                return None;
            }
            let rows = on_sheet().map(|(_, row, _)| row + 1).max().unwrap_or(0);
            let columns = on_sheet()
                .map(|(_, _, column)| column + 1)
                .max()
                .unwrap_or(0);
            Some((rows, columns))
        }
    }

    /// A sheet whose every cell holds 1, as large as a sheet can be.
    struct FullSheet;

    impl Cells for FullSheet {
        fn value(&self, _: Option<&str>, _: usize, _: usize) -> Value {
            Value::Number(1.0)
        }

        fn extent(&self, _: Option<&str>) -> Option<(usize, usize)> {
            Some((SHEET_ROWS, SHEET_COLUMNS))
        }
    }

    fn number(number: f64) -> Value {
        Value::Number(number)
    }

    fn text(text: &str) -> Value {
        Value::Text(text.to_owned())
    }

    /// What `formula` comes to over `grid`.
    fn value_in(grid: &Grid, formula: &str) -> Option<Value> {
        parse(formula)
            .unwrap_or_else(|| panic!("{formula} parses"))
            .value(grid)
    }

    /// What `formula` comes to over an empty sheet.
    fn value_of(formula: &str) -> Option<Value> {
        value_in(&Grid::default(), formula)
    }

    fn number_of(formula: &str) -> f64 {
        match value_of(formula) {
            Some(Value::Number(number)) => number,
            other => panic!("{formula} came to {other:?}"),
        }
    }

    fn error(wrong: Wrong) -> Option<Value> {
        Some(Value::Error(wrong))
    }

    fn area(
        sheet: Option<&str>,
        rows: RangeInclusive<usize>,
        columns: RangeInclusive<usize>,
    ) -> Area {
        Area {
            sheet: sheet.map(str::to_owned),
            rows,
            columns,
        }
    }

    /// Numbers, text, a truth value and an empty cell down column A.
    fn mixed_column() -> Grid {
        Grid::default().with_column(
            "A1",
            &[
                number(1.0),
                text("5"),
                Value::Bool(true),
                Value::Empty,
                number(3.0),
            ],
        )
    }

    /// Numbers and words in column A with a number beside each in column B.
    fn ledger() -> Grid {
        Grid::default()
            .with_column(
                "A1",
                &[
                    number(1.0),
                    number(6.0),
                    number(10.0),
                    text("apple"),
                    text("Apricot"),
                ],
            )
            .with_column(
                "B1",
                &[
                    number(10.0),
                    number(20.0),
                    number(30.0),
                    number(40.0),
                    number(50.0),
                ],
            )
    }

    /// Fruit names in D with a number in E, and rising numbers in G with a word in H.
    fn tables() -> Grid {
        Grid::default()
            .with_column("D1", &[text("pear"), text("Fig"), text("kiwi")])
            .with_column("E1", &[number(1.0), number(2.0), number(3.0)])
            .with_column("G1", &[number(10.0), number(20.0), number(30.0)])
            .with_column("H1", &[text("low"), text("mid"), text("high")])
            .with_column("J1", &[number(30.0), number(20.0), number(10.0)])
    }

    // --- Reading ---

    #[test]
    fn a_minus_sign_binds_tighter_than_a_power() {
        assert_eq!(number_of("-2^2"), 4.0);
        assert_eq!(number_of("2^-1"), 0.5);
        assert_eq!(number_of("2*-3"), -6.0);
        assert_eq!(number_of("--3"), 3.0);
    }

    #[test]
    fn operators_bind_in_excels_order() {
        assert_eq!(number_of("2+3*4"), 14.0);
        assert_eq!(number_of("(2+3)*4"), 20.0);
        assert_eq!(number_of("2^3^2"), 64.0);
        assert_eq!(number_of("2*3^2"), 18.0);
        assert_eq!(value_of("1+1&2"), Some(text("22")));
        assert_eq!(value_of("1&2=\"12\""), Some(Value::Bool(true)));
    }

    #[test]
    fn a_percent_sign_divides_by_a_hundred() {
        assert_eq!(number_of("10%"), 0.1);
        assert_eq!(number_of("200*50%"), 100.0);
        assert_eq!(number_of("-50%"), -0.5);
    }

    #[test]
    fn numbers_are_read_with_points_and_exponents() {
        assert_eq!(number_of("1.5"), 1.5);
        assert_eq!(number_of(".5"), 0.5);
        assert_eq!(number_of("1.5E+3"), 1500.0);
        assert_eq!(number_of("2e-2"), 0.02);
    }

    #[test]
    fn a_leading_equals_sign_and_spaces_are_passed_over() {
        assert_eq!(number_of("= 1 + 2 "), 3.0);
        assert_eq!(number_of(" SUM( 1 , 2 )"), 3.0);
        assert_eq!(number_of("1 +\n 2"), 3.0);
    }

    #[test]
    fn a_quote_written_twice_in_text_is_one_quote() {
        assert_eq!(value_of("\"say \"\"hi\"\"\""), Some(text("say \"hi\"")));
        assert_eq!(value_of("\"\""), Some(text("")));
    }

    #[test]
    fn truth_values_and_errors_are_read_in_either_case() {
        assert_eq!(value_of("true"), Some(Value::Bool(true)));
        assert_eq!(value_of("FALSE"), Some(Value::Bool(false)));
        assert_eq!(value_of("#N/A"), error(Wrong::NotAvailable));
        assert_eq!(value_of("#div/0!"), error(Wrong::DivideByZero));
    }

    #[test]
    fn every_error_is_named_by_its_own_text() {
        for wrong in Wrong::ALL {
            assert_eq!(Wrong::named(wrong.text()), Some(wrong));
            assert_eq!(value_of(wrong.text()), error(wrong));
        }
        assert_eq!(Wrong::named("#n/a"), Some(Wrong::NotAvailable));
        assert_eq!(Wrong::named("#SPILL!"), None);
    }

    #[test]
    fn function_names_are_read_in_either_case_and_without_their_prefix() {
        assert_eq!(number_of("sum(1,2)"), 3.0);
        assert_eq!(value_of("_xlfn.CONCAT(\"a\",\"b\")"), Some(text("ab")));
        assert_eq!(value_of("_xlfn.IFNA(#N/A,1)"), Some(number(1.0)));
    }

    #[test]
    fn text_that_is_not_a_formula_this_module_reads_is_refused() {
        let refused = [
            "",
            "Total",
            "Rate*2",
            "Table1[Amount]",
            "SUM(Table1[Amount])",
            "{1,2}",
            "SUM({1,2})",
            "A1 B2",
            "A1:B2 B1:C3",
            "A1,B2",
            "(A1,B2)",
            "Sheet1:Sheet3!A1",
            "'Sheet1:Sheet3'!A1",
            "[1]Sheet1!A1",
            "'[Book.xlsx]Sheet1'!A1",
            "1+",
            "SUM(A1",
            "(1",
            "1)",
            "A1:B",
            "A:1",
            "A1:B2:C3",
            "A1:INDEX(B:B,2)",
            "A0",
            "XFE1",
            "A1048577",
            "#SPILL!",
            "\"open",
            "1 2",
            "Sheet1!",
            "''!A1",
            "A1.5",
            "$",
            "@A1",
        ];
        for formula in refused {
            assert!(parse(formula).is_none(), "{formula} is refused");
        }
    }

    #[test]
    fn nesting_deeper_than_the_limit_is_refused() {
        let nested = |depth: usize| format!("{}1{}", "(".repeat(depth), ")".repeat(depth));
        assert!(parse(&nested(MAX_NESTING_DEPTH)).is_some());
        assert!(parse(&nested(MAX_NESTING_DEPTH + 1)).is_none());
        assert!(parse(&nested(4000)).is_none());
    }

    #[test]
    fn a_chain_of_operators_longer_than_the_limit_is_refused() {
        let chain = |terms: usize| vec!["1"; terms].join("+");
        assert_eq!(number_of(&chain(100)), 100.0);
        assert!(parse(&chain(MAX_TREE_DEPTH + 1)).is_none());
        assert!(parse(&"-".repeat(MAX_TREE_DEPTH + 1)).is_none());
        assert!(parse(&format!("{}1", "-".repeat(4000))).is_none());
    }

    #[test]
    fn a_formula_longer_than_excel_stores_is_refused() {
        let long = format!("\"{}\"", "a".repeat(MAX_FORMULA_BYTES));
        assert!(parse(&long).is_none());
    }

    // --- References ---

    #[test]
    fn a_formula_reads_the_cells_and_ranges_it_names() {
        let reads = |formula: &str| parse(formula).unwrap().reads();
        assert_eq!(reads("A1"), Some(vec![area(None, 0..=0, 0..=0)]));
        assert_eq!(reads("$C$5"), Some(vec![area(None, 4..=4, 2..=2)]));
        assert_eq!(reads("SUM(B2:C3)"), Some(vec![area(None, 1..=2, 1..=2)]));
        assert_eq!(reads("C3:B2"), Some(vec![area(None, 1..=2, 1..=2)]));
        assert_eq!(reads("AA10"), Some(vec![area(None, 9..=9, 26..=26)]));
        assert_eq!(
            reads("XFD1048576"),
            Some(vec![area(None, 1_048_575..=1_048_575, 16_383..=16_383)])
        );
        assert_eq!(
            reads("IF(A1>0,B1,C1)+D1"),
            Some(vec![
                area(None, 0..=0, 0..=0),
                area(None, 0..=0, 1..=1),
                area(None, 0..=0, 2..=2),
                area(None, 0..=0, 3..=3),
            ])
        );
        assert_eq!(reads("1+2"), Some(Vec::new()));
    }

    #[test]
    fn a_whole_column_or_row_reaches_the_end_of_the_sheet() {
        let reads = |formula: &str| parse(formula).unwrap().reads();
        assert_eq!(
            reads("SUM(A:C)"),
            Some(vec![area(None, 0..=usize::MAX, 0..=2)])
        );
        assert_eq!(
            reads("SUM($B:$B)"),
            Some(vec![area(None, 0..=usize::MAX, 1..=1)])
        );
        assert_eq!(
            reads("SUM(2:3)"),
            Some(vec![area(None, 1..=2, 0..=usize::MAX)])
        );
        assert_eq!(
            reads("SUM($1:$1)"),
            Some(vec![area(None, 0..=0, 0..=usize::MAX)])
        );
    }

    #[test]
    fn a_reference_to_another_sheet_names_the_sheet() {
        let reads = |formula: &str| parse(formula).unwrap().reads();
        assert_eq!(
            reads("Other!A1"),
            Some(vec![area(Some("Other"), 0..=0, 0..=0)])
        );
        assert_eq!(
            reads("SUM('My sheet'!A1:B2)"),
            Some(vec![area(Some("My sheet"), 0..=1, 0..=1)])
        );
        assert_eq!(
            reads("'Tom''s'!B:B"),
            Some(vec![area(Some("Tom's"), 0..=usize::MAX, 1..=1)])
        );
    }

    #[test]
    fn a_formula_that_reaches_cells_it_does_not_name_reads_everything() {
        for formula in [
            "INDIRECT(\"A1\")",
            "SUM(OFFSET(A1,1,1))",
            "1+indirect(B2)",
            "CELL(\"contents\")",
        ] {
            assert_eq!(parse(formula).unwrap().reads(), None, "{formula}");
            assert_eq!(value_of(formula), None, "{formula}");
        }
    }

    #[test]
    fn a_volatile_function_reads_nothing_and_is_not_calculated() {
        for formula in ["NOW()", "TODAY()", "RAND()", "RANDBETWEEN(1,6)"] {
            assert_eq!(
                parse(formula).unwrap().reads(),
                Some(Vec::new()),
                "{formula}"
            );
            assert_eq!(value_of(formula), None, "{formula}");
        }
    }

    #[test]
    fn an_unknown_function_parses_and_reads_but_is_not_calculated() {
        let formula = parse("XIRR(A1:A3,B1:B3)+1").unwrap();
        assert_eq!(
            formula.reads(),
            Some(vec![area(None, 0..=2, 0..=0), area(None, 0..=2, 1..=1)])
        );
        assert_eq!(formula.value(&Grid::default()), None);
        assert_eq!(value_of("IF(TRUE,1,XIRR(A1:A3,B1:B3))"), Some(number(1.0)));
    }

    #[test]
    fn a_moved_formula_moves_relative_references_and_keeps_fixed_ones() {
        let moved = parse("A1+$B$2+C$3+$D4+SUM(E5:$F$6)").unwrap().moved(2, 1);
        assert_eq!(moved, parse("B3+$B$2+D$3+$D6+SUM(F7:$F$6)"));
        assert_eq!(parse("B2*2").unwrap().moved(-1, -1), parse("A1*2"));
        assert_eq!(parse("Other!A1").unwrap().moved(1, 0), parse("Other!A2"));
    }

    #[test]
    fn a_moved_whole_column_moves_sideways_only() {
        assert_eq!(parse("SUM(A:B)").unwrap().moved(5, 1), parse("SUM(B:C)"));
        assert_eq!(parse("SUM(1:2)").unwrap().moved(1, 5), parse("SUM(2:3)"));
        assert_eq!(
            parse("SUM($A:$A)").unwrap().moved(5, 5),
            parse("SUM($A:$A)")
        );
    }

    #[test]
    fn a_formula_moved_off_the_sheet_is_refused() {
        assert_eq!(parse("A1").unwrap().moved(-1, 0), None);
        assert_eq!(parse("A1").unwrap().moved(0, -1), None);
        assert_eq!(parse("XFD1").unwrap().moved(0, 1), None);
        assert_eq!(parse("A1048576").unwrap().moved(1, 0), None);
        assert!(parse("$A$1").unwrap().moved(-1, -1).is_some());
    }

    #[test]
    fn a_reference_to_one_cell_gives_the_cells_value() {
        let grid = Grid::default()
            .with("B2", number(7.0))
            .with("Other!A1", text("far"));
        assert_eq!(value_in(&grid, "B2"), Some(number(7.0)));
        assert_eq!(value_in(&grid, "$B$2*2"), Some(number(14.0)));
        assert_eq!(value_in(&grid, "B2:B2+1"), Some(number(8.0)));
        assert_eq!(value_in(&grid, "Other!A1&\"!\""), Some(text("far!")));
    }

    #[test]
    fn a_formula_that_comes_to_an_empty_cell_comes_to_zero() {
        assert_eq!(value_of("A1"), Some(number(0.0)));
        assert_eq!(value_of("IF(TRUE,A1)"), Some(number(0.0)));
    }

    #[test]
    fn a_range_where_one_value_is_needed_is_not_calculated() {
        let grid = mixed_column();
        assert_eq!(value_in(&grid, "A1:A2+1"), None);
        assert_eq!(value_in(&grid, "A1:A2"), None);
        assert_eq!(value_in(&grid, "LEN(A1:A2)"), None);
        assert_eq!(value_in(&grid, "IF(A1:A2,1,2)"), None);
    }

    #[test]
    fn a_reference_to_a_sheet_the_workbook_lacks_is_a_reference_error() {
        let grid = Grid::default().with("Other!A1", number(1.0));
        assert_eq!(value_in(&grid, "Missing!A1"), error(Wrong::Reference));
        assert_eq!(value_in(&grid, "SUM(Missing!A:A)"), error(Wrong::Reference));
        assert_eq!(value_in(&grid, "SUM(Other!A:A)"), Some(number(1.0)));
    }

    #[test]
    fn a_whole_column_is_bounded_by_the_sheet() {
        let grid = mixed_column();
        assert_eq!(value_in(&grid, "SUM(A:A)"), Some(number(4.0)));
        assert_eq!(value_in(&grid, "SUM(1:1)"), Some(number(1.0)));
        assert_eq!(
            value_in(&grid, "COUNTBLANK(A:A)"),
            Some(number(1_048_572.0))
        );
        assert_eq!(value_in(&grid, "SUM(A1:A1048576)"), Some(number(4.0)));
    }

    #[test]
    fn an_area_of_more_cells_than_the_limit_is_not_calculated() {
        assert_eq!(
            parse("SUM(A1:A10)").unwrap().value(&FullSheet),
            Some(number(10.0))
        );
        assert_eq!(parse("SUM(A:C)").unwrap().value(&FullSheet), None);
        assert_eq!(parse("COUNTIF(A:C,1)").unwrap().value(&FullSheet), None);
    }

    // --- Coercion ---

    #[test]
    fn arithmetic_reads_empty_cells_truth_values_and_number_text_as_numbers() {
        assert_eq!(value_of("A1+1"), Some(number(1.0)));
        assert_eq!(value_of("TRUE+1"), Some(number(2.0)));
        assert_eq!(value_of("FALSE*5"), Some(number(0.0)));
        assert_eq!(value_of("\"3\"+1"), Some(number(4.0)));
        assert_eq!(value_of("\" 2.5 \"*2"), Some(number(5.0)));
        assert_eq!(value_of("-\"1e2\""), Some(number(-100.0)));
    }

    #[test]
    fn arithmetic_on_text_that_is_no_number_is_a_value_error() {
        assert_eq!(value_of("\"a\"+1"), error(Wrong::Value));
        assert_eq!(value_of("\"\"+1"), error(Wrong::Value));
        assert_eq!(value_of("1-\"Q1\""), error(Wrong::Value));
        assert_eq!(value_of("\"x\"%"), error(Wrong::Value));
    }

    #[test]
    fn arithmetic_on_text_excel_may_read_as_a_date_or_amount_is_not_calculated() {
        for formula in [
            "\"1/2/2024\"+1",
            "\"1,000\"+1",
            "\"5%\"*2",
            "\"$5\"+1",
            "\"3 Jan\"+1",
            "\"5 pm\"+0",
        ] {
            assert_eq!(value_of(formula), None, "{formula}");
        }
    }

    #[test]
    fn joining_writes_numbers_as_the_general_format_does() {
        assert_eq!(value_of("1&2"), Some(text("12")));
        assert_eq!(value_of("1/4&\"\""), Some(text("0.25")));
        assert_eq!(value_of("1/3&\"\""), Some(text("0.333333333333333")));
        assert_eq!(value_of("2/3&\"\""), Some(text("0.666666666666667")));
        assert_eq!(value_of("(0.1+0.2)&\"\""), Some(text("0.3")));
        assert_eq!(value_of("100000&\"\""), Some(text("100000")));
        assert_eq!(value_of("-1.5&\"x\""), Some(text("-1.5x")));
        assert_eq!(
            value_of("123456789012345&\"\""),
            Some(text("123456789012345"))
        );
        assert_eq!(value_of("1234.5678&\"\""), Some(text("1234.5678")));
        assert_eq!(value_of("0.001&\"\""), Some(text("0.001")));
        assert_eq!(value_of("0&\"\""), Some(text("0")));
        assert_eq!(value_of("-0&\"\""), Some(text("0")));
    }

    #[test]
    fn joining_writes_truth_values_as_words_and_empty_cells_as_nothing() {
        assert_eq!(value_of("TRUE&\"\""), Some(text("TRUE")));
        assert_eq!(value_of("\"is \"&(1>2)"), Some(text("is FALSE")));
        assert_eq!(value_of("A1&\"x\""), Some(text("x")));
    }

    #[test]
    fn joining_a_number_excel_writes_with_an_exponent_is_not_calculated() {
        assert_eq!(value_of("1E+15&\"\""), None);
        assert_eq!(value_of("999999999999999.9&\"\""), None);
        assert_eq!(value_of("0.00001&\"\""), None);
        assert_eq!(value_of("0.0001&\"\""), Some(text("0.0001")));
    }

    #[test]
    fn a_negative_zero_is_zero() {
        let Some(Value::Number(zero)) = value_of("-0") else {
            panic!("-0 is a number");
        };
        assert!(zero == 0.0 && zero.is_sign_positive());
    }

    // --- Comparison ---

    #[test]
    fn numbers_come_before_text_and_text_before_truth_values() {
        assert_eq!(value_of("1<\"a\""), Some(Value::Bool(true)));
        assert_eq!(value_of("999>\"1\""), Some(Value::Bool(false)));
        assert_eq!(value_of("\"z\"<FALSE"), Some(Value::Bool(true)));
        assert_eq!(value_of("TRUE>1000"), Some(Value::Bool(true)));
        assert_eq!(value_of("1=\"1\""), Some(Value::Bool(false)));
        assert_eq!(value_of("TRUE=1"), Some(Value::Bool(false)));
        assert_eq!(value_of("FALSE<TRUE"), Some(Value::Bool(true)));
    }

    #[test]
    fn text_compares_whatever_its_case() {
        assert_eq!(value_of("\"abc\"=\"ABC\""), Some(Value::Bool(true)));
        assert_eq!(value_of("\"abc\"<>\"ABD\""), Some(Value::Bool(true)));
        assert_eq!(value_of("\"apple\"<\"Banana\""), Some(Value::Bool(true)));
        assert_eq!(value_of("\"b\">=\"B\""), Some(Value::Bool(true)));
        assert_eq!(value_of("\"é\"=\"e\""), Some(Value::Bool(false)));
        assert_eq!(value_of("\"É\"=\"é\""), Some(Value::Bool(true)));
    }

    #[test]
    fn the_order_of_text_with_other_than_plain_letters_is_not_calculated() {
        assert_eq!(value_of("\"é\"<\"f\""), None);
        assert_eq!(value_of("\"a-b\">\"ab\""), None);
    }

    #[test]
    fn an_empty_cell_compares_as_zero_or_as_no_text() {
        assert_eq!(value_of("A1=0"), Some(Value::Bool(true)));
        assert_eq!(value_of("A1=\"\""), Some(Value::Bool(true)));
        assert_eq!(value_of("A1=FALSE"), Some(Value::Bool(true)));
        assert_eq!(value_of("A1=B1"), Some(Value::Bool(true)));
        assert_eq!(value_of("A1<1"), Some(Value::Bool(true)));
        assert_eq!(value_of("A1<\"a\""), Some(Value::Bool(true)));
    }

    #[test]
    fn numbers_compare_by_size() {
        assert_eq!(value_of("1<>2"), Some(Value::Bool(true)));
        assert_eq!(value_of("2>=2"), Some(Value::Bool(true)));
        assert_eq!(value_of("2<=1"), Some(Value::Bool(false)));
        assert_eq!(value_of("-1>-2"), Some(Value::Bool(true)));
    }

    #[test]
    fn numbers_that_differ_past_fifteen_digits_are_not_compared() {
        assert_eq!(value_of("0.1+0.2=0.3"), None);
        assert_eq!(value_of("0.5+0.25=0.75"), Some(Value::Bool(true)));
    }

    // --- Errors ---

    #[test]
    fn dividing_by_zero_is_an_error_and_too_large_a_result_is_a_number_error() {
        assert_eq!(value_of("1/0"), error(Wrong::DivideByZero));
        assert_eq!(value_of("0/0"), error(Wrong::DivideByZero));
        assert_eq!(value_of("1E+308*10"), error(Wrong::Number));
        assert_eq!(value_of("10^400"), error(Wrong::Number));
        assert_eq!(value_of("0^0"), error(Wrong::Number));
        assert_eq!(value_of("0^-1"), error(Wrong::DivideByZero));
    }

    #[test]
    fn a_root_of_a_negative_number_by_power_is_not_calculated() {
        assert_eq!(value_of("(-8)^(1/3)"), None);
        assert_eq!(value_of("(-2)^3"), Some(number(-8.0)));
    }

    #[test]
    fn numbers_that_all_but_cancel_are_not_calculated() {
        assert_eq!(value_of("0.1+0.2-0.3"), None);
        assert_eq!(value_of("0.3-0.3"), Some(number(0.0)));
    }

    #[test]
    fn an_error_passes_through_operators_and_functions() {
        let grid = Grid::default().with("A1", Value::Error(Wrong::NotAvailable));
        assert_eq!(value_in(&grid, "A1+1"), error(Wrong::NotAvailable));
        assert_eq!(value_in(&grid, "1&A1"), error(Wrong::NotAvailable));
        assert_eq!(value_in(&grid, "A1=1"), error(Wrong::NotAvailable));
        assert_eq!(value_in(&grid, "-A1"), error(Wrong::NotAvailable));
        assert_eq!(value_in(&grid, "ABS(A1)"), error(Wrong::NotAvailable));
        assert_eq!(value_in(&grid, "SUM(A1:A3)"), error(Wrong::NotAvailable));
        assert_eq!(value_in(&grid, "LEN(1/0)"), error(Wrong::DivideByZero));
        assert_eq!(value_in(&grid, "#REF!+A1"), error(Wrong::Reference));
        assert_eq!(value_in(&grid, "IF(A1,1,2)"), error(Wrong::NotAvailable));
    }

    #[test]
    fn iferror_and_ifna_catch_errors() {
        assert_eq!(value_of("IFERROR(1/0,5)"), Some(number(5.0)));
        assert_eq!(value_of("IFERROR(4,5)"), Some(number(4.0)));
        assert_eq!(value_of("IFERROR(\"a\"+1,\"bad\")"), Some(text("bad")));
        assert_eq!(value_of("IFNA(#N/A,1)"), Some(number(1.0)));
        assert_eq!(value_of("IFNA(1/0,1)"), error(Wrong::DivideByZero));
        assert_eq!(value_of("IFERROR(1/0,#N/A)"), error(Wrong::NotAvailable));
        assert_eq!(value_of("IFERROR(NOW(),1)"), None);
    }

    #[test]
    fn if_calculates_only_the_branch_it_chooses() {
        assert_eq!(value_of("IF(TRUE,1,1/0)"), Some(number(1.0)));
        assert_eq!(value_of("IF(FALSE,1/0,2)"), Some(number(2.0)));
        assert_eq!(value_of("IF(1>2,NOW(),\"no\")"), Some(text("no")));
        assert_eq!(value_of("IF(1/0,1,2)"), error(Wrong::DivideByZero));
    }

    #[test]
    fn if_fills_in_for_branches_left_out() {
        assert_eq!(value_of("IF(FALSE,1)"), Some(Value::Bool(false)));
        assert_eq!(value_of("IF(TRUE,,2)"), Some(number(0.0)));
        assert_eq!(value_of("IF(FALSE,1,)"), Some(number(0.0)));
        assert_eq!(value_of("IF(TRUE)"), None);
    }

    #[test]
    fn if_reads_its_condition_as_a_truth() {
        assert_eq!(value_of("IF(2,\"y\",\"n\")"), Some(text("y")));
        assert_eq!(value_of("IF(0,\"y\",\"n\")"), Some(text("n")));
        assert_eq!(value_of("IF(A1,\"y\",\"n\")"), Some(text("n")));
        assert_eq!(value_of("IF(\"true\",\"y\",\"n\")"), Some(text("y")));
        assert_eq!(value_of("IF(\"maybe\",\"y\",\"n\")"), error(Wrong::Value));
    }

    // --- Aggregates ---

    #[test]
    fn aggregates_over_a_range_skip_text_truth_values_and_empty_cells() {
        let grid = mixed_column();
        assert_eq!(value_in(&grid, "SUM(A1:A5)"), Some(number(4.0)));
        assert_eq!(value_in(&grid, "AVERAGE(A1:A5)"), Some(number(2.0)));
        assert_eq!(value_in(&grid, "MIN(A1:A5)"), Some(number(1.0)));
        assert_eq!(value_in(&grid, "MAX(A1:A5)"), Some(number(3.0)));
        assert_eq!(value_in(&grid, "PRODUCT(A1:A5)"), Some(number(3.0)));
        assert_eq!(value_in(&grid, "MEDIAN(A1:A5)"), Some(number(2.0)));
        assert_eq!(value_in(&grid, "COUNT(A1:A5)"), Some(number(2.0)));
        assert_eq!(value_in(&grid, "SUM(A2)"), Some(number(0.0)));
        assert_eq!(value_in(&grid, "SUM(A1:A5,A1,10)"), Some(number(15.0)));
    }

    #[test]
    fn aggregates_count_text_and_truth_values_given_directly() {
        assert_eq!(value_of("SUM(\"3\",TRUE)"), Some(number(4.0)));
        assert_eq!(value_of("AVERAGE(\"3\",TRUE)"), Some(number(2.0)));
        assert_eq!(value_of("MAX(\"7\",2)"), Some(number(7.0)));
        assert_eq!(value_of("PRODUCT(\"3\",TRUE,2)"), Some(number(6.0)));
        assert_eq!(value_of("SUM(\"a\")"), error(Wrong::Value));
        assert_eq!(value_of("MIN(1,\"a\")"), error(Wrong::Value));
        assert_eq!(value_of("SUM(1,,2)"), None);
    }

    #[test]
    fn aggregates_of_no_numbers_have_excels_answers() {
        let grid = mixed_column();
        assert_eq!(
            value_in(&grid, "AVERAGE(A2:A4)"),
            error(Wrong::DivideByZero)
        );
        assert_eq!(value_in(&grid, "SUM(A2:A4)"), Some(number(0.0)));
        assert_eq!(value_in(&grid, "MIN(A2:A4)"), Some(number(0.0)));
        assert_eq!(value_in(&grid, "MAX(A2:A4)"), Some(number(0.0)));
        assert_eq!(value_in(&grid, "PRODUCT(A2:A4)"), Some(number(0.0)));
        assert_eq!(value_in(&grid, "MEDIAN(A2:A4)"), error(Wrong::Number));
    }

    #[test]
    fn median_is_the_middle_number_or_the_mean_of_the_middle_two() {
        assert_eq!(value_of("MEDIAN(5,1,3)"), Some(number(3.0)));
        assert_eq!(value_of("MEDIAN(4,1,3,2)"), Some(number(2.5)));
    }

    #[test]
    fn count_counts_numbers_and_counta_counts_everything_held() {
        let grid = mixed_column().with("A6", Value::Error(Wrong::NotAvailable));
        assert_eq!(value_in(&grid, "COUNT(A1:A6)"), Some(number(2.0)));
        assert_eq!(
            value_in(&grid, "COUNT(A1:A6,\"3\",TRUE,\"x\",1/0)"),
            Some(number(4.0))
        );
        assert_eq!(value_in(&grid, "COUNTA(A1:A6)"), Some(number(5.0)));
        assert_eq!(value_in(&grid, "COUNTA(A1:A6,\"\",1/0)"), Some(number(7.0)));
        assert_eq!(value_in(&grid, "COUNTBLANK(A1:A6)"), Some(number(1.0)));
        assert_eq!(value_in(&grid, "COUNTBLANK(A1:A10)"), Some(number(5.0)));
        assert_eq!(value_in(&grid, "COUNTBLANK(5)"), None);
    }

    #[test]
    fn countblank_counts_text_of_no_characters() {
        let grid = Grid::default()
            .with_column("A1", &[text(""), text("a"), Value::Empty])
            .with("A4", number(0.0));
        assert_eq!(value_in(&grid, "COUNTBLANK(A1:A4)"), Some(number(2.0)));
    }

    // --- Logic ---

    #[test]
    fn and_or_and_not_work_on_truths() {
        assert_eq!(value_of("AND(TRUE,1)"), Some(Value::Bool(true)));
        assert_eq!(value_of("AND(TRUE,0)"), Some(Value::Bool(false)));
        assert_eq!(value_of("OR(FALSE,0)"), Some(Value::Bool(false)));
        assert_eq!(value_of("OR(FALSE,2>1)"), Some(Value::Bool(true)));
        assert_eq!(value_of("NOT(TRUE)"), Some(Value::Bool(false)));
        assert_eq!(value_of("NOT(0)"), Some(Value::Bool(true)));
        assert_eq!(value_of("TRUE()"), Some(Value::Bool(true)));
        assert_eq!(value_of("FALSE()"), Some(Value::Bool(false)));
        assert_eq!(value_of("AND(\"x\")"), error(Wrong::Value));
        assert_eq!(value_of("AND(TRUE,1/0)"), error(Wrong::DivideByZero));
    }

    #[test]
    fn and_and_or_skip_text_and_empty_cells_in_a_range() {
        let grid = mixed_column();
        assert_eq!(value_in(&grid, "AND(A1:A5)"), Some(Value::Bool(true)));
        assert_eq!(value_in(&grid, "OR(A2,A4)"), error(Wrong::Value));
        let grid = grid.with("A6", number(0.0));
        assert_eq!(value_in(&grid, "AND(A1:A6)"), Some(Value::Bool(false)));
        assert_eq!(value_in(&grid, "OR(A1:A6)"), Some(Value::Bool(true)));
    }

    #[test]
    fn the_is_functions_tell_kinds_of_value_apart() {
        let grid = Grid::default().with("A2", number(1.0)).with("A3", text(""));
        assert_eq!(value_in(&grid, "ISBLANK(A1)"), Some(Value::Bool(true)));
        assert_eq!(value_in(&grid, "ISBLANK(A2)"), Some(Value::Bool(false)));
        assert_eq!(value_in(&grid, "ISBLANK(A3)"), Some(Value::Bool(false)));
        assert_eq!(value_in(&grid, "ISNUMBER(A2)"), Some(Value::Bool(true)));
        assert_eq!(value_in(&grid, "ISNUMBER(\"1\")"), Some(Value::Bool(false)));
        assert_eq!(value_in(&grid, "ISTEXT(A3)"), Some(Value::Bool(true)));
        assert_eq!(value_in(&grid, "ISTEXT(A1)"), Some(Value::Bool(false)));
        assert_eq!(value_in(&grid, "ISERROR(1/0)"), Some(Value::Bool(true)));
        assert_eq!(value_in(&grid, "ISERROR(1)"), Some(Value::Bool(false)));
        assert_eq!(value_in(&grid, "ISNA(#N/A)"), Some(Value::Bool(true)));
        assert_eq!(value_in(&grid, "ISNA(1/0)"), Some(Value::Bool(false)));
        assert_eq!(value_in(&grid, "ISNUMBER(1/0)"), Some(Value::Bool(false)));
        assert_eq!(value_in(&grid, "ISERROR(NOW())"), None);
    }

    // --- Numbers ---

    #[test]
    fn rounding_goes_half_away_from_zero() {
        assert_eq!(number_of("ROUND(2.5,0)"), 3.0);
        assert_eq!(number_of("ROUND(-2.5,0)"), -3.0);
        assert_eq!(number_of("ROUND(0.5,0)"), 1.0);
        assert_eq!(number_of("ROUND(2.4,0)"), 2.0);
        assert_eq!(number_of("ROUND(2.71828,2)"), 2.72);
        assert_eq!(number_of("ROUND(2.5,0.9)"), 3.0);
    }

    #[test]
    fn rounding_works_on_the_fifteen_digits_excel_keeps() {
        assert_eq!(number_of("ROUND(1.005,2)"), 1.01);
        assert_eq!(number_of("ROUND(2.675,2)"), 2.68);
        assert_eq!(number_of("ROUND(0.285,2)"), 0.29);
        assert_eq!(number_of("ROUNDUP(1.1,1)"), 1.1);
        assert_eq!(number_of("ROUNDDOWN(8.2,1)"), 8.2);
        assert_eq!(value_of("INT(0.29*100)"), None);
    }

    #[test]
    fn rounding_takes_negative_digit_counts() {
        assert_eq!(number_of("ROUND(1234.567,-2)"), 1200.0);
        assert_eq!(number_of("ROUND(1250,-2)"), 1300.0);
        assert_eq!(number_of("ROUNDUP(1201,-2)"), 1300.0);
        assert_eq!(number_of("ROUNDDOWN(1299,-2)"), 1200.0);
        assert_eq!(number_of("ROUND(44,-2)"), 0.0);
    }

    #[test]
    fn roundup_goes_away_from_zero_and_rounddown_toward_it() {
        assert_eq!(number_of("ROUNDUP(1.21,1)"), 1.3);
        assert_eq!(number_of("ROUNDUP(-1.21,1)"), -1.3);
        assert_eq!(number_of("ROUNDDOWN(1.29,1)"), 1.2);
        assert_eq!(number_of("ROUNDDOWN(-1.29,1)"), -1.2);
        assert_eq!(number_of("ROUNDUP(2,0)"), 2.0);
    }

    #[test]
    fn int_goes_down_and_trunc_toward_zero() {
        assert_eq!(number_of("INT(1.9)"), 1.0);
        assert_eq!(number_of("INT(-1.5)"), -2.0);
        assert_eq!(number_of("TRUNC(-1.5)"), -1.0);
        assert_eq!(number_of("TRUNC(1.239,2)"), 1.23);
        assert_eq!(number_of("TRUNC(1299,-2)"), 1200.0);
    }

    #[test]
    fn mod_takes_the_sign_of_the_divisor() {
        assert_eq!(number_of("MOD(5,3)"), 2.0);
        assert_eq!(number_of("MOD(-5,3)"), 1.0);
        assert_eq!(number_of("MOD(5,-3)"), -1.0);
        assert_eq!(number_of("MOD(6,3)"), 0.0);
        assert_eq!(number_of("MOD(5.5,2)"), 1.5);
        assert_eq!(value_of("MOD(5,0)"), error(Wrong::DivideByZero));
        assert_eq!(value_of("MOD(0.3,0.1)"), None);
        assert_eq!(value_of("MOD(1,0.1)"), None);
    }

    #[test]
    fn the_number_functions_have_excels_answers_and_errors() {
        assert_eq!(number_of("ABS(-2)"), 2.0);
        assert_eq!(number_of("SQRT(9)"), 3.0);
        assert_eq!(value_of("SQRT(-1)"), error(Wrong::Number));
        assert_eq!(number_of("POWER(2,10)"), 1024.0);
        assert_eq!(value_of("POWER(0,0)"), error(Wrong::Number));
        assert_eq!(number_of("SIGN(-3)"), -1.0);
        assert_eq!(number_of("SIGN(0)"), 0.0);
        assert_eq!(number_of("SIGN(0.1)"), 1.0);
        assert_eq!(number_of("PI()"), std::f64::consts::PI);
        assert_eq!(value_of("ABS(\"x\")"), error(Wrong::Value));
        assert_eq!(value_of("ABS(1,2)"), None);
        assert_eq!(value_of("PI(1)"), None);
    }

    // --- Text ---

    #[test]
    fn concatenate_and_concat_join_their_arguments() {
        let grid = Grid::default().with_column("A1", &[text("a"), number(1.5), Value::Bool(true)]);
        assert_eq!(value_of("CONCATENATE(\"a\",1,TRUE)"), Some(text("a1TRUE")));
        assert_eq!(value_in(&grid, "CONCATENATE(A1,A2)"), Some(text("a1.5")));
        assert_eq!(value_in(&grid, "CONCATENATE(A1:A3)"), None);
        assert_eq!(
            value_in(&grid, "CONCAT(A1:A4,\"!\")"),
            Some(text("a1.5TRUE!"))
        );
        assert_eq!(value_of("CONCAT(\"a\",1/0)"), error(Wrong::DivideByZero));
    }

    #[test]
    fn len_counts_characters_as_excel_does() {
        assert_eq!(number_of("LEN(\"héllo\")"), 5.0);
        assert_eq!(number_of("LEN(\"\")"), 0.0);
        assert_eq!(number_of("LEN(1234.5)"), 6.0);
        assert_eq!(number_of("LEN(TRUE)"), 4.0);
        assert_eq!(number_of("LEN(\"😀\")"), 2.0);
        assert_eq!(number_of("LEN(A1)"), 0.0);
    }

    #[test]
    fn left_right_and_mid_cut_text() {
        assert_eq!(value_of("LEFT(\"hello\",2)"), Some(text("he")));
        assert_eq!(value_of("LEFT(\"hello\")"), Some(text("h")));
        assert_eq!(value_of("LEFT(\"hello\",99)"), Some(text("hello")));
        assert_eq!(value_of("LEFT(\"hello\",0)"), Some(text("")));
        assert_eq!(value_of("RIGHT(\"hello\",3)"), Some(text("llo")));
        assert_eq!(value_of("RIGHT(\"hello\")"), Some(text("o")));
        assert_eq!(value_of("RIGHT(12345,2)"), Some(text("45")));
        assert_eq!(value_of("MID(\"hello\",2,3)"), Some(text("ell")));
        assert_eq!(value_of("MID(\"hello\",4,99)"), Some(text("lo")));
        assert_eq!(value_of("MID(\"hello\",9,2)"), Some(text("")));
    }

    #[test]
    fn cutting_text_with_bad_counts_is_a_value_error() {
        assert_eq!(value_of("LEFT(\"hello\",-1)"), error(Wrong::Value));
        assert_eq!(value_of("RIGHT(\"hello\",-1)"), error(Wrong::Value));
        assert_eq!(value_of("MID(\"hello\",0,1)"), error(Wrong::Value));
        assert_eq!(value_of("MID(\"hello\",1,-1)"), error(Wrong::Value));
        assert_eq!(value_of("LEFT(\"a😀b\",2)"), None);
    }

    #[test]
    fn upper_lower_trim_and_exact_work_on_text() {
        assert_eq!(value_of("UPPER(\"héllo 1\")"), Some(text("HÉLLO 1")));
        assert_eq!(value_of("LOWER(\"HÉLLO\")"), Some(text("héllo")));
        assert_eq!(value_of("UPPER(\"straße\")"), None);
        assert_eq!(value_of("TRIM(\"  a   b  \")"), Some(text("a b")));
        assert_eq!(value_of("TRIM(\"\")"), Some(text("")));
        assert_eq!(value_of("EXACT(\"a\",\"A\")"), Some(Value::Bool(false)));
        assert_eq!(value_of("EXACT(\"a\",\"a\")"), Some(Value::Bool(true)));
        assert_eq!(value_of("EXACT(1,\"1\")"), Some(Value::Bool(true)));
    }

    // --- Criteria ---

    #[test]
    fn sumifs_countifs_and_averageifs_ask_every_criterion_of_its_own_range() {
        let grid = Grid::default()
            .with_column(
                "A1",
                &[text("paid"), text("open"), text("paid"), text("paid")],
            )
            .with_column("B1", &[number(5.0), number(7.0), number(20.0), text("n/a")])
            .with_column("C1", &[text("x"), text("x"), text("y"), text("x")]);
        assert_eq!(
            value_in(&grid, "SUMIFS(B1:B4,A1:A4,\"paid\")"),
            Some(number(25.0))
        );
        assert_eq!(
            value_in(&grid, "SUMIFS(B1:B4,A1:A4,\"paid\",C1:C4,\"x\")"),
            Some(number(5.0))
        );
        assert_eq!(
            value_in(&grid, "SUMIFS(B:B,A:A,\"paid\",B:B,\">6\")"),
            Some(number(20.0))
        );
        assert_eq!(
            value_in(&grid, "COUNTIFS(A1:A4,\"paid\",C1:C4,\"x\")"),
            Some(number(2.0))
        );
        assert_eq!(
            value_in(&grid, "AVERAGEIFS(B1:B4,A1:A4,\"paid\")"),
            Some(number(12.5))
        );
        // Nothing passes: a sum of nothing is 0, and a mean of nothing divides by it.
        assert_eq!(
            value_in(&grid, "SUMIFS(B1:B4,A1:A4,\"void\")"),
            Some(number(0.0))
        );
        assert_eq!(
            value_in(&grid, "AVERAGEIFS(B1:B4,A1:A4,\"void\")"),
            Some(Value::Error(Wrong::DivideByZero))
        );
        // Ranges of different shapes, and a criterion without its range.
        assert_eq!(
            value_in(&grid, "SUMIFS(B1:B4,A1:A3,\"paid\")"),
            Some(Value::Error(Wrong::Value))
        );
        assert_eq!(value_in(&grid, "SUMIFS(B1:B4,A1:A4)"), None);
        assert_eq!(value_in(&grid, "COUNTIFS(A1:A4)"), None);
    }

    #[test]
    fn sumif_takes_a_number_text_or_a_comparison_as_its_criterion() {
        let grid = ledger();
        assert_eq!(value_in(&grid, "SUMIF(A1:A5,6,B1:B5)"), Some(number(20.0)));
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A5,\"6\",B1:B5)"),
            Some(number(20.0))
        );
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A5,\"=6\",B1:B5)"),
            Some(number(20.0))
        );
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A5,\">5\",B1:B5)"),
            Some(number(50.0))
        );
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A5,\">=6\",B1:B5)"),
            Some(number(50.0))
        );
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A5,\"<6\",B1:B5)"),
            Some(number(10.0))
        );
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A5,\"<=6\",B1:B5)"),
            Some(number(30.0))
        );
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A5,\"<>6\",B1:B5)"),
            Some(number(130.0))
        );
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A5,\"APPLE\",B1:B5)"),
            Some(number(40.0))
        );
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A5,\"<>apple\",B1:B5)"),
            Some(number(110.0))
        );
        assert_eq!(value_in(&grid, "SUMIF(A1:A5,\">5\")"), Some(number(16.0)));
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A5,\"pear\",B1:B5)"),
            Some(number(0.0))
        );
    }

    #[test]
    fn a_criterion_takes_wildcards_and_a_tilde_before_a_literal_one() {
        let grid = ledger().with("A6", text("a*")).with("B6", number(60.0));
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A6,\"a*\",B1:B6)"),
            Some(number(150.0))
        );
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A6,\"?pple\",B1:B6)"),
            Some(number(40.0))
        );
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A6,\"*p*\",B1:B6)"),
            Some(number(90.0))
        );
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A6,\"a~*\",B1:B6)"),
            Some(number(60.0))
        );
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A6,\"<>a*\",B1:B6)"),
            Some(number(60.0))
        );
        assert_eq!(value_in(&grid, "COUNTIF(A1:A6,\"*\")"), Some(number(3.0)));
        assert_eq!(value_in(&grid, "COUNTIF(A1:A6,\"??\")"), Some(number(1.0)));
        assert_eq!(value_in(&grid, "COUNTIF(A1:A6,\"a~b\")"), None);
    }

    #[test]
    fn sumif_sums_from_the_first_cell_of_its_sum_range() {
        let grid = ledger();
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A3,\">5\",B1)"),
            Some(number(50.0))
        );
        assert_eq!(value_in(&grid, "SUMIF(A:A,\">5\",B:B)"), Some(number(50.0)));
    }

    #[test]
    fn countif_counts_the_cells_that_pass() {
        let grid = ledger();
        assert_eq!(value_in(&grid, "COUNTIF(A1:A5,\">1\")"), Some(number(2.0)));
        assert_eq!(value_in(&grid, "COUNTIF(A1:A5,10)"), Some(number(1.0)));
        assert_eq!(
            value_in(&grid, "COUNTIF(A1:A5,\"apricot\")"),
            Some(number(1.0))
        );
        assert_eq!(value_in(&grid, "COUNTIF(A1:A5,\"<>\")"), Some(number(5.0)));
        assert_eq!(value_in(&grid, "COUNTIF(A1:A8,\"\")"), Some(number(3.0)));
        assert_eq!(
            value_in(&grid, "COUNTIF(A1:A8,\"<>apple\")"),
            Some(number(7.0))
        );
        assert_eq!(value_in(&grid, "COUNTIF(A1:A5,B1)"), Some(number(1.0)));
        assert_eq!(value_in(&grid, "COUNTIF(5,5)"), None);
    }

    #[test]
    fn a_number_criterion_admits_text_that_writes_the_number() {
        let grid =
            Grid::default().with_column("A1", &[number(5.0), text("5"), text("05"), text("five")]);
        assert_eq!(value_in(&grid, "COUNTIF(A1:A4,5)"), Some(number(3.0)));
        assert_eq!(value_in(&grid, "COUNTIF(A1:A4,\"<>5\")"), Some(number(1.0)));
        assert_eq!(value_in(&grid, "COUNTIF(A1:A4,\">4\")"), None);
    }

    #[test]
    fn a_criterion_excel_may_read_as_a_date_is_not_calculated() {
        let grid = ledger();
        assert_eq!(value_in(&grid, "COUNTIF(A1:A5,\">1/1/2024\")"), None);
        assert_eq!(value_in(&grid, "COUNTIF(A1:A5,\"5%\")"), None);
        assert_eq!(value_in(&grid, "COUNTIF(A1:A5,C9)"), None);
        assert_eq!(value_in(&grid, "COUNTIF(A1:A5,1/0)"), None);
    }

    #[test]
    fn an_error_cell_passes_no_criterion_and_not_equal_to_it_is_not_calculated() {
        let grid = ledger().with("A2", Value::Error(Wrong::NotAvailable));
        assert_eq!(value_in(&grid, "COUNTIF(A1:A5,\">0\")"), Some(number(2.0)));
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A5,\"a*\",B1:B5)"),
            Some(number(90.0))
        );
        assert_eq!(value_in(&grid, "COUNTIF(A1:A5,\"<>1\")"), None);
    }

    #[test]
    fn averageif_averages_the_cells_that_pass() {
        let grid = ledger();
        assert_eq!(
            value_in(&grid, "AVERAGEIF(A1:A3,\">=6\")"),
            Some(number(8.0))
        );
        assert_eq!(
            value_in(&grid, "AVERAGEIF(A1:A5,\"a*\",B1:B5)"),
            Some(number(45.0))
        );
        assert_eq!(
            value_in(&grid, "AVERAGEIF(A1:A5,\">100\")"),
            error(Wrong::DivideByZero)
        );
    }

    #[test]
    fn sumif_passes_on_an_error_in_a_cell_it_sums() {
        let grid = ledger().with("B2", Value::Error(Wrong::NotAvailable));
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A5,\">5\",B1:B5)"),
            error(Wrong::NotAvailable)
        );
        assert_eq!(
            value_in(&grid, "SUMIF(A1:A5,\">6\",B1:B5)"),
            Some(number(30.0))
        );
    }

    #[test]
    fn sumproduct_multiplies_ranges_of_one_shape_cell_by_cell() {
        let grid = ledger();
        assert_eq!(
            value_in(&grid, "SUMPRODUCT(A1:A3,B1:B3)"),
            Some(number(430.0))
        );
        assert_eq!(
            value_in(&grid, "SUMPRODUCT(A1:A5,B1:B5)"),
            Some(number(430.0))
        );
        assert_eq!(value_in(&grid, "SUMPRODUCT(A1:A3)"), Some(number(17.0)));
        assert_eq!(value_in(&grid, "SUMPRODUCT(A:A,B:B)"), Some(number(430.0)));
        assert_eq!(
            value_in(&grid, "SUMPRODUCT(A1:A3,B1:B2)"),
            error(Wrong::Value)
        );
        assert_eq!(value_in(&grid, "SUMPRODUCT((A1:A3>1)*B1:B3)"), None);
    }

    // --- Lookups ---

    #[test]
    fn vlookup_finds_an_exact_match_whatever_its_case_and_with_wildcards() {
        let grid = tables();
        assert_eq!(
            value_in(&grid, "VLOOKUP(\"fig\",D1:E3,2,FALSE)"),
            Some(number(2.0))
        );
        assert_eq!(
            value_in(&grid, "VLOOKUP(\"k*\",D1:E3,2,0)"),
            Some(number(3.0))
        );
        assert_eq!(
            value_in(&grid, "VLOOKUP(\"f?g\",D1:E3,1,FALSE)"),
            Some(text("Fig"))
        );
        assert_eq!(
            value_in(&grid, "VLOOKUP(20,G1:H3,2,FALSE)"),
            Some(text("mid"))
        );
        assert_eq!(
            value_in(&grid, "VLOOKUP(\"plum\",D1:E3,2,FALSE)"),
            error(Wrong::NotAvailable)
        );
        assert_eq!(
            value_in(&grid, "VLOOKUP(\"20\",G1:H3,2,FALSE)"),
            error(Wrong::NotAvailable)
        );
        assert_eq!(
            value_in(&grid, "VLOOKUP(\"fig\",D:E,2,FALSE)"),
            Some(number(2.0))
        );
    }

    #[test]
    fn vlookup_answers_a_column_outside_its_table_with_an_error() {
        let grid = tables();
        assert_eq!(
            value_in(&grid, "VLOOKUP(\"fig\",D1:E3,3,FALSE)"),
            error(Wrong::Reference)
        );
        assert_eq!(
            value_in(&grid, "VLOOKUP(\"fig\",D1:E3,0,FALSE)"),
            error(Wrong::Value)
        );
        assert_eq!(
            value_in(&grid, "VLOOKUP(1/0,D1:E3,2,FALSE)"),
            error(Wrong::DivideByZero)
        );
    }

    #[test]
    fn vlookup_finds_the_last_cell_not_above_the_value_in_sorted_cells() {
        let grid = tables();
        assert_eq!(value_in(&grid, "VLOOKUP(25,G1:H3,2)"), Some(text("mid")));
        assert_eq!(
            value_in(&grid, "VLOOKUP(30,G1:H3,2,TRUE)"),
            Some(text("high"))
        );
        assert_eq!(
            value_in(&grid, "VLOOKUP(999,G1:H3,2,1)"),
            Some(text("high"))
        );
        assert_eq!(value_in(&grid, "VLOOKUP(10,G1:H3,2)"), Some(text("low")));
        assert_eq!(
            value_in(&grid, "VLOOKUP(5,G1:H3,2)"),
            error(Wrong::NotAvailable)
        );
        assert_eq!(value_in(&grid, "VLOOKUP(25,G1:H5,2)"), Some(text("mid")));
        assert_eq!(value_in(&grid, "VLOOKUP(25,G:H,2)"), Some(text("mid")));
    }

    #[test]
    fn an_approximate_lookup_in_cells_that_are_not_sorted_is_not_calculated() {
        let grid = tables();
        assert_eq!(value_in(&grid, "VLOOKUP(25,J1:J3,1)"), None);
        assert_eq!(value_in(&grid, "VLOOKUP(\"fig\",D1:E3,2)"), None);
        assert_eq!(value_in(&grid, "VLOOKUP(25,D1:E3,2)"), None);
        assert_eq!(value_in(&grid, "MATCH(25,G1:G3,-1)"), None);
    }

    #[test]
    fn hlookup_searches_the_first_row() {
        let grid = Grid::default()
            .with("A1", text("q1"))
            .with("B1", text("q2"))
            .with("A2", number(100.0))
            .with("B2", number(200.0));
        assert_eq!(
            value_in(&grid, "HLOOKUP(\"Q2\",A1:B2,2,FALSE)"),
            Some(number(200.0))
        );
        assert_eq!(
            value_in(&grid, "HLOOKUP(\"q3\",A1:B2,2,FALSE)"),
            error(Wrong::NotAvailable)
        );
        assert_eq!(
            value_in(&grid, "HLOOKUP(\"q1\",A1:B2,3,FALSE)"),
            error(Wrong::Reference)
        );
        assert_eq!(
            value_in(&grid, "HLOOKUP(\"q1z\",A1:B2,2,TRUE)"),
            Some(number(100.0))
        );
    }

    #[test]
    fn match_gives_the_place_of_a_value_in_a_row_or_column() {
        let grid = tables();
        assert_eq!(value_in(&grid, "MATCH(20,G1:G3,0)"), Some(number(2.0)));
        assert_eq!(
            value_in(&grid, "MATCH(\"KIWI\",D1:D3,0)"),
            Some(number(3.0))
        );
        assert_eq!(value_in(&grid, "MATCH(\"*i*\",D1:D3,0)"), Some(number(2.0)));
        assert_eq!(value_in(&grid, "MATCH(25,G1:G3)"), Some(number(2.0)));
        assert_eq!(value_in(&grid, "MATCH(25,G1:G3,1)"), Some(number(2.0)));
        assert_eq!(value_in(&grid, "MATCH(15,J1:J3,-1)"), Some(number(2.0)));
        assert_eq!(
            value_in(&grid, "MATCH(40,J1:J3,-1)"),
            error(Wrong::NotAvailable)
        );
        assert_eq!(
            value_in(&grid, "MATCH(21,G1:G3,0)"),
            error(Wrong::NotAvailable)
        );
        assert_eq!(
            value_in(&grid, "MATCH(20,G1:H3,0)"),
            error(Wrong::NotAvailable)
        );
        assert_eq!(value_in(&grid, "MATCH(\"mid\",G2:H2,0)"), Some(number(2.0)));
    }

    #[test]
    fn index_gives_the_cell_at_a_row_and_column_of_an_area() {
        let grid = tables();
        assert_eq!(value_in(&grid, "INDEX(G1:H3,2,2)"), Some(text("mid")));
        assert_eq!(value_in(&grid, "INDEX(G1:G3,3)"), Some(number(30.0)));
        assert_eq!(value_in(&grid, "INDEX(G2:H2,2)"), Some(text("mid")));
        assert_eq!(value_in(&grid, "INDEX(G2:H2,,2)"), Some(text("mid")));
        assert_eq!(value_in(&grid, "INDEX(G1:G3,2,0)"), Some(number(20.0)));
        assert_eq!(
            value_in(&grid, "INDEX(H:H,MATCH(30,G:G,0))"),
            Some(text("high"))
        );
        assert_eq!(value_in(&grid, "INDEX(G1:H3,4,1)"), error(Wrong::Reference));
        assert_eq!(value_in(&grid, "INDEX(G1:H3,1,3)"), error(Wrong::Reference));
        assert_eq!(value_in(&grid, "INDEX(G1:H3,-1,1)"), error(Wrong::Value));
        assert_eq!(value_in(&grid, "INDEX(G1:H3,2)"), None);
        assert_eq!(value_in(&grid, "INDEX(G1:H3,0,1)"), None);
    }
}
