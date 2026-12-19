//! Calculator logic: expression parser, evaluator, display formatting and
//! local history. GUI-free so the launcher can call `eval` directly.
//!
//! Percent semantics (documented in the F1 help and tests):
//! - `x%` on its own is `x / 100`.
//! - `a + b%` is `a + a * b / 100`; `a - b%` is `a - a * b / 100`.
//! - `a * b%` is `a * b / 100`; `a / b%` is `a / (b / 100)`.
//! - `a % b` (modulo) is not supported.

use std::fmt;
use std::path::{Path, PathBuf};

use ittai_core::tool::{
    LaunchTarget, QuickAction, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec,
};
use ittai_storage::Paths;
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

/// Maximum expression length in characters.
pub const MAX_INPUT_CHARS: usize = 4096;
/// Maximum parser nesting depth.
pub const MAX_DEPTH: usize = 96;
/// Maximum number of history entries kept.
pub const MAX_HISTORY: usize = 100;

/// Tool spec for Calculator.
pub fn spec() -> ToolSpec {
    ToolSpec {
        id: "calculator".into(),
        name: "Calculator".into(),
        short_description: "Scientific calculator with history".into(),
        long_description: "Keyboard-first calculator with decimal-safe display, percent, scientific functions, degrees or radians, constants, ans and local history. An optional button pad is available.".into(),
        category: ToolCategory::System,
        keywords: vec![
            "calculator".into(),
            "math".into(),
            "calculate".into(),
            "percent".into(),
            "scientific".into(),
        ],
        icon: "calculator".into(),
        launch: LaunchTarget {
            binary: "ittai-tools-essentials".into(),
            args: vec!["run".into(), "calculator".into()],
        },
        file_types: vec![],
        quick_actions: vec![QuickAction {
            id: "clear-history".into(),
            label: "Open with empty history".into(),
            arguments: vec!["--clear-history".into()],
        }],
        capabilities: ToolCapabilities::default(),
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

/// Angle unit for trigonometric functions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AngleMode {
    /// Degrees.
    #[default]
    Degrees,
    /// Radians.
    Radians,
}

impl AngleMode {
    /// Stable setting value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Degrees => "degrees",
            Self::Radians => "radians",
        }
    }

    /// Parse a setting value.
    pub fn parse_setting(value: &str) -> Self {
        match value {
            "radians" | "rad" => Self::Radians,
            _ => Self::Degrees,
        }
    }
}

/// Evaluation context.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EvalContext {
    /// Value of `ans`.
    pub ans: f64,
    /// Angle unit.
    pub angle: AngleMode,
}

impl Default for EvalContext {
    fn default() -> Self {
        Self {
            ans: 0.0,
            angle: AngleMode::Degrees,
        }
    }
}

/// Calculator error with the character position in the input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalcError {
    /// Readable message.
    pub message: String,
    /// Zero-based character position.
    pub position: usize,
}

impl CalcError {
    fn new(message: impl Into<String>, position: usize) -> Self {
        Self {
            message: message.into(),
            position,
        }
    }
}

impl fmt::Display for CalcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} at position {} (column {})",
            self.message,
            self.position,
            self.position + 1
        )
    }
}

impl std::error::Error for CalcError {}

/// Result of evaluating an expression.
#[derive(Debug, Clone, PartialEq)]
pub struct EvalResult {
    /// Numeric value.
    pub value: f64,
    /// Display string with clean decimal rounding.
    pub display: String,
}

/// Evaluate an expression with a context.
pub fn eval(input: &str, ctx: &EvalContext) -> Result<EvalResult, CalcError> {
    let chars: Vec<char> = input.chars().collect();
    if chars.len() > MAX_INPUT_CHARS {
        return Err(CalcError::new(
            format!("expression is longer than {MAX_INPUT_CHARS} characters"),
            MAX_INPUT_CHARS,
        ));
    }
    if input.trim().is_empty() {
        return Err(CalcError::new("expression is empty", 0));
    }
    let tokens = tokenize(&chars)?;
    let mut parser = Parser {
        tokens,
        index: 0,
        depth: 0,
    };
    let expr = parser.parse_expr()?;
    if parser.peek().kind != TokenKind::End {
        return Err(CalcError::new(
            format!("unexpected `{}`", parser.peek().describe()),
            parser.peek().pos,
        ));
    }
    let value = eval_expr(&expr, ctx)?;
    let value = match value {
        Value::Number(number) => number,
        Value::Percent(percent) => percent / 100.0,
    };
    if value.is_nan() {
        return Err(CalcError::new("result is not a number", 0));
    }
    if value.is_infinite() {
        return Err(CalcError::new("result is infinite", 0));
    }
    Ok(EvalResult {
        value,
        display: format_value(value),
    })
}

/// Evaluate with the default context (degrees, `ans = 0`). For launcher use.
pub fn eval_default(input: &str) -> Result<EvalResult, CalcError> {
    eval(input, &EvalContext::default())
}

/// Format a number for display: up to 10 decimal places, trailing zeros
/// removed, scientific notation for very large or very small values.
pub fn format_value(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let abs = value.abs();
    if abs >= 1e12 || abs < 1e-9 {
        let raw = format!("{value:.10e}");
        let Some((mantissa, exponent)) = raw.split_once('e') else {
            return raw;
        };
        let mantissa = trim_decimal(mantissa);
        let exponent_value: i32 = exponent.parse().unwrap_or(0);
        return format!("{mantissa}e{exponent_value}");
    }
    trim_decimal(&format!("{value:.10}"))
}

fn trim_decimal(text: &str) -> String {
    if !text.contains('.') {
        return text.to_string();
    }
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" || trimmed.is_empty() {
        "0".into()
    } else {
        trimmed.to_string()
    }
}

#[derive(Debug, Clone, PartialEq)]
enum TokenKind {
    Number(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Percent,
    Bang,
    LParen,
    RParen,
    Comma,
    End,
}

#[derive(Debug, Clone, PartialEq)]
struct Token {
    kind: TokenKind,
    pos: usize,
}

impl Token {
    fn describe(&self) -> String {
        match &self.kind {
            TokenKind::Number(number) => format!("{number}"),
            TokenKind::Ident(name) => name.clone(),
            TokenKind::Plus => "+".into(),
            TokenKind::Minus => "-".into(),
            TokenKind::Star => "*".into(),
            TokenKind::Slash => "/".into(),
            TokenKind::Caret => "^".into(),
            TokenKind::Percent => "%".into(),
            TokenKind::Bang => "!".into(),
            TokenKind::LParen => "(".into(),
            TokenKind::RParen => ")".into(),
            TokenKind::Comma => ",".into(),
            TokenKind::End => "end of expression".into(),
        }
    }
}

fn tokenize(chars: &[char]) -> Result<Vec<Token>, CalcError> {
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if ch.is_whitespace() {
            index += 1;
            continue;
        }
        let start = index;
        match ch {
            '+' => {
                tokens.push(Token {
                    kind: TokenKind::Plus,
                    pos: start,
                });
                index += 1;
            }
            '-' | '\u{2212}' => {
                tokens.push(Token {
                    kind: TokenKind::Minus,
                    pos: start,
                });
                index += 1;
            }
            '*' | '\u{00d7}' | '\u{00b7}' => {
                tokens.push(Token {
                    kind: TokenKind::Star,
                    pos: start,
                });
                index += 1;
            }
            '/' | '\u{00f7}' => {
                tokens.push(Token {
                    kind: TokenKind::Slash,
                    pos: start,
                });
                index += 1;
            }
            '^' => {
                tokens.push(Token {
                    kind: TokenKind::Caret,
                    pos: start,
                });
                index += 1;
            }
            '%' => {
                tokens.push(Token {
                    kind: TokenKind::Percent,
                    pos: start,
                });
                index += 1;
            }
            '!' => {
                tokens.push(Token {
                    kind: TokenKind::Bang,
                    pos: start,
                });
                index += 1;
            }
            '(' => {
                tokens.push(Token {
                    kind: TokenKind::LParen,
                    pos: start,
                });
                index += 1;
            }
            ')' => {
                tokens.push(Token {
                    kind: TokenKind::RParen,
                    pos: start,
                });
                index += 1;
            }
            ',' => {
                tokens.push(Token {
                    kind: TokenKind::Comma,
                    pos: start,
                });
                index += 1;
            }
            _ if ch.is_ascii_digit() || ch == '.' => {
                let mut end = index;
                let mut seen_dot = false;
                while end < chars.len() {
                    let c = chars[end];
                    if c.is_ascii_digit() {
                        end += 1;
                    } else if c == '.' && !seen_dot {
                        seen_dot = true;
                        end += 1;
                    } else {
                        break;
                    }
                }
                // Scientific notation: 1e-3, 2.5E+10.
                if end < chars.len() && (chars[end] == 'e' || chars[end] == 'E') {
                    let mut exp_end = end + 1;
                    if exp_end < chars.len() && (chars[exp_end] == '+' || chars[exp_end] == '-') {
                        exp_end += 1;
                    }
                    let digits_start = exp_end;
                    while exp_end < chars.len() && chars[exp_end].is_ascii_digit() {
                        exp_end += 1;
                    }
                    if exp_end > digits_start {
                        end = exp_end;
                    }
                }
                let text: String = chars[start..end].iter().collect();
                let number: f64 = text
                    .parse()
                    .map_err(|_| CalcError::new(format!("invalid number `{text}`"), start))?;
                tokens.push(Token {
                    kind: TokenKind::Number(number),
                    pos: start,
                });
                index = end;
            }
            _ if ch.is_alphabetic() || ch == '_' => {
                let mut end = index;
                while end < chars.len() && (chars[end].is_alphanumeric() || chars[end] == '_') {
                    end += 1;
                }
                let name: String = chars[start..end].iter().collect();
                tokens.push(Token {
                    kind: TokenKind::Ident(name),
                    pos: start,
                });
                index = end;
            }
            other => {
                return Err(CalcError::new(
                    format!("unexpected character `{other}`"),
                    start,
                ));
            }
        }
    }
    tokens.push(Token {
        kind: TokenKind::End,
        pos: chars.len(),
    });
    Ok(tokens)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum UnaryOp {
    Neg,
    Plus,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
}

#[derive(Debug, Clone)]
enum Expr {
    Number(f64),
    Constant(f64),
    Ans,
    Percent(Box<Expr>),
    Factorial(Box<Expr>, usize),
    Unary(UnaryOp, Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>, usize),
    Call(String, Vec<Expr>, usize),
}

struct Parser {
    tokens: Vec<Token>,
    index: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.index]
    }

    fn next(&mut self) -> Token {
        let token = self.tokens[self.index].clone();
        if self.index + 1 < self.tokens.len() {
            self.index += 1;
        }
        token
    }

    fn parse_expr(&mut self) -> Result<Expr, CalcError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(CalcError::new(
                "expression is nested too deeply",
                self.peek().pos,
            ));
        }
        let mut left = self.parse_term()?;
        loop {
            match self.peek().kind {
                TokenKind::Plus => {
                    let token = self.next();
                    let right = self.parse_term()?;
                    left = Expr::Binary(BinaryOp::Add, Box::new(left), Box::new(right), token.pos);
                }
                TokenKind::Minus => {
                    let token = self.next();
                    let right = self.parse_term()?;
                    left = Expr::Binary(BinaryOp::Sub, Box::new(left), Box::new(right), token.pos);
                }
                _ => break,
            }
        }
        self.depth -= 1;
        Ok(left)
    }

    fn parse_term(&mut self) -> Result<Expr, CalcError> {
        let mut left = self.parse_unary()?;
        loop {
            match self.peek().kind {
                TokenKind::Star => {
                    let token = self.next();
                    let right = self.parse_unary()?;
                    left = Expr::Binary(BinaryOp::Mul, Box::new(left), Box::new(right), token.pos);
                }
                TokenKind::Slash => {
                    let token = self.next();
                    let right = self.parse_unary()?;
                    left = Expr::Binary(BinaryOp::Div, Box::new(left), Box::new(right), token.pos);
                }
                _ => break,
            }
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, CalcError> {
        match self.peek().kind {
            TokenKind::Minus => {
                let token = self.next();
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    return Err(CalcError::new("expression is nested too deeply", token.pos));
                }
                let inner = self.parse_unary()?;
                self.depth -= 1;
                let _ = token.pos;
                Ok(Expr::Unary(UnaryOp::Neg, Box::new(inner)))
            }
            TokenKind::Plus => {
                let token = self.next();
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    return Err(CalcError::new("expression is nested too deeply", token.pos));
                }
                let inner = self.parse_unary()?;
                self.depth -= 1;
                let _ = token.pos;
                Ok(Expr::Unary(UnaryOp::Plus, Box::new(inner)))
            }
            _ => self.parse_power(),
        }
    }

    fn parse_power(&mut self) -> Result<Expr, CalcError> {
        let base = self.parse_postfix()?;
        if self.peek().kind == TokenKind::Caret {
            let token = self.next();
            let exponent = self.parse_unary()?;
            Ok(Expr::Binary(
                BinaryOp::Pow,
                Box::new(base),
                Box::new(exponent),
                token.pos,
            ))
        } else {
            Ok(base)
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, CalcError> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.peek().kind {
                TokenKind::Percent => {
                    let token = self.next();
                    let _ = token.pos;
                    expr = Expr::Percent(Box::new(expr));
                }
                TokenKind::Bang => {
                    let token = self.next();
                    expr = Expr::Factorial(Box::new(expr), token.pos);
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, CalcError> {
        let token = self.next();
        match token.kind {
            TokenKind::Number(number) => Ok(Expr::Number(number)),
            TokenKind::Ident(name) => {
                if self.peek().kind == TokenKind::LParen {
                    if self.depth + 1 > MAX_DEPTH {
                        return Err(CalcError::new("expression is nested too deeply", token.pos));
                    }
                    self.next();
                    self.depth += 1;
                    let mut args = Vec::new();
                    if self.peek().kind != TokenKind::RParen {
                        loop {
                            args.push(self.parse_expr()?);
                            if self.peek().kind == TokenKind::Comma {
                                self.next();
                            } else {
                                break;
                            }
                        }
                    }
                    self.depth -= 1;
                    if self.peek().kind != TokenKind::RParen {
                        return Err(CalcError::new(
                            format!("expected `)` to close `{name}(`"),
                            self.peek().pos,
                        ));
                    }
                    self.next();
                    Ok(Expr::Call(name, args, token.pos))
                } else {
                    let lower = name.to_ascii_lowercase();
                    match lower.as_str() {
                        "pi" | "\u{3c0}" => Ok(Expr::Constant(std::f64::consts::PI)),
                        "e" => Ok(Expr::Constant(std::f64::consts::E)),
                        "tau" | "\u{3c4}" => Ok(Expr::Constant(std::f64::consts::TAU)),
                        "phi" => Ok(Expr::Constant(1.618_033_988_749_895)),
                        "ans" => Ok(Expr::Ans),
                        _ => Err(CalcError::new(format!("unknown name `{name}`"), token.pos)),
                    }
                }
            }
            TokenKind::LParen => {
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    return Err(CalcError::new("expression is nested too deeply", token.pos));
                }
                let inner = self.parse_expr()?;
                self.depth -= 1;
                if self.peek().kind != TokenKind::RParen {
                    return Err(CalcError::new("expected `)` to close `(`", self.peek().pos));
                }
                self.next();
                Ok(inner)
            }
            TokenKind::End => Err(CalcError::new("expression is incomplete", token.pos)),
            other => Err(CalcError::new(
                format!("expected a number or value, found `{}`", token_desc(&other)),
                token.pos,
            )),
        }
    }
}

fn token_desc(kind: &TokenKind) -> String {
    Token {
        kind: kind.clone(),
        pos: 0,
    }
    .describe()
}

#[derive(Debug, Clone, Copy)]
enum Value {
    Number(f64),
    Percent(f64),
}

impl Value {
    fn number(self) -> f64 {
        match self {
            Self::Number(value) => value,
            Self::Percent(percent) => percent / 100.0,
        }
    }
}

fn eval_expr(expr: &Expr, ctx: &EvalContext) -> Result<Value, CalcError> {
    match expr {
        Expr::Number(number) => Ok(Value::Number(*number)),
        Expr::Constant(value) => Ok(Value::Number(*value)),
        Expr::Ans => Ok(Value::Number(ctx.ans)),
        Expr::Percent(inner) => {
            let value = eval_expr(inner, ctx)?;
            match value {
                Value::Number(number) => Ok(Value::Percent(number)),
                Value::Percent(percent) => Ok(Value::Percent(percent / 100.0)),
            }
        }
        Expr::Factorial(inner, pos) => {
            let value = eval_expr(inner, ctx)?.number();
            if value < 0.0 || value.fract() != 0.0 || value > 170.0 {
                return Err(CalcError::new(
                    "factorial needs a whole number from 0 to 170",
                    *pos,
                ));
            }
            let mut result = 1.0_f64;
            let n = value as u32;
            for i in 2..=n {
                result *= f64::from(i);
            }
            Ok(Value::Number(result))
        }
        Expr::Unary(op, inner) => {
            let value = eval_expr(inner, ctx)?;
            match (op, value) {
                (UnaryOp::Neg, Value::Number(number)) => Ok(Value::Number(-number)),
                (UnaryOp::Neg, Value::Percent(percent)) => Ok(Value::Percent(-percent)),
                (UnaryOp::Plus, value) => Ok(value),
            }
        }
        Expr::Binary(op, left, right, pos) => {
            let left = eval_expr(left, ctx)?;
            let right = eval_expr(right, ctx)?;
            match op {
                BinaryOp::Add | BinaryOp::Sub => {
                    let base = left.number();
                    let result = if let Value::Percent(percent) = right {
                        let delta = base * percent / 100.0;
                        if *op == BinaryOp::Add {
                            base + delta
                        } else {
                            base - delta
                        }
                    } else if *op == BinaryOp::Add {
                        base + right.number()
                    } else {
                        base - right.number()
                    };
                    Ok(Value::Number(result))
                }
                BinaryOp::Mul => Ok(Value::Number(left.number() * right.number())),
                BinaryOp::Div => {
                    let divisor = right.number();
                    if divisor == 0.0 {
                        return Err(CalcError::new("division by zero", *pos));
                    }
                    Ok(Value::Number(left.number() / divisor))
                }
                BinaryOp::Pow => {
                    let base = left.number();
                    let exponent = right.number();
                    let result = base.powf(exponent);
                    if result.is_nan() {
                        return Err(CalcError::new(
                            "a negative number cannot be raised to a fractional power",
                            *pos,
                        ));
                    }
                    Ok(Value::Number(result))
                }
            }
        }
        Expr::Call(name, args, pos) => {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(eval_expr(arg, ctx)?.number());
            }
            call_function(name, &values, ctx.angle, *pos).map(Value::Number)
        }
    }
}

fn call_function(name: &str, args: &[f64], angle: AngleMode, pos: usize) -> Result<f64, CalcError> {
    let lower = name.to_ascii_lowercase();
    let expect = |count: usize| -> Result<(), CalcError> {
        if args.len() == count {
            Ok(())
        } else {
            Err(CalcError::new(
                format!("`{name}` takes {count} argument(s), got {}", args.len()),
                pos,
            ))
        }
    };
    let to_radians = |value: f64| match angle {
        AngleMode::Degrees => value.to_radians(),
        AngleMode::Radians => value,
    };
    let from_radians = |value: f64| match angle {
        AngleMode::Degrees => value.to_degrees(),
        AngleMode::Radians => value,
    };
    match lower.as_str() {
        "sin" => {
            expect(1)?;
            Ok(to_radians(args[0]).sin())
        }
        "cos" => {
            expect(1)?;
            Ok(to_radians(args[0]).cos())
        }
        "tan" => {
            expect(1)?;
            Ok(to_radians(args[0]).tan())
        }
        "asin" | "arcsin" => {
            expect(1)?;
            if !(-1.0..=1.0).contains(&args[0]) {
                return Err(CalcError::new("asin needs a value from -1 to 1", pos));
            }
            Ok(from_radians(args[0].asin()))
        }
        "acos" | "arccos" => {
            expect(1)?;
            if !(-1.0..=1.0).contains(&args[0]) {
                return Err(CalcError::new("acos needs a value from -1 to 1", pos));
            }
            Ok(from_radians(args[0].acos()))
        }
        "atan" | "arctan" => {
            expect(1)?;
            Ok(from_radians(args[0].atan()))
        }
        "atan2" => {
            expect(2)?;
            Ok(from_radians(args[0].atan2(args[1])))
        }
        "sinh" => {
            expect(1)?;
            Ok(args[0].sinh())
        }
        "cosh" => {
            expect(1)?;
            Ok(args[0].cosh())
        }
        "tanh" => {
            expect(1)?;
            Ok(args[0].tanh())
        }
        "ln" => {
            expect(1)?;
            if args[0] <= 0.0 {
                return Err(CalcError::new("ln needs a positive number", pos));
            }
            Ok(args[0].ln())
        }
        "log" | "log10" => {
            expect(1)?;
            if args[0] <= 0.0 {
                return Err(CalcError::new("log needs a positive number", pos));
            }
            Ok(args[0].log10())
        }
        "log2" => {
            expect(1)?;
            if args[0] <= 0.0 {
                return Err(CalcError::new("log2 needs a positive number", pos));
            }
            Ok(args[0].log2())
        }
        "sqrt" => {
            expect(1)?;
            if args[0] < 0.0 {
                return Err(CalcError::new(
                    "square root needs a number that is not negative",
                    pos,
                ));
            }
            Ok(args[0].sqrt())
        }
        "cbrt" => {
            expect(1)?;
            Ok(args[0].cbrt())
        }
        "abs" => {
            expect(1)?;
            Ok(args[0].abs())
        }
        "exp" => {
            expect(1)?;
            Ok(args[0].exp())
        }
        "floor" => {
            expect(1)?;
            Ok(args[0].floor())
        }
        "ceil" => {
            expect(1)?;
            Ok(args[0].ceil())
        }
        "round" => {
            expect(1)?;
            Ok(args[0].round())
        }
        "min" => {
            expect(2)?;
            Ok(args[0].min(args[1]))
        }
        "max" => {
            expect(2)?;
            Ok(args[0].max(args[1]))
        }
        "pow" => {
            expect(2)?;
            let result = args[0].powf(args[1]);
            if result.is_nan() {
                return Err(CalcError::new("invalid power", pos));
            }
            Ok(result)
        }
        _ => Err(CalcError::new(format!("unknown function `{name}`"), pos)),
    }
}

/// One entry in the local history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    /// Input expression.
    pub input: String,
    /// Displayed result.
    pub result: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HistoryFile {
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default)]
    entries: Vec<HistoryEntry>,
}

fn default_true() -> bool {
    true
}

impl Default for HistoryFile {
    fn default() -> Self {
        Self {
            enabled: true,
            entries: Vec::new(),
        }
    }
}

/// Local calculator history kept in a JSON file. It can be disabled and
/// cleared; disabled history does not record new entries.
#[derive(Debug, Clone)]
pub struct CalcHistory {
    path: PathBuf,
    file: HistoryFile,
}

impl CalcHistory {
    /// Default history file under the XDG data directory.
    pub fn default_path() -> PathBuf {
        match Paths::from_env() {
            Ok(paths) => paths.data_dir.join("calculator-history.json"),
            Err(_) => std::env::temp_dir().join("ittai-calculator-history.json"),
        }
    }

    /// Load history from the default path.
    pub fn load() -> Self {
        Self::at(Self::default_path())
    }

    /// Load history from an explicit path. Missing or invalid files are empty.
    pub fn at(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let file = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<HistoryFile>(&text).ok())
            .unwrap_or_default();
        Self { path, file }
    }

    /// Path of the history file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether new entries are recorded.
    pub fn enabled(&self) -> bool {
        self.file.enabled
    }

    /// Enable or disable recording and save.
    pub fn set_enabled(&mut self, enabled: bool) -> Result<(), String> {
        self.file.enabled = enabled;
        self.save()
    }

    /// Entries, newest last.
    pub fn entries(&self) -> &[HistoryEntry] {
        &self.file.entries
    }

    /// Record one entry when history is enabled. The newest entry is last and
    /// the list is capped at [`MAX_HISTORY`].
    pub fn record(&mut self, input: &str, result: &str) -> Result<(), String> {
        if !self.file.enabled {
            return Ok(());
        }
        let entry = HistoryEntry {
            input: input.trim().to_string(),
            result: result.to_string(),
        };
        if self.file.entries.last() == Some(&entry) {
            return Ok(());
        }
        self.file.entries.push(entry);
        if self.file.entries.len() > MAX_HISTORY {
            let excess = self.file.entries.len() - MAX_HISTORY;
            self.file.entries.drain(0..excess);
        }
        self.save()
    }

    /// Remove all history entries and save.
    pub fn clear(&mut self) -> Result<(), String> {
        self.file.entries.clear();
        self.save()
    }

    fn save(&self) -> Result<(), String> {
        let parent = self.path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        let text = serde_json::to_string_pretty(&self.file)
            .map_err(|error| format!("cannot serialize history: {error}"))?;
        let temp = self
            .path
            .with_extension(format!("json.tmp-{}", std::process::id()));
        let write = (|| -> std::io::Result<()> {
            use std::io::Write;
            let mut file = std::fs::File::create(&temp)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            Ok(())
        })();
        if let Err(error) = write {
            let _ = std::fs::remove_file(&temp);
            return Err(format!("cannot write {}: {error}", temp.display()));
        }
        if let Err(error) = std::fs::rename(&temp, &self.path) {
            let _ = std::fs::remove_file(&temp);
            return Err(format!("cannot replace {}: {error}", self.path.display()));
        }
        Ok(())
    }
}

/// Run the headless `--json` mode. Reads the expression from stdin and optional
/// flags `--degrees`, `--radians` and `--ans=<number>`.
pub fn run_headless(stdin: &str, flags: &[String]) -> Result<JsonValue, String> {
    let mut angle = AngleMode::Degrees;
    let mut ans = 0.0_f64;
    for flag in flags {
        if flag == "--degrees" {
            angle = AngleMode::Degrees;
        } else if flag == "--radians" {
            angle = AngleMode::Radians;
        } else if let Some(value) = flag.strip_prefix("--ans=") {
            ans = value
                .parse()
                .map_err(|_| format!("invalid --ans value `{value}`"))?;
        }
    }
    let input = stdin.trim();
    let context = EvalContext { ans, angle };
    match eval(input, &context) {
        Ok(result) => Ok(json!({
            "tool": "calculator",
            "input": input,
            "value": result.value,
            "result": result.display,
            "angle": angle.as_str(),
        })),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calc(input: &str) -> String {
        eval_default(input).unwrap().display
    }

    #[test]
    fn spec_is_valid() {
        let spec = spec();
        spec.validate().unwrap();
        assert_eq!(spec.id, "calculator");
        assert_eq!(spec.launch.binary, "ittai-tools-essentials");
        assert_eq!(spec.quick_actions.len(), 1);
    }

    #[test]
    fn decimal_display_avoids_float_noise() {
        assert_eq!(calc("0.1 + 0.2"), "0.3");
        assert_eq!(calc("1.1 * 3"), "3.3");
        assert_eq!(calc("4 / 2"), "2");
        assert_eq!(calc("1 / 3"), "0.3333333333");
        assert_eq!(calc("2 ^ 10"), "1024");
        assert_eq!(calc("-2^2"), "-4");
        assert_eq!(calc("(1 + 2) * 3"), "9");
    }

    #[test]
    fn percent_semantics_are_documented_behavior() {
        assert_eq!(calc("200 + 10%"), "220");
        assert_eq!(calc("200 - 10%"), "180");
        assert_eq!(calc("200 * 10%"), "20");
        assert_eq!(calc("200 / 10%"), "2000");
        assert_eq!(calc("50%"), "0.5");
    }

    #[test]
    fn scientific_functions_and_angle_modes() {
        assert_eq!(calc("sin(30)"), "0.5");
        assert_eq!(calc("cos(0)"), "1");
        assert_eq!(calc("asin(1)"), "90");
        assert_eq!(calc("sqrt(16)"), "4");
        assert_eq!(calc("log(1000)"), "3");
        assert_eq!(calc("ln(e)"), "1");
        assert_eq!(calc("max(3, 7)"), "7");
        assert_eq!(calc("5!"), "120");
        assert_eq!(calc("pi"), "3.1415926536");
        let radians = EvalContext {
            ans: 0.0,
            angle: AngleMode::Radians,
        };
        assert_eq!(eval("sin(pi / 2)", &radians).unwrap().display, "1");
        assert_eq!(
            eval(
                "ans + 1",
                &EvalContext {
                    ans: 4.0,
                    ..Default::default()
                }
            )
            .unwrap()
            .display,
            "5"
        );
    }

    #[test]
    fn parse_errors_include_position() {
        let error = eval_default("1 + * 2").unwrap_err();
        assert!(error.message.contains("expected a number"), "{error}");
        assert_eq!(error.position, 4);
        assert!(error.to_string().contains("position 4 (column 5)"));

        let error = eval_default("(1 + 2").unwrap_err();
        assert!(error.message.contains("expected `)`"), "{error}");
        assert_eq!(error.position, 6);

        let error = eval_default("1 / 0").unwrap_err();
        assert_eq!(error.message, "division by zero");
        assert_eq!(error.position, 2);

        let error = eval_default("foo(2)").unwrap_err();
        assert!(error.message.contains("unknown function"), "{error}");
        assert_eq!(error.position, 0);

        assert!(eval_default("").is_err());
        assert!(eval_default("@").is_err());
    }

    #[test]
    fn deeply_nested_and_oversized_input_errors_not_panics() {
        let deep = "(".repeat(500) + "1" + &")".repeat(500);
        let error = eval_default(&deep).unwrap_err();
        assert!(error.message.contains("nested too deeply"));
        let long = "1+".repeat(MAX_INPUT_CHARS);
        assert!(eval_default(&long).is_err());
    }

    #[test]
    fn randomized_inputs_never_panic() {
        let alphabet: Vec<char> = "0123456789+-*/^%!(),. abcdefghijklmnopqrstuvwxyz_π√\t\n\"'\\"
            .chars()
            .collect();
        let mut state = 0x1234_5678_9abc_def0_u64;
        let mut next = || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 33) as usize
        };
        for _ in 0..20_000 {
            let len = next() % 40;
            let mut input = String::new();
            for _ in 0..len {
                input.push(alphabet[next() % alphabet.len()]);
            }
            let _ = eval_default(&input);
        }
        // Raw bytes that are not valid UTF-8 never reach the parser, but any
        // Unicode scalar must still be safe.
        for ch in '\u{0}'..='\u{ff}' {
            let _ = eval_default(&format!("1 + {ch} 2"));
        }
    }

    #[test]
    fn history_records_disables_and_clears() {
        let path = std::env::temp_dir().join(format!(
            "ittai-calculator-history-test-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let mut history = CalcHistory::at(&path);
        assert!(history.enabled());
        history.record("0.1 + 0.2", "0.3").unwrap();
        history.record("2 + 2", "4").unwrap();
        assert_eq!(history.entries().len(), 2);
        let reloaded = CalcHistory::at(&path);
        assert_eq!(reloaded.entries()[1].result, "4");

        history.set_enabled(false).unwrap();
        history.record("3 + 3", "6").unwrap();
        assert_eq!(history.entries().len(), 2);
        assert!(!CalcHistory::at(&path).enabled());

        history.clear().unwrap();
        assert!(history.entries().is_empty());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn headless_output_is_json() {
        let value = run_headless("200 + 10%", &[]).unwrap();
        assert_eq!(value["tool"], "calculator");
        assert_eq!(value["result"], "220");
        let value = run_headless("sin(pi / 2)", &["--radians".into()]).unwrap();
        assert_eq!(value["result"], "1");
        assert!(run_headless("1 +", &[]).is_err());
    }
}
