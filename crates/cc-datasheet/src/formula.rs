//! Formula tokenizer, recursive-descent parser, evaluator, `TCROUND`, and ref rewriter.

use cc_ooxml::xlsx::{col_to_letters, letters_to_col};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum EvalValue {
    Empty,
    Number(f64),
    Text(String),
    Bool(bool),
    Array(Vec<f64>),
    Error(String),
}

impl EvalValue {
    pub fn display_string(&self, decimals: Option<u8>) -> String {
        match self {
            Self::Empty => String::new(),
            Self::Number(v) => format_number(*v, decimals),
            Self::Text(s) => s.clone(),
            Self::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
            Self::Array(vals) => vals
                .iter()
                .map(|&v| format_number(v, decimals))
                .collect::<Vec<_>>()
                .join(", "),
            Self::Error(e) => e.clone(),
        }
    }

    pub fn as_number(&self) -> Option<f64> {
        match self {
            Self::Number(v) => Some(*v),
            Self::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            _ => None,
        }
    }
}

pub fn format_number(v: f64, decimals: Option<u8>) -> String {
    let norm = if v == 0.0 { 0.0 } else { v };
    if let Some(d) = decimals {
        return format!("{norm:.prec$}", prec = d as usize);
    }
    if norm.is_finite() && (norm - norm.round()).abs() < 1e-10 && norm.abs() < 1e15 {
        format!("{}", norm.round() as i64)
    } else {
        let s = format!("{norm:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

pub use cc_core::math::tc_round_1d;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CellRef {
    row: usize,
    col: usize,
    abs_row: bool,
    abs_col: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    String(String),
    Ident(String),
    CellRef(CellRef),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    LParen,
    RParen,
    Comma,
    Colon,
}

fn parse_cell_ref(s: &str) -> Option<CellRef> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let abs_col = if bytes.get(i) == Some(&b'$') {
        i += 1;
        true
    } else {
        false
    };
    let col_start = i;
    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
        i += 1;
    }
    if i == col_start {
        return None;
    }
    let col = letters_to_col(&s[col_start..i])?;
    let abs_row = if bytes.get(i) == Some(&b'$') {
        i += 1;
        true
    } else {
        false
    };
    let row_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == row_start || i != bytes.len() {
        return None;
    }
    let row_1: usize = s[row_start..i].parse().ok()?;
    if row_1 == 0 {
        return None;
    }
    Some(CellRef {
        row: row_1 - 1,
        col,
        abs_row,
        abs_col,
    })
}

fn tokenize(formula: &str) -> Result<Vec<Token>, String> {
    let s = formula.strip_prefix('=').unwrap_or(formula);
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut tokens = Vec::new();
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        match ch {
            '+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            '-' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            '*' => {
                tokens.push(Token::Star);
                i += 1;
            }
            '/' => {
                tokens.push(Token::Slash);
                i += 1;
            }
            '^' => {
                tokens.push(Token::Caret);
                i += 1;
            }
            '(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            ')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            ',' => {
                tokens.push(Token::Comma);
                i += 1;
            }
            ':' => {
                tokens.push(Token::Colon);
                i += 1;
            }
            '"' => {
                i += 1;
                let mut lit = String::new();
                while i < chars.len() {
                    if chars[i] == '"' {
                        if chars.get(i + 1) == Some(&'"') {
                            lit.push('"');
                            i += 2;
                        } else {
                            i += 1;
                            break;
                        }
                    } else {
                        lit.push(chars[i]);
                        i += 1;
                    }
                }
                tokens.push(Token::String(lit));
            }
            c if c.is_ascii_digit() || c == '.' => {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_ascii_digit() || chars[i] == '.' || chars[i] == 'e' || chars[i] == 'E')
                {
                    if (chars[i] == 'e' || chars[i] == 'E')
                        && matches!(chars.get(i + 1), Some('+') | Some('-'))
                    {
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                let raw: String = chars[start..i].iter().collect();
                let n = raw
                    .parse::<f64>()
                    .map_err(|_| format!("#VALUE!"))?;
                tokens.push(Token::Number(n));
            }
            c if c.is_ascii_alphabetic() || c == '$' || c == '_' => {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_ascii_alphanumeric() || chars[i] == '$' || chars[i] == '_')
                {
                    i += 1;
                }
                let raw: String = chars[start..i].iter().collect();
                if let Some(cref) = parse_cell_ref(&raw) {
                    tokens.push(Token::CellRef(cref));
                } else {
                    tokens.push(Token::Ident(raw.to_ascii_uppercase()));
                }
            }
            _ => return Err("#VALUE!".into()),
        }
    }
    Ok(tokens)
}

#[derive(Debug, Clone)]
enum Expr {
    Number(f64),
    Text(String),
    Cell(CellRef),
    Range(CellRef, CellRef),
    Unary { op: char, rhs: Box<Expr> },
    Binary { op: char, lhs: Box<Expr>, rhs: Box<Expr> },
    Call { name: String, args: Vec<Expr> },
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Token> {
        let t = self.tokens.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    /// For every part inside of a part. Excel stops at 64 as well.
    fn deeper(&mut self, parse: fn(&mut Self) -> Result<Expr, String>) -> Result<Expr, String> {
        if self.depth == 64 {
            return Err("#VALUE!".into());
        }
        self.depth += 1;
        let part = parse(self);
        self.depth -= 1;
        part
    }

    fn parse_expr(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_term()?;
        while let Some(tok) = self.peek() {
            let op = match tok {
                Token::Plus => '+',
                Token::Minus => '-',
                _ => break,
            };
            self.next();
            let rhs = self.parse_term()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_term(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_power()?;
        while let Some(tok) = self.peek() {
            let op = match tok {
                Token::Star => '*',
                Token::Slash => '/',
                _ => break,
            };
            self.next();
            let rhs = self.parse_power()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_power(&mut self) -> Result<Expr, String> {
        let base = self.parse_unary()?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.next();
            // Right-associative: 2^3^2 == 2^(3^2)
            let exp = self.deeper(Self::parse_power)?;
            Ok(Expr::Binary {
                op: '^',
                lhs: Box::new(base),
                rhs: Box::new(exp),
            })
        } else {
            Ok(base)
        }
    }

    fn parse_unary(&mut self) -> Result<Expr, String> {
        match self.peek() {
            Some(Token::Plus) => {
                self.next();
                Ok(Expr::Unary {
                    op: '+',
                    rhs: Box::new(self.deeper(Self::parse_unary)?),
                })
            }
            Some(Token::Minus) => {
                self.next();
                Ok(Expr::Unary {
                    op: '-',
                    rhs: Box::new(self.deeper(Self::parse_unary)?),
                })
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        match self.next() {
            Some(Token::Number(n)) => Ok(Expr::Number(n)),
            Some(Token::String(s)) => Ok(Expr::Text(s)),
            Some(Token::LParen) => {
                let inner = self.deeper(Self::parse_expr)?;
                match self.next() {
                    Some(Token::RParen) => Ok(inner),
                    _ => Err("#VALUE!".into()),
                }
            }
            Some(Token::CellRef(c1)) => {
                if matches!(self.peek(), Some(Token::Colon)) {
                    self.next();
                    match self.next() {
                        Some(Token::CellRef(c2)) => Ok(Expr::Range(c1, c2)),
                        _ => Err("#REF!".into()),
                    }
                } else {
                    Ok(Expr::Cell(c1))
                }
            }
            Some(Token::Ident(name)) => {
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.next();
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(Token::RParen)) {
                        loop {
                            args.push(self.deeper(Self::parse_expr)?);
                            match self.peek() {
                                Some(Token::Comma) => {
                                    self.next();
                                }
                                Some(Token::RParen) => break,
                                _ => return Err("#VALUE!".into()),
                            }
                        }
                    }
                    self.next(); // consume ')'
                    Ok(Expr::Call { name, args })
                } else if name == "TRUE" {
                    Ok(Expr::Number(1.0))
                } else if name == "FALSE" {
                    Ok(Expr::Number(0.0))
                } else {
                    Err("#NAME?".into())
                }
            }
            _ => Err("#VALUE!".into()),
        }
    }
}

/// The cells that are being worked out, and how much all of them have cost. A sheet can come in the deck of a stranger,
/// made to keep PowerPoint busy or to overflow its stack.
#[derive(Default)]
pub struct Work {
    visiting: BTreeSet<(usize, usize)>,
    depth: usize,
    steps: usize,
    pub(crate) is_too_deep: bool,
}

impl Work {
    const MAX_DEPTH: usize = 1_000;
    const MAX_STEPS: usize = 20_000_000;

    /// False when the cell needs itself.
    pub fn begin(&mut self, cell: (usize, usize)) -> bool {
        self.visiting.insert(cell)
    }

    pub fn end(&mut self, cell: (usize, usize)) {
        self.visiting.remove(&cell);
    }

    fn pay(&mut self, value: EvalValue) -> EvalValue {
        self.steps += match &value {
            EvalValue::Array(list) => 1 + list.len(),
            EvalValue::Text(text) => 1 + text.len() / 64,
            _ => 1,
        };
        if self.steps > Self::MAX_STEPS { EvalValue::Error("#NUM!".into()) } else { value }
    }
}

pub fn evaluate_formula<F>(
    formula: &str,
    work: &mut Work,
    resolve_cell: &mut F,
) -> EvalValue
where
    F: FnMut(usize, usize, &mut Work) -> EvalValue,
{
    evaluate_formula_with(formula, work, resolve_cell, None)
}

pub(crate) fn evaluate_formula_with<F>(
    formula: &str,
    work: &mut Work,
    resolve_cell: &mut F,
    populated: Option<&std::collections::BTreeMap<(usize, usize), crate::CellInput>>,
) -> EvalValue
where
    F: FnMut(usize, usize, &mut Work) -> EvalValue,
{
    // The longest formula of Excel.
    if formula.len() > 8_192 {
        return EvalValue::Error("#VALUE!".into());
    }
    let tokens = match tokenize(formula) {
        Ok(t) => t,
        Err(e) => return EvalValue::Error(e),
    };
    let mut parser = Parser { tokens, pos: 0, depth: 0 };
    let expr = match parser.parse_expr() {
        Ok(e) => e,
        Err(err) => return EvalValue::Error(err),
    };
    if parser.pos != parser.tokens.len() {
        return EvalValue::Error("#VALUE!".into());
    }
    eval_expr(&expr, work, resolve_cell, populated)
}

fn collect_numeric_args<F>(
    args: &[Expr],
    work: &mut Work,
    resolve_cell: &mut F,
    populated: Option<&std::collections::BTreeMap<(usize, usize), crate::CellInput>>,
) -> Result<Vec<f64>, EvalValue>
where
    F: FnMut(usize, usize, &mut Work) -> EvalValue,
{
    let mut nums = Vec::new();
    for arg in args {
        match arg {
            Expr::Range(a, b) => {
                let r0 = a.row.min(b.row);
                let r1 = a.row.max(b.row);
                let c0 = a.col.min(b.col);
                let c1 = a.col.max(b.col);
                if r1 >= 1_048_576 || c1 >= 16_384 {
                    return Err(EvalValue::Error("#REF!".into()));
                }
                let mut visit = |r: usize, c: usize| -> Result<(), EvalValue> {
                    let v = resolve_cell(r, c, work);
                    let v = work.pay(v);
                    match v {
                        EvalValue::Error(e) => Err(EvalValue::Error(e)),
                        EvalValue::Number(n) => {
                            nums.push(n);
                            Ok(())
                        }
                        EvalValue::Array(arr) => {
                            nums.extend(arr);
                            Ok(())
                        }
                        EvalValue::Empty | EvalValue::Text(_) | EvalValue::Bool(_) => Ok(()),
                    }
                };
                if let Some(map) = populated {
                    for (&(r, c), _) in map.range((r0, c0)..=(r1, c1)) {
                        if c >= c0 && c <= c1 {
                            visit(r, c)?;
                        }
                    }
                } else {
                    for r in r0..=r1 {
                        for c in c0..=c1 {
                            visit(r, c)?;
                        }
                    }
                }
            }
            _ => {
                let v = eval_expr(arg, work, resolve_cell, populated);
                match v {
                    EvalValue::Error(e) => return Err(EvalValue::Error(e)),
                    EvalValue::Number(n) => nums.push(n),
                    EvalValue::Array(arr) => nums.extend(arr),
                    EvalValue::Bool(b) => nums.push(if b { 1.0 } else { 0.0 }),
                    EvalValue::Empty | EvalValue::Text(_) => {}
                }
            }
        }
    }
    Ok(nums)
}

fn eval_expr<F>(
    expr: &Expr,
    work: &mut Work,
    resolve_cell: &mut F,
    populated: Option<&std::collections::BTreeMap<(usize, usize), crate::CellInput>>,
) -> EvalValue
where
    F: FnMut(usize, usize, &mut Work) -> EvalValue,
{
    if work.depth == Work::MAX_DEPTH {
        work.is_too_deep = true;
        return EvalValue::Error("#NUM!".into());
    }
    work.depth += 1;
    let value = eval_part(expr, work, resolve_cell, populated);
    work.depth -= 1;
    value
}

fn eval_part<F>(
    expr: &Expr,
    work: &mut Work,
    resolve_cell: &mut F,
    populated: Option<&std::collections::BTreeMap<(usize, usize), crate::CellInput>>,
) -> EvalValue
where
    F: FnMut(usize, usize, &mut Work) -> EvalValue,
{
    match expr {
        Expr::Number(n) => EvalValue::Number(*n),
        Expr::Text(s) => EvalValue::Text(s.clone()),
        Expr::Cell(c) => {
            let v = resolve_cell(c.row, c.col, work);
            work.pay(v)
        }
        Expr::Range(_, _) => EvalValue::Error("#VALUE!".into()),
        Expr::Unary { op, rhs } => {
            let v = eval_expr(rhs, work, resolve_cell, populated);
            if let EvalValue::Error(_) = v {
                return v;
            }
            let n = match v {
                EvalValue::Number(n) => n,
                EvalValue::Empty => 0.0,
                EvalValue::Bool(b) => if b { 1.0 } else { 0.0 },
                _ => return EvalValue::Error("#VALUE!".into()),
            };
            EvalValue::Number(if *op == '-' { -n } else { n })
        }
        Expr::Binary { op, lhs, rhs } => {
            // `a+b+c+d` is `((a+b)+c)+d`. A loop takes a long sum without going deep.
            let mut steps = vec![(*op, rhs)];
            let mut first = lhs;
            while let Expr::Binary { op, lhs, rhs } = first.as_ref() {
                steps.push((*op, rhs));
                first = lhs;
            }
            let mut value = eval_expr(first, work, resolve_cell, populated);
            for (op, rhs) in steps.into_iter().rev() {
                if matches!(value, EvalValue::Error(_)) {
                    break;
                }
                value = binary(op, value, eval_expr(rhs, work, resolve_cell, populated));
            }
            value
        }
        Expr::Call { name, args } => match name.as_str() {
            "SUM" => match collect_numeric_args(args, work, resolve_cell, populated) {
                Ok(nums) => EvalValue::Number(nums.into_iter().sum()),
                Err(e) => e,
            },
            "AVERAGE" => match collect_numeric_args(args, work, resolve_cell, populated) {
                Ok(nums) if nums.is_empty() => EvalValue::Error("#DIV/0!".into()),
                Ok(nums) => {
                    let sum: f64 = nums.iter().sum();
                    EvalValue::Number(sum / nums.len() as f64)
                }
                Err(e) => e,
            },
            "MIN" => match collect_numeric_args(args, work, resolve_cell, populated) {
                Ok(nums) if nums.is_empty() => EvalValue::Number(0.0),
                Ok(nums) => EvalValue::Number(nums.into_iter().fold(f64::INFINITY, f64::min)),
                Err(e) => e,
            },
            "MAX" => match collect_numeric_args(args, work, resolve_cell, populated) {
                Ok(nums) if nums.is_empty() => EvalValue::Number(0.0),
                Ok(nums) => EvalValue::Number(nums.into_iter().fold(f64::NEG_INFINITY, f64::max)),
                Err(e) => e,
            },
            "COUNT" => match collect_numeric_args(args, work, resolve_cell, populated) {
                Ok(nums) => EvalValue::Number(nums.len() as f64),
                Err(e) => e,
            },
            "TCROUND" => {
                if args.is_empty() || args.len() > 2 {
                    return EvalValue::Error("#VALUE!".into());
                }
                let decimals = if args.len() == 2 {
                    match eval_expr(&args[1], work, resolve_cell, populated) {
                        EvalValue::Number(n) => n.trunc() as i32,
                        EvalValue::Error(e) => return EvalValue::Error(e),
                        _ => return EvalValue::Error("#VALUE!".into()),
                    }
                } else {
                    0
                };
                match collect_numeric_args(&args[..1], work, resolve_cell, populated) {
                    Ok(nums) => {
                        let rounded = tc_round_1d(&nums, decimals);
                        if rounded.len() == 1 {
                            EvalValue::Number(rounded[0])
                        } else {
                            EvalValue::Array(rounded)
                        }
                    }
                    Err(e) => e,
                }
            }
            _ => EvalValue::Error("#NAME?".into()),
        },
    }
}

fn binary(op: char, lv: EvalValue, rv: EvalValue) -> EvalValue {
    if let EvalValue::Error(_) = rv {
        return rv;
    }
    let a = match lv {
        EvalValue::Number(n) => n,
        EvalValue::Empty => 0.0,
        EvalValue::Bool(b) => if b { 1.0 } else { 0.0 },
        _ => return EvalValue::Error("#VALUE!".into()),
    };
    let b = match rv {
        EvalValue::Number(n) => n,
        EvalValue::Empty => 0.0,
        EvalValue::Bool(b) => if b { 1.0 } else { 0.0 },
        _ => return EvalValue::Error("#VALUE!".into()),
    };
    let res = match op {
        '+' => a + b,
        '-' => a - b,
        '*' => a * b,
        '/' => {
            if b == 0.0 {
                return EvalValue::Error("#DIV/0!".into());
            }
            a / b
        }
        '^' => a.powf(b),
        _ => return EvalValue::Error("#VALUE!".into()),
    };
    if res.is_finite() {
        EvalValue::Number(if res == 0.0 { 0.0 } else { res })
    } else {
        EvalValue::Error("#NUM!".into())
    }
}

/// `f` gets one reference, or both ends of a range.
fn rewrite_refs(formula: &str, mut f: impl FnMut(&mut [CellRef])) -> String {
    if !formula.starts_with('=') {
        return formula.to_string();
    }
    let chars: Vec<char> = formula.chars().collect();
    let word_end = |mut i: usize| {
        while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '$' || chars[i] == '_') {
            i += 1;
        }
        i
    };
    let skip_spaces = |mut i: usize| {
        while chars.get(i).is_some_and(|c| c.is_whitespace()) {
            i += 1;
        }
        i
    };
    let cell_at = |start: usize| {
        let end = word_end(start);
        let cref = parse_cell_ref(&chars[start..end].iter().collect::<String>()).filter(|_| chars.get(end) != Some(&'('))?;
        Some((cref, end))
    };
    let written = |c: CellRef| {
        let (col, row) = (if c.abs_col { "$" } else { "" }, if c.abs_row { "$" } else { "" });
        format!("{col}{}{row}{}", col_to_letters(c.col), c.row + 1)
    };
    let mut out = String::with_capacity(formula.len());
    let mut i = 0;
    let mut in_str = false;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            in_str = !in_str;
            out.push(ch);
            i += 1;
            continue;
        }
        if !in_str && (ch.is_ascii_alphabetic() || ch == '$') {
            let Some((first, end)) = cell_at(i) else {
                let end = word_end(i);
                out.extend(&chars[i..end]);
                i = end;
                continue;
            };
            let colon = skip_spaces(end);
            let second = skip_spaces(colon + 1);
            if let Some((last, after)) = (chars.get(colon) == Some(&':')).then(|| cell_at(second)).flatten() {
                let mut ends = [first, last];
                f(&mut ends);
                out.push_str(&written(ends[0]));
                out.extend(&chars[end..second]);
                out.push_str(&written(ends[1]));
                i = after;
            } else {
                let mut one = [first];
                f(&mut one);
                out.push_str(&written(one[0]));
                i = end;
            }
        } else {
            out.push(ch);
            i += 1;
        }
    }
    out
}

pub fn shift_formula_refs(formula: &str, row_at: Option<(usize, isize)>, col_at: Option<(usize, isize)>) -> String {
    rewrite_refs(formula, |refs| {
        for c in refs {
            if let Some((at, delta)) = row_at {
                if !c.abs_row && c.row >= at {
                    c.row = (c.row as isize + delta).max(0) as usize;
                }
            }
            if let Some((at, delta)) = col_at {
                if !c.abs_col && c.col >= at {
                    c.col = (c.col as isize + delta).max(0) as usize;
                }
            }
        }
    })
}

/// For rows, or columns, that changed places: `new_of[old]` is where one stands now, and what is past its end stays. A
/// reference follows its cell, also an absolute one. A range follows when its rows still lie together, and else stays.
pub fn reorder_formula_refs(formula: &str, is_cols: bool, new_of: &[usize]) -> String {
    rewrite_refs(formula, |refs| {
        let place = |c: &CellRef| if is_cols { c.col } else { c.row };
        let ends: Vec<usize> = refs.iter().map(place).collect();
        let (low, high) = (*ends.iter().min().expect("one or two"), *ends.iter().max().expect("one or two"));
        let moved = new_of.get(low..new_of.len().min(high.saturating_add(1))).unwrap_or_default();
        let stays = (high >= new_of.len()).then(|| [low.max(new_of.len()), high]).into_iter().flatten();
        let places = moved.iter().copied().chain(stays);
        let (first, last) = places.fold((usize::MAX, 0), |(a, b), at| (a.min(at), b.max(at)));
        if last - first != high - low {
            return;
        }
        for (c, old) in refs.iter_mut().zip(&ends) {
            let new = if *old == low { first } else { last };
            *(if is_cols { &mut c.col } else { &mut c.row }) = new;
        }
    })
}

pub fn transpose_formula_refs(formula: &str) -> String {
    rewrite_refs(formula, |refs| {
        for c in refs {
            *c = CellRef { row: c.col, col: c.row, abs_row: c.abs_col, abs_col: c.abs_row };
        }
    })
}
