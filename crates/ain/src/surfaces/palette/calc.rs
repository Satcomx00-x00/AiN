//! The palette's calculator: arithmetic parsed by hand, with the usual precedence, `^` for powers,
//! `!` for factorials, `%` as a percent after a number and as modulo between two, implicit
//! products ("2pi", "3(1+2)"), functions and constants. A decimal comma works in plain
//! arithmetic, where it can't separate a function's arguments.

use std::f64::consts::{E, PI, TAU};

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Num(f64),
    Name(String),
    Op(char),
}

const MAX_INPUT: usize = 200;
const MAX_DEPTH: usize = 64;

/// Not an expression: an unknown character or name, a missing operand or bracket…
struct Invalid;

type Parsed<T> = Result<T, Invalid>;

fn constant(name: &str) -> Option<f64> {
    Some(match name {
        "pi" | "π" => PI,
        "e" => E,
        "tau" | "τ" => TAU,
        "phi" | "φ" => (1.0 + 5f64.sqrt()) / 2.0,
        _ => return None,
    })
}

/// How many arguments a function takes, at least and at most; `None` for a name that isn't one.
fn arity(name: &str) -> Option<(usize, usize)> {
    Some(match name {
        "sqrt" | "cbrt" | "abs" | "round" | "floor" | "ceil" | "trunc" | "sign" | "exp" | "ln" | "log2" | "log10" | "sin" | "cos"
        | "tan" | "asin" | "acos" | "atan" | "sinh" | "cosh" | "tanh" | "deg" | "rad" => (1, 1),
        "log" => (1, 2),
        "atan2" | "pow" => (2, 2),
        "min" | "max" | "hypot" => (1, usize::MAX),
        _ => return None,
    })
}

/// A function's value; `args` already fit its arity.
fn apply(name: &str, args: &[f64]) -> f64 {
    let x = args.first().copied().unwrap_or(f64::NAN);
    match name {
        "sqrt" => x.sqrt(),
        "cbrt" => x.cbrt(),
        "abs" => x.abs(),
        // Halves go up, as on a pocket calculator: round(-2.5) is -2.
        "round" => (x + 0.5).floor(),
        "floor" => x.floor(),
        "ceil" => x.ceil(),
        "trunc" => x.trunc(),
        "sign" => {
            if x == 0.0 || x.is_nan() {
                x
            } else {
                x.signum()
            }
        }
        "exp" => x.exp(),
        "ln" => x.ln(),
        "log" => args.get(1).map_or_else(|| x.log10(), |base| x.ln() / base.ln()),
        "log2" => x.log2(),
        "log10" => x.log10(),
        "sin" => x.sin(),
        "cos" => x.cos(),
        "tan" => x.tan(),
        "asin" => x.asin(),
        "acos" => x.acos(),
        "atan" => x.atan(),
        "atan2" => x.atan2(args.get(1).copied().unwrap_or(f64::NAN)),
        "sinh" => x.sinh(),
        "cosh" => x.cosh(),
        "tanh" => x.tanh(),
        "deg" => x * 180.0 / PI,
        "rad" => x * PI / 180.0,
        "min" => args.iter().copied().fold(f64::INFINITY, f64::min),
        "max" => args.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        "pow" => x.powf(args.get(1).copied().unwrap_or(f64::NAN)),
        "hypot" => args.iter().map(|a| a * a).sum::<f64>().sqrt(),
        _ => f64::NAN,
    }
}

/// How many characters at the start of `rest` are digits in `radix`.
fn digits(rest: &[char], radix: u32) -> usize {
    rest.iter().take_while(|c| c.is_digit(radix)).count()
}

/// The number `rest` starts with, and how many characters it takes: "0x1F", "0b101", "0o17",
/// "12", "12.5", ".5", "1e3".
fn number(rest: &[char]) -> Option<(f64, usize)> {
    if let [zero, kind, tail @ ..] = rest {
        let radix = match kind.to_ascii_lowercase() {
            'x' => 16,
            'b' => 2,
            'o' => 8,
            _ => 10,
        };
        let length = digits(tail, radix);
        if *zero == '0' && radix != 10 && length > 0 {
            let value = tail[..length]
                .iter()
                .filter_map(|c| c.to_digit(radix))
                .fold(0.0, |value, digit| value * f64::from(radix) + f64::from(digit));
            return Some((value, 2 + length));
        }
    }
    let whole = digits(rest, 10);
    let mut length = whole;
    if rest.get(length) == Some(&'.') && (whole > 0 || digits(&rest[length + 1..], 10) > 0) {
        length += 1 + digits(&rest[length + 1..], 10);
    }
    if length == 0 {
        return None;
    }
    if rest.get(length).is_some_and(|c| c.eq_ignore_ascii_case(&'e')) {
        let sign = usize::from(matches!(rest.get(length + 1), Some('+' | '-')));
        let exponent = digits(&rest[length + 1 + sign..], 10);
        if exponent > 0 {
            length += 1 + sign + exponent;
        }
    }
    let text: String = rest[..length].iter().collect();
    // "12." is a number too.
    text.trim_end_matches('.').parse().ok().map(|value| (value, length))
}

fn tokenize(input: &str) -> Parsed<Vec<Token>> {
    let chars: Vec<char> = input.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while let Some(&c) = chars.get(at) {
        if c.is_whitespace() {
            at += 1;
        } else if let Some((value, length)) = number(&chars[at..]) {
            tokens.push(Token::Num(value));
            at += length;
        } else if c.is_alphabetic() || c == '_' {
            let length = chars[at..].iter().take_while(|c| c.is_alphanumeric() || **c == '_').count();
            tokens.push(Token::Name(chars[at..at + length].iter().flat_map(|c| c.to_lowercase()).collect()));
            at += length;
        } else {
            let op = match c {
                '*' if chars.get(at + 1) == Some(&'*') => {
                    at += 1;
                    '^'
                }
                '×' | '·' => '*',
                '÷' => '/',
                '−' => '-',
                ';' => ',',
                '+' | '-' | '*' | '/' | '%' | '^' | '!' | '(' | ')' | ',' => c,
                _ => return Err(Invalid),
            };
            tokens.push(Token::Op(op));
            at += 1;
        }
    }
    Ok(tokens)
}

/// A recursive-descent parser that evaluates as it goes.
struct Parser {
    tokens: Vec<Token>,
    at: usize,
    depth: usize,
    /// Whether anything was computed: a lone number or constant isn't a calculation.
    computed: bool,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn is_op(&self, op: char) -> bool {
        self.peek() == Some(&Token::Op(op))
    }

    fn take(&mut self, op: char) -> bool {
        let found = self.is_op(op);
        self.at += usize::from(found);
        found
    }

    fn parse(&mut self) -> Parsed<f64> {
        let value = self.sum()?;
        if self.peek().is_some() { Err(Invalid) } else { Ok(value) }
    }

    fn sum(&mut self) -> Parsed<f64> {
        let mut value = self.product()?;
        loop {
            if self.take('+') {
                value += self.product()?;
            } else if self.take('-') {
                value -= self.product()?;
            } else {
                return Ok(value);
            }
            self.computed = true;
        }
    }

    fn product(&mut self) -> Parsed<f64> {
        let mut value = self.unary()?;
        loop {
            if self.take('*') {
                value *= self.unary()?;
            } else if self.take('/') {
                value /= self.unary()?;
            } else if self.take('%') {
                value %= self.unary()?;
            // "2pi", "3(1+2)": a name or a bracket right after an operand multiplies it.
            } else if matches!(self.peek(), Some(Token::Name(_))) || self.is_op('(') {
                value *= self.unary()?;
            } else {
                return Ok(value);
            }
            self.computed = true;
        }
    }

    fn unary(&mut self) -> Parsed<f64> {
        // Signs in a row are counted rather than nested, so a long run of them stays shallow.
        let mut negative = false;
        loop {
            if self.take('-') {
                negative = !negative;
            } else if !self.take('+') {
                break;
            }
        }
        let value = self.power()?;
        Ok(if negative { -value } else { value })
    }

    fn power(&mut self) -> Parsed<f64> {
        let base = self.postfix()?;
        if !self.take('^') {
            return Ok(base);
        }
        self.computed = true;
        Ok(base.powf(self.unary()?))
    }

    fn postfix(&mut self) -> Parsed<f64> {
        let mut value = self.primary()?;
        loop {
            if self.take('!') {
                value = factorial(value)?;
            // A percent sign not followed by an operand is a percent: "200 * 15%".
            } else if self.is_op('%') && !self.operand_at(1) {
                self.at += 1;
                value /= 100.0;
            } else {
                return Ok(value);
            }
            self.computed = true;
        }
    }

    /// Whether the token `offset` ahead starts an operand.
    fn operand_at(&self, offset: usize) -> bool {
        matches!(self.tokens.get(self.at + offset), Some(Token::Num(_) | Token::Name(_) | Token::Op('(')))
    }

    fn primary(&mut self) -> Parsed<f64> {
        self.depth += 1;
        let value = if self.depth > MAX_DEPTH { Err(Invalid) } else { self.operand() };
        self.depth -= 1;
        value
    }

    fn operand(&mut self) -> Parsed<f64> {
        let token = self.peek().cloned().ok_or(Invalid)?;
        self.at += 1;
        match token {
            Token::Num(value) => Ok(value),
            Token::Op('(') => {
                let value = self.sum()?;
                if self.take(')') { Ok(value) } else { Err(Invalid) }
            }
            Token::Op(_) => Err(Invalid),
            Token::Name(name) => match arity(&name) {
                Some(arity) if self.take('(') => self.call(&name, arity),
                // Not a calculation by itself: typing "e" searches for apps starting with an e.
                _ => constant(&name).ok_or(Invalid),
            },
        }
    }

    fn call(&mut self, name: &str, (least, most): (usize, usize)) -> Parsed<f64> {
        let mut args = Vec::new();
        if !self.take(')') {
            loop {
                args.push(self.sum()?);
                if !self.take(',') {
                    break;
                }
            }
            if !self.take(')') {
                return Err(Invalid);
            }
        }
        if args.len() < least || args.len() > most {
            return Err(Invalid);
        }
        self.computed = true;
        Ok(apply(name, &args))
    }
}

/// Of a whole number up to 170: beyond it the result has no end.
fn factorial(n: f64) -> Parsed<f64> {
    if n.fract() != 0.0 || !(0.0..=170.0).contains(&n) {
        return Err(Invalid);
    }
    Ok((2..=n as u32).fold(1.0, |out, i| out * f64::from(i)))
}

/// `text` with the comma between two digits made a decimal point: "12,5" → "12.5".
fn decimal_commas(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(&c) = chars.get(at) {
        match (chars.get(at + 1), chars.get(at + 2)) {
            (Some(','), Some(after)) if c.is_ascii_digit() && after.is_ascii_digit() => {
                out.extend([c, '.', *after]);
                at += 3;
            }
            _ => {
                out.push(c);
                at += 1;
            }
        }
    }
    out
}

/// The value of an arithmetic expression, or `None` when `input` isn't one (or is just a number).
pub fn calculate(input: &str) -> Option<f64> {
    let text = input.trim();
    if text.is_empty() || text.chars().count() > MAX_INPUT {
        return None;
    }
    // With no names there are no functions, so a comma between digits is a decimal one: "12,5 * 3".
    let plain = if text.chars().any(char::is_alphabetic) { text.to_string() } else { decimal_commas(text) };
    let mut parser = Parser { tokens: tokenize(&plain).ok()?, at: 0, depth: 0, computed: false };
    let value = parser.parse().ok()?;
    (parser.computed && value.is_finite()).then_some(value)
}

/// `value` at 15 significant digits at most, so 0.1 + 0.2 is 0.3.
fn rounded(value: f64) -> f64 {
    format!("{value:.14e}").parse().unwrap_or(value)
}

/// A result to copy: at most 15 significant digits, in plain digits ("1e+21" from there on, and
/// "1e-7" for the very small).
pub fn plain(value: f64) -> String {
    let value = rounded(value);
    let size = value.abs();
    if size != 0.0 && !(1e-6..1e21).contains(&size) {
        let text = format!("{value:e}");
        return if size >= 1.0 { text.replace('e', "e+") } else { text };
    }
    // Rust writes the shortest digits that read back the same, and never an exponent.
    if value == 0.0 { "0".into() } else { value.to_string() }
}

/// How a language writes numbers: what groups the thousands, and the decimal sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Separators {
    pub group: &'static str,
    pub decimal: char,
}

impl Separators {
    /// Those of a locale named as systems do ("fr_FR.UTF-8", "de-CH"); English ones for the
    /// languages not known here.
    pub fn of(locale: &str) -> Self {
        let tag = locale.split(['.', '@']).next().unwrap_or_default().replace('_', "-").to_lowercase();
        let language = tag.split('-').next().unwrap_or_default();
        let (group, decimal) = match (tag.as_str(), language) {
            ("de-ch" | "de-li" | "it-ch", _) => ("’", '.'),
            ("fr-ch", _) => ("\u{202f}", ','),
            ("es-mx" | "es-us" | "pt-ch", _) => (",", '.'),
            ("pt-br", _) => (".", ','),
            // A narrow no-break space, then a no-break space: what each language's style asks for.
            (_, "fr") => ("\u{202f}", ','),
            (_, "ru" | "uk" | "pl" | "cs" | "sk" | "bg" | "sv" | "nb" | "nn" | "no" | "fi" | "hu" | "lt" | "lv" | "et" | "pt") => {
                ("\u{a0}", ',')
            }
            (_, "de" | "es" | "it" | "nl" | "da" | "tr" | "id" | "el" | "ro" | "hr" | "sl" | "sr" | "vi" | "ca" | "is") => (".", ','),
            _ => (",", '.'),
        };
        Self { group, decimal }
    }
}

/// A result to read, in the user's language: "1 234,5" in French.
pub fn pretty(value: f64, separators: Separators) -> String {
    let value = rounded(value);
    // Every digit, never an exponent: what Rust writes.
    let digits = if value == 0.0 { "0".to_string() } else { value.abs().to_string() };
    let (whole, fraction) = digits.split_once('.').unwrap_or((&digits, ""));
    let mut out = String::from(if value < 0.0 { "-" } else { "" });
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push_str(separators.group);
        }
        out.push(digit);
    }
    if !fraction.is_empty() {
        out.push(separators.decimal);
        out.push_str(fraction);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGLISH: Separators = Separators { group: ",", decimal: '.' };

    #[test]
    fn works_out_arithmetic() {
        let cases = [
            ("1 + 2 * 3", 7.0),
            ("(1 + 2) * 3", 9.0),
            ("2 ^ 3 ^ 2", 512.0),
            ("-2 ^ 2", -4.0),
            ("2 ** 10", 1024.0),
            ("10 % 3", 1.0),
            ("200 * 15%", 30.0),
            ("5!", 120.0),
            ("sqrt(16) + abs(-2)", 6.0),
            ("max(1, 7, 3)", 7.0),
            ("log(100)", 2.0),
            ("log(8, 2)", 3.0),
            ("2pi", 2.0 * PI),
            ("3(1 + 2)", 9.0),
            ("0x1F + 1", 32.0),
            ("12,5 * 2", 25.0),
            ("1e3 / 4", 250.0),
            ("6 × 7 ÷ 2", 21.0),
            ("0.1 + 0.2", 0.300_000_000_000_000_04),
            ("deg(pi)", 180.0),
            ("rad(180)", PI),
            ("5 - 2", 3.0),
            ("+2 * 3", 6.0),
            ("10 % (4)", 2.0),
            ("0b101 + 0o17", 20.0),
            (".5 * 4", 2.0),
            ("2e", 2.0 * E),
            ("--2 + 1", 3.0),
            ("round(2.5) + round(-2.5)", 1.0),
            ("min(4; 2) + hypot(3, 4)", 7.0),
            ("2 ^ -1", 0.5),
        ];
        for (input, value) in cases {
            let found = calculate(input).unwrap_or_else(|| panic!("{input} is a calculation"));
            assert!((found - value).abs() < 5e-11, "{input} = {found}, not {value}");
        }
    }

    #[test]
    fn leaves_alone_what_is_not_a_calculation() {
        let long = "x".repeat(300);
        let cases = [
            "",
            "42",
            "-5",
            "pi",
            "e",
            "firefox",
            "1 +",
            "(1 + 2",
            "max(",
            "2 / 0",
            "171!",
            "1.5!",
            "sqrt(1, 2)",
            &long,
            "alert(1)",
            "2 $ 3",
            "(2))",
            "2 * )",
            "max()",
            "max(1, 2",
            "1,2,3 + 1",
            "max 2",
        ];
        for input in cases {
            assert_eq!(calculate(input), None, "{input:?}");
        }
    }

    #[test]
    fn survives_deep_nesting_without_overflowing_the_stack() {
        let nested = |depth: usize| format!("{}1+1{}", "(".repeat(depth), ")".repeat(depth));
        assert_eq!(calculate(&nested(90)), None);
        assert_eq!(calculate(&nested(20)), Some(2.0));
        assert_eq!(calculate(&format!("{}2 + 1", "-".repeat(190))), Some(3.0));
    }

    #[test]
    fn copies_plain_digits_and_shows_them_in_the_users_language() {
        assert_eq!(plain(0.1 + 0.2), "0.3");
        assert_eq!(
            (plain(84.0), plain(-0.5), plain(0.0), plain(1e21), plain(1.5e-7)),
            ("84".into(), "-0.5".into(), "0".into(), "1e+21".into(), "1.5e-7".into())
        );
        assert_eq!(pretty(1234.5, ENGLISH), "1,234.5");
        assert_eq!(pretty(0.1 + 0.2, ENGLISH), "0.3");
        assert_eq!(
            (pretty(84.0, ENGLISH), pretty(-1_234_567.0, ENGLISH), pretty(999.0, ENGLISH)),
            ("84".into(), "-1,234,567".into(), "999".into())
        );
        assert_eq!(pretty(1234.5, Separators::of("fr_FR.UTF-8")), "1\u{202f}234,5");
        assert_eq!(pretty(1234.5, Separators::of("de-DE")), "1.234,5");
        assert_eq!(pretty(1234.5, Separators::of("de_CH")), "1’234.5");
        assert_eq!((Separators::of(""), Separators::of("C"), Separators::of("en_US.UTF-8")), (ENGLISH, ENGLISH, ENGLISH));
    }
}
