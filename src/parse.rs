// Copyright (c) 2026 Surd contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! From text to a tree.
//!
//! Loosest to tightest: comparisons, or, xor, and, shifts, + -, * / mod (and
//! multiplication without a sign), minus, ^, and ! % °.

use crate::fail::{Fail, R};
use rug::ops::Pow;
use rug::{Integer, Rational};

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    /// The text, and mantissa·10^exponent
    Num(String, Rational, Integer),
    Name(String),
    Call(String, Vec<Node>),
    Bin(&'static str, Box<Node>, Box<Node>),
    Neg(Box<Node>),
    /// One of ! % °
    Post(char, Box<Node>),
    Set(String, Box<Node>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Num,
    Based,
    Super,
    Name,
    Op(&'static str),
    End,
}

#[derive(Clone, Debug)]
struct Token {
    kind: Kind,
    text: String,
    place: usize,
}

const OPS: [&str; 28] = [
    "**", "//", "<<", ">>", "<=", ">=", "==", "!=", "-", "+", "*", "/", "^", "%", "!", "(", ")",
    "=", "<", ">", ",", "&", "|", "~", "√", "∛", "°", "∞",
];
const WORDS: [(&str, &str); 6] =
    [("and", "&"), ("or", "|"), ("xor", "xor"), ("mod", "mod"), ("shl", "<<"), ("shr", ">>")];
const COMPARE: [&str; 7] = ["<", ">", "<=", ">=", "==", "!=", "="];
const LEVELS: [&[&str]; 5] = [&["|"], &["xor"], &["&"], &["<<", ">>"], &["+", "-"]];
const MAX_DEPTH: u32 = 150;

fn at<T>(text: impl Into<String>, place: usize) -> R<T> {
    Err(Fail::Calc(text.into(), Some(place)))
}

/// The digit that a small raised or lowered one stands for
fn raised(c: char) -> Option<char> {
    "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().position(|d| d == c).map(|i| (b'0' + i as u8) as char)
}

fn lowered(c: char) -> char {
    match "₀₁₂₃₄₅₆₇₈₉".chars().position(|d| d == c) {
        Some(i) => (b'0' + i as u8) as char,
        None => c,
    }
}

/// Other ways to write the same
fn plain_sign(c: char) -> Option<&'static str> {
    Some(match c {
        '−' | '–' => "-",
        '×' | '·' | '⋅' => "*",
        '÷' => "/",
        '≤' => "<=",
        '≥' => ">=",
        '≠' => "!=",
        '∧' => "&",
        '∨' => "|",
        '⊕' => " xor ",
        '¬' => "~",
        '[' => "(",
        ']' => ")",
        _ => return None,
    })
}

fn tokenize(text: &str) -> R<Vec<Token>> {
    let typed: Vec<char> = text.chars().collect();
    let digit_at = |i: usize| typed.get(i).is_some_and(char::is_ascii_digit);
    let (mut clean, mut places) = (vec![], vec![]);
    for (i, &c) in typed.iter().enumerate() {
        // digits pasted from a result have narrow spaces between them
        if matches!(c, '\u{202f}' | '\u{2009}') && i > 0 && digit_at(i - 1) && digit_at(i + 1) {
            continue;
        }
        match plain_sign(c) {
            Some(signs) => clean.extend(signs.chars()),
            None => clean.push(c),
        }
        places.resize(clean.len(), i);
    }
    places.push(typed.len());

    let mut tokens = vec![];
    let mut pos = 0;
    // the end of a run of characters from i on
    let run = |mut i: usize, ok: &dyn Fn(char) -> bool| {
        while i < clean.len() && ok(clean[i]) {
            i += 1;
        }
        i
    };
    let is = |i: usize, ok: &dyn Fn(char) -> bool| clean.get(i).copied().is_some_and(ok);
    let digit = |c: char| c.is_ascii_digit();
    let digits = |c: char| c.is_ascii_digit() || c == '_';
    while pos < clean.len() {
        let c = clean[pos];
        let place = places[pos];
        if c.is_whitespace() || c == crate::show::JOINER {
            pos += 1;
            continue;
        }
        let mut end = pos;
        let mut kind = Kind::End;
        if c == '0' {
            let in_base: Option<&dyn Fn(char) -> bool> = match clean.get(pos + 1) {
                Some('x' | 'X') => Some(&|c| c.is_ascii_hexdigit() || c == '_'),
                Some('b' | 'B') => Some(&|c| matches!(c, '0' | '1' | '_')),
                Some('o' | 'O') => Some(&|c| matches!(c, '0'..='7' | '_')),
                _ => None,
            };
            if let Some(ok) = in_base {
                let after = run(pos + 2, ok);
                if clean[pos + 2..after].iter().any(|c| *c != '_') {
                    if is(after, &char::is_alphanumeric) {
                        return at(
                            format!("“{}” isn't a digit of this number", clean[after]),
                            places[after],
                        );
                    }
                    (kind, end) = (Kind::Based, after);
                }
            }
        }
        if kind != Kind::End {
        } else if digit(c) || c == '.' && is(pos + 1, &digit) {
            end = run(pos, &digits);
            if is(end, &|c| c == '.') {
                end = run(end + 1, &digit);
            }
            if is(end, &|c| matches!(c, 'e' | 'E')) {
                let from = end + 1 + usize::from(is(end + 1, &|c| matches!(c, '+' | '-')));
                if is(from, &digit) {
                    end = run(from, &digit);
                }
            }
            kind = Kind::Num;
        } else if raised(c).is_some() || c == '⁻' && is(pos + 1, &|c| raised(c).is_some()) {
            end = run(pos + 1, &|c| raised(c).is_some());
            kind = Kind::Super;
        } else if matches!(c, 'π' | 'φ' | 'τ' | '∞') {
            end = pos + 1;
            kind = Kind::Name;
        } else if c.is_alphabetic() {
            end = run(pos, &|c| {
                (c.is_alphanumeric() || c == '_')
                    && !matches!(c, 'π' | 'φ' | 'τ')
                    && raised(c).is_none()
            });
            kind = Kind::Name;
        } else if let Some(op) = OPS
            .iter()
            .find(|op| op.chars().enumerate().all(|(i, o)| clean.get(pos + i) == Some(&o)))
        {
            end = pos + op.chars().count();
            kind = Kind::Op(if *op == "**" { "^" } else { op });
        }
        if kind == Kind::End {
            return at(format!("Unknown character “{c}”"), place);
        }
        let mut text: String = clean[pos..end].iter().collect();
        if kind == Kind::Name {
            text = text.chars().map(lowered).collect();
            let low = text.to_lowercase();
            if let Some((_, op)) = WORDS.iter().find(|(word, _)| *word == low)
                && !is(end, &|c| c == '(')
            {
                kind = Kind::Op(op);
            }
        }
        if kind == Kind::Op("!=") && pos > 0 && (digit(clean[pos - 1]) || clean[pos - 1] == ')') {
            // 5!=120 is about 5!, while x != 5 and x!=5 are comparisons
            tokens.push(Token { kind: Kind::Op("!"), text: "!".into(), place });
            (kind, text) = (Kind::Op("="), "=".into());
        }
        tokens.push(Token { kind, text, place });
        pos = end;
    }
    tokens.push(Token { kind: Kind::End, text: String::new(), place: typed.len() });
    Ok(tokens)
}

struct Parser<'a> {
    tokens: Vec<Token>,
    is_function: &'a dyn Fn(&str) -> bool,
    i: usize,
    depth: u32,
}

fn bin(op: &'static str, a: Node, b: Node) -> Node {
    Node::Bin(op, Box::new(a), Box::new(b))
}

fn whole(text: &str, n: Integer) -> Node {
    Node::Num(text.into(), Rational::from(n), Integer::new())
}

/// Digits that were checked already, with underscores between them
fn digits(text: &str, base: i32) -> Integer {
    Integer::from_str_radix(&text.replace('_', ""), base).unwrap_or_default()
}

impl Parser<'_> {
    fn next(&self) -> &Token {
        &self.tokens[self.i]
    }

    fn op(&self, ops: &[&str]) -> Option<&'static str> {
        match self.next().kind {
            Kind::Op(op) if ops.contains(&op) => Some(op),
            _ => None,
        }
    }

    /// Takes the operator if it's next
    fn skip(&mut self, ops: &[&str]) -> Option<&'static str> {
        let op = self.op(ops)?;
        self.i += 1;
        Some(op)
    }

    fn take(&mut self) -> Token {
        self.i += 1;
        self.tokens[self.i - 1].clone()
    }

    fn error<T>(&self, text: impl Into<String>) -> R<T> {
        at(text, self.next().place)
    }

    fn parse(&mut self) -> R<Node> {
        let first = self.next().clone();
        let names = first.kind == Kind::Name
            && self.tokens[1].kind == Kind::Op("=")
            && !(self.is_function)(&first.text);
        let node = if names {
            self.i = 2;
            Node::Set(first.text, Box::new(self.comparison()?))
        } else {
            self.comparison()?
        };
        if self.next().kind != Kind::End {
            return self.error(if self.op(&[")"]).is_some() {
                "There is a ) without a ("
            } else {
                "An operator is missing here"
            });
        }
        Ok(node)
    }

    fn comparison(&mut self) -> R<Node> {
        let left = self.level(0)?;
        let Some(op) = self.skip(&COMPARE) else { return Ok(left) };
        let right = self.level(0)?;
        if self.op(&COMPARE).is_some() {
            return self.error("Compare two things at a time");
        }
        Ok(bin(if op == "=" { "==" } else { op }, left, right))
    }

    fn level(&mut self, n: usize) -> R<Node> {
        if n == LEVELS.len() {
            return self.product();
        }
        let mut left = self.level(n + 1)?;
        while let Some(op) = self.skip(LEVELS[n]) {
            left = bin(op, left, self.level(n + 1)?);
        }
        Ok(left)
    }

    /// Whether what follows is multiplied, like the π in 2π
    fn starts_operand(&self) -> bool {
        self.next().kind == Kind::Name || self.op(&["(", "√", "∛"]).is_some()
    }

    fn product(&mut self) -> R<Node> {
        let mut left = self.signed()?;
        loop {
            if let Some(op) = self.skip(&["*", "/", "//", "mod", "%"]) {
                left = bin(if op == "%" { "mod" } else { op }, left, self.signed()?);
            } else if self.starts_operand() {
                left = bin("*", left, self.power()?);
            } else if matches!(self.next().kind, Kind::Num | Kind::Based) {
                return self.error("An operator is missing here");
            } else {
                return Ok(left);
            }
        }
    }

    fn deeper<T>(&mut self, f: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return self.error("This is nested too deeply");
        }
        let result = f(self);
        self.depth -= 1;
        result
    }

    fn signed(&mut self) -> R<Node> {
        self.deeper(|p| match p.skip(&["-", "+", "~"]) {
            Some("-") => Ok(Node::Neg(Box::new(p.signed()?))),
            Some("~") => Ok(Node::Call("not".into(), vec![p.signed()?])),
            Some(_) => p.signed(),
            None => p.power(),
        })
    }

    fn power(&mut self) -> R<Node> {
        let base = self.operand()?;
        let base = self.postfix(base)?;
        if self.skip(&["^"]).is_some() {
            return Ok(bin("^", base, self.signed()?));
        }
        Ok(base)
    }

    fn postfix(&mut self, mut x: Node) -> R<Node> {
        loop {
            if self.next().kind == Kind::Super {
                let text = self.take().text;
                let n: String = text.chars().filter_map(raised).collect();
                let n = whole(&n, digits(&n, 10));
                let negative = text.starts_with('⁻');
                x = bin("^", x, if negative { Node::Neg(Box::new(n)) } else { n });
            } else if self.op(&["%"]).is_some() && self.modulo_follows() {
                return Ok(x);
            } else if let Some(op) = self.skip(&["!", "%", "°"]) {
                x = Node::Post(op.chars().next().unwrap_or('!'), Box::new(x));
            } else {
                return Ok(x);
            }
        }
    }

    /// 17 % 5 is a remainder, and 5% + 1 a percentage
    fn modulo_follows(&self) -> bool {
        matches!(
            self.tokens[self.i + 1].kind,
            Kind::Num | Kind::Based | Kind::Name | Kind::Op("(" | "√" | "∛" | "~")
        )
    }

    fn operand(&mut self) -> R<Node> {
        self.deeper(Self::operand_here)
    }

    fn operand_here(&mut self) -> R<Node> {
        let Token { kind, text, place } = self.next().clone();
        match kind {
            Kind::Num => {
                self.i += 1;
                let low = text.to_lowercase().replace('_', "");
                let (mantissa, exponent) = low.split_once('e').unwrap_or((&low, "0"));
                let (whole, rest) = mantissa.split_once('.').unwrap_or((mantissa, ""));
                let scale = Integer::from(10).pow(rest.len() as u32);
                let value = Rational::from((digits(&format!("{whole}{rest}"), 10), scale));
                Ok(Node::Num(text, value, digits(exponent.trim_start_matches('+'), 10)))
            }
            Kind::Based => {
                self.i += 1;
                let base = match text.as_bytes()[1] {
                    b'x' | b'X' => 16,
                    b'b' | b'B' => 2,
                    _ => 8,
                };
                let n = digits(&text[2..], base);
                Ok(whole(&text, n))
            }
            Kind::Name => {
                self.i += 1;
                self.name(text)
            }
            Kind::Op("√" | "∛") => {
                self.i += 1;
                let name = if text == "√" { "sqrt" } else { "cbrt" };
                let x = if self.op(&["-"]).is_some() { self.signed()? } else { self.rooted()? };
                Ok(Node::Call(name.into(), vec![x]))
            }
            Kind::Op("(") => {
                self.i += 1;
                let x = self.comparison()?;
                self.close()?;
                Ok(x)
            }
            Kind::End if self.i == 0 => at("Nothing to calculate", place),
            Kind::End => at("Something is missing at the end", place),
            _ => at(format!("A number is missing before “{text}”"), place),
        }
    }

    /// What √ applies to: √2^2 is (√2)^2, and √x! is √(x!)
    fn rooted(&mut self) -> R<Node> {
        let mut x = self.operand()?;
        while self.skip(&["!"]).is_some() {
            x = Node::Post('!', Box::new(x));
        }
        Ok(x)
    }

    fn close(&mut self) -> R<()> {
        // a missing ) at the end is fine, as on most calculators
        if self.skip(&[")"]).is_none() && self.next().kind != Kind::End {
            return self.error("A ) or an operator is missing here");
        }
        Ok(())
    }

    fn name(&mut self, name: String) -> R<Node> {
        if let Some(base) = name.strip_prefix("log") {
            let base = base.strip_prefix('_').unwrap_or(base);
            if !base.is_empty() && base.bytes().all(|b| b.is_ascii_digit()) {
                let n = digits(base, 10);
                if n > 1 {
                    let base = whole(base, n);
                    return Ok(Node::Call("log".into(), vec![self.argument(&name)?, base]));
                }
            }
        }
        if !(self.is_function)(&name) {
            return Ok(Node::Name(name));
        }
        if self.skip(&["("]).is_none() {
            let x = self.argument(&name)?;
            return Ok(Node::Call(name, vec![x]));
        }
        let mut args = vec![];
        if self.op(&[")"]).is_none() {
            args.push(self.comparison()?);
        }
        while self.skip(&[","]).is_some() {
            args.push(self.comparison()?);
        }
        self.close()?;
        Ok(Node::Call(name, args))
    }

    /// The argument of a function without parentheses: in ln 2x it's 2x
    fn argument(&mut self, name: &str) -> R<Node> {
        if self.skip(&["("]).is_some() {
            let x = self.comparison()?;
            self.close()?;
            return Ok(x);
        }
        if self.op(&["-"]).is_some() {
            return self.signed();
        }
        if !matches!(self.next().kind, Kind::Num | Kind::Based | Kind::Name | Kind::Op("√" | "∛"))
        {
            return self.error(format!("{name} is a function: write {name}(…)"));
        }
        let mut x = self.power()?;
        while self.starts_operand() {
            x = bin("*", x, self.power()?);
        }
        Ok(x)
    }
}

pub fn parse(text: &str, is_function: &dyn Fn(&str) -> bool) -> R<Node> {
    let mut tokens = tokenize(text)?;
    // as typed on other calculators: 8 + 1 =
    if let [_, .., last, _] = &tokens[..]
        && last.kind == Kind::Op("=")
    {
        tokens.remove(tokens.len() - 2);
    }
    Parser { tokens, is_function, i: 0, depth: 0 }.parse()
}
