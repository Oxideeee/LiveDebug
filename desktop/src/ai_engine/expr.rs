//! Bounded precedence-climbing parser. Only scalar operations and x[index] exist.
use serde_json::Value;
use std::f64::consts::{E, PI};

pub(crate) enum Expr {
    Number(f64),
    Time,
    Input(usize),
    Index(Box<Expr>),
    Unary(String, Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
    Compare(Box<Expr>, Vec<(String, Expr)>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}
fn finite(v: f64) -> Result<f64, String> {
    v.is_finite()
        .then_some(v)
        .ok_or_else(|| "expression produced NaN/Inf".into())
}
fn function(name: &str, a: &[f64]) -> Result<f64, String> {
    let v = match (name, a) {
        ("abs", [x]) => x.abs(),
        ("sin", [x]) => x.sin(),
        ("cos", [x]) => x.cos(),
        ("tan", [x]) => x.tan(),
        ("asin", [x]) => x.asin(),
        ("acos", [x]) => x.acos(),
        ("atan", [x]) => x.atan(),
        ("atan2", [y, x]) => y.atan2(*x),
        ("sinh", [x]) => x.sinh(),
        ("cosh", [x]) => x.cosh(),
        ("tanh", [x]) => x.tanh(),
        ("exp", [x]) => x.exp(),
        ("log", [x]) => x.ln(),
        ("log", [x, b]) if *b > 0. => x.log(*b),
        ("log10", [x]) => x.log10(),
        ("sqrt", [x]) => x.sqrt(),
        ("floor", [x]) => x.floor(),
        ("ceil", [x]) => x.ceil(),
        ("sign", [x]) => {
            if *x == 0. {
                0.
            } else {
                x.signum()
            }
        }
        ("clip" | "clamp", [v, l, h]) => v.min(*h).max(*l),
        ("min", [_, _, ..]) => a.iter().copied().fold(f64::INFINITY, f64::min),
        ("max", [_, _, ..]) => a.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        _ => return Err(format!("unknown function or invalid arguments: {name}")),
    };
    Ok(v)
}
impl Expr {
    pub(crate) fn eval(&self, t: f64, x: &[f64]) -> Result<f64, String> {
        let ev = |e: &Expr| e.eval(t, x);
        let input = |i: usize| x.get(i).copied().ok_or("input index out of bounds");
        finite(match self {
            Self::Number(n) => *n,
            Self::Time => t,
            Self::Input(i) => input(*i)?,
            Self::Index(e) => {
                let i = ev(e)?.round_ties_even();
                let i = if i < 0. { x.len() as f64 + i } else { i };
                if i < 0. {
                    return Err("input index out of bounds".into());
                }
                input(i as usize)?
            }
            Self::Unary(op, e) => match op.as_str() {
                "-" => -ev(e)?,
                "not" => f64::from(ev(e)? == 0.),
                _ => ev(e)?,
            },
            Self::If(cond, a, b) => ev(if ev(cond)? != 0. { a } else { b })?,
            Self::Call(name, args) => match args.as_slice() {
                [a] => function(name, &[ev(a)?])?,
                [a, b] => function(name, &[ev(a)?, ev(b)?])?,
                [a, b, c] => function(name, &[ev(a)?, ev(b)?, ev(c)?])?,
                _ => function(name, &args.iter().map(ev).collect::<Result<Vec<_>, _>>()?)?,
            },
            Self::Compare(first, rest) => {
                let mut a = ev(first)?;
                for (op, e) in rest {
                    let b = ev(e)?;
                    if !match op.as_str() {
                        "==" => a == b,
                        "!=" => a != b,
                        "<" => a < b,
                        ">" => a > b,
                        "<=" => a <= b,
                        _ => a >= b,
                    } {
                        return Ok(0.);
                    }
                    a = b;
                }
                1.
            }
            Self::Binary(op, left, right) => {
                let a = ev(left)?;
                match op.as_str() {
                    "and" => f64::from(a != 0. && ev(right)? != 0.),
                    "or" => f64::from(a != 0. || ev(right)? != 0.),
                    op => {
                        let b = ev(right)?;
                        match op {
                            "+" => a + b,
                            "-" => a - b,
                            "*" => a * b,
                            "**" => a.powf(b),
                            "/" | "//" | "%" if b == 0. => return Err("division by zero".into()),
                            "/" => a / b,
                            // Python divmod adjusts the remainder to the divisor's sign.
                            "//" | "%" => {
                                let r = a % b;
                                let adjust = r != 0. && (r < 0.) != (b < 0.);
                                if op == "%" {
                                    if adjust {
                                        r + b
                                    } else {
                                        r
                                    }
                                } else {
                                    ((a - r) / b).round() - f64::from(adjust)
                                }
                            }
                            _ => unreachable!(),
                        }
                    }
                }
            }
        })
    }
}

struct Parser<'a> {
    tokens: &'a [&'a str],
    inputs: &'a [String],
    analysis: bool,
}
fn tokenize(mut s: &str) -> Result<Vec<&str>, String> {
    if !s.is_ascii() || s.len() > 4096 {
        return Err("expression must be ASCII and <=4096 bytes".into());
    }
    let mut out = vec![];
    while !s.trim_start().is_empty() {
        s = s.trim_start();
        if out.len() >= 128 {
            return Err("too many expression tokens".into());
        }
        let bytes = s.as_bytes();
        let mut n = 1;
        match bytes[0] {
            b'0'..=b'9' | b'.' => {
                n = 0;
                while bytes.get(n).is_some_and(u8::is_ascii_digit) {
                    n += 1
                }
                if bytes.get(n) == Some(&b'.') {
                    n += 1;
                    while bytes.get(n).is_some_and(u8::is_ascii_digit) {
                        n += 1
                    }
                }
                if matches!(bytes.get(n), Some(b'e' | b'E')) {
                    n += 1;
                    if matches!(bytes.get(n), Some(b'+' | b'-')) {
                        n += 1
                    }
                    while bytes.get(n).is_some_and(u8::is_ascii_digit) {
                        n += 1
                    }
                }
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                while bytes
                    .get(n)
                    .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
                {
                    n += 1
                }
            }
            _ if matches!(s.get(..2), Some("**" | "//" | "==" | "!=" | "<=" | ">=")) => n = 2,
            _ => {}
        }
        out.push(&s[..n]);
        s = &s[n..];
    }
    Ok(out)
}
impl<'a> Parser<'a> {
    fn peek(&self) -> &'a str {
        self.tokens.first().copied().unwrap_or("")
    }
    fn take(&mut self) -> Result<&'a str, String> {
        let (s, rest) = self
            .tokens
            .split_first()
            .ok_or("unexpected end of expression")?;
        self.tokens = rest;
        Ok(s)
    }
    fn expect(&mut self, s: &str) -> Result<(), String> {
        if self.take()? != s {
            return Err(format!("expected {s}"));
        }
        Ok(())
    }
    fn parse(&mut self, min: u8, depth: u8) -> Result<Expr, String> {
        if depth >= 32 {
            return Err("expression too deep".into());
        }
        let d = depth + 1;
        let token = self.take()?;
        let mut left = match token {
            "(" => {
                let e = self.parse(0, d)?;
                self.expect(")")?;
                e
            }
            "+" | "-" => Expr::Unary(token.into(), Box::new(self.parse(8, d)?)),
            "not" if min <= 4 => Expr::Unary(token.into(), Box::new(self.parse(4, d)?)),
            "True" => Expr::Number(1.),
            "False" => Expr::Number(0.),
            "x" if self.peek() == "[" => {
                self.take()?;
                let e = self.parse(0, d)?;
                self.expect("]")?;
                Expr::Index(Box::new(e))
            }
            name if self.peek() == "(" => {
                self.take()?;
                let mut args = vec![];
                while self.peek() != ")" {
                    args.push(self.parse(0, d)?);
                    if self.peek() != "," {
                        break;
                    }
                    self.take()?;
                }
                self.expect(")")?;
                // Validate the allowlist and arity even in branches that never run.
                if !self.analysis || !crate::analysis::signal_function(name) {
                    function(name, &vec![2.; args.len()])?;
                }
                Expr::Call(name.into(), args)
            }
            name if name.starts_with(|c: char| c.is_ascii_digit() || c == '.') => {
                Expr::Number(finite(name.parse().map_err(|_| "invalid number")?)?)
            }
            name => {
                if let Some(i) = self.inputs.iter().rposition(|s| s == name) {
                    Expr::Input(i)
                } else {
                    match name {
                        "t" => Expr::Time,
                        "pi" => Expr::Number(PI),
                        "e" => Expr::Number(E),
                        _ => Expr::Input(
                            name.strip_prefix('x')
                                .and_then(|i| i.parse().ok())
                                .ok_or_else(|| format!("unknown expression symbol: {name}"))?,
                        ),
                    }
                }
            }
        };
        loop {
            let prec = match self.peek() {
                "if" => 1,
                "or" => 2,
                "and" => 3,
                "==" | "!=" | "<" | ">" | "<=" | ">=" => 5,
                "+" | "-" => 6,
                "*" | "/" | "//" | "%" => 7,
                "**" => 9,
                _ => break,
            };
            if prec < min {
                break;
            }
            let op = self.take()?;
            left = match prec {
                1 => {
                    let cond = self.parse(2, d)?;
                    self.expect("else")?;
                    Expr::If(Box::new(cond), Box::new(left), Box::new(self.parse(1, d)?))
                }
                5 => {
                    let mut rest = vec![(op.into(), self.parse(6, d)?)];
                    while matches!(self.peek(), "==" | "!=" | "<" | ">" | "<=" | ">=") {
                        rest.push((self.take()?.into(), self.parse(6, d)?));
                    }
                    Expr::Compare(Box::new(left), rest)
                }
                _ => Expr::Binary(
                    op.into(),
                    Box::new(left),
                    Box::new(self.parse(if prec == 9 { 8 } else { prec + 1 }, d)?),
                ),
            }
        }
        Ok(left)
    }
}
pub(super) fn compile(spec: &Value, inputs: &[String]) -> Result<Vec<Expr>, String> {
    let names: Vec<String> = inputs
        .iter()
        .map(|s| {
            s.chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect()
        })
        .collect();
    let raw = if spec["exprs"].is_null() {
        std::slice::from_ref(&spec["expr"])
    } else {
        spec["exprs"]
            .as_array()
            .ok_or("expected exprs array")?
            .as_slice()
    };
    if raw.is_empty() || raw.len() > 64 {
        return Err("expected 1..64 expressions".into());
    }
    raw.iter()
        .map(|v| {
            let tokens = tokenize(v.as_str().ok_or("expected expression string")?)?;
            let mut p = Parser {
                tokens: &tokens,
                inputs: &names,
                analysis: false,
            };
            let e = p.parse(0, 0)?;
            if !p.tokens.is_empty() {
                return Err(format!("unexpected token: {}", p.peek()));
            }
            Ok(e)
        })
        .collect()
}

pub(crate) fn parse_signal(expr: &str, inputs: &[String]) -> Result<Expr, String> {
    let tokens = tokenize(expr)?;
    let mut p = Parser {
        tokens: &tokens,
        inputs,
        analysis: true,
    };
    let result = p.parse(0, 0)?;
    if !p.tokens.is_empty() {
        return Err(format!("unexpected token: {}", p.peek()));
    }
    Ok(result)
}
