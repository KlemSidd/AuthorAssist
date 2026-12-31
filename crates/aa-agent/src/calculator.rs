//! Safe decimal arithmetic. Not `eval`; no identifiers.

use rust_decimal::Decimal;
use rust_decimal::MathematicalOps;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct CalculatorArgs {
    pub expression: String,
}

#[derive(Clone, Default)]
pub struct Calculator;

pub fn eval_decimal(expr: &str) -> Result<String, String> {
    let tokens = tokenize(expr)?;
    let (value, i) = parse_add(&tokens, 0)?;
    if i != tokens.len() {
        return Err("unexpected trailing tokens".into());
    }
    Ok(value.normalize().to_string())
}

#[derive(Debug, Clone)]
enum Tok {
    Num(String),
    Op(char),
    LParen,
    RParen,
}

fn tokenize(expr: &str) -> Result<Vec<Tok>, String> {
    let s = expr.trim();
    if s.is_empty() {
        return Err("empty expression".into());
    }
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let Some(c) = chars.get(i).copied() else {
            break;
        };
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '(' {
            out.push(Tok::LParen);
            i += 1;
            continue;
        }
        if c == ')' {
            out.push(Tok::RParen);
            i += 1;
            continue;
        }
        if c == '*' && chars.get(i + 1) == Some(&'*') {
            out.push(Tok::Op('^'));
            i += 2;
            continue;
        }
        if matches!(c, '+' | '-' | '*' | '/' | '%' | '^') {
            out.push(Tok::Op(c));
            i += 1;
            continue;
        }
        if c == '.' || c.is_ascii_digit() {
            let start = i;
            i += 1;
            while chars
                .get(i)
                .is_some_and(|ch| ch.is_ascii_digit() || *ch == '.')
            {
                i += 1;
            }
            if matches!(chars.get(i).copied(), Some('e' | 'E')) {
                i += 1;
                if matches!(chars.get(i).copied(), Some('+' | '-')) {
                    i += 1;
                }
                let exp_start = i;
                while chars.get(i).is_some_and(|ch| ch.is_ascii_digit()) {
                    i += 1;
                }
                if i == exp_start {
                    return Err(format!("invalid number at {start}"));
                }
            }
            let Some(number) = chars.get(start..i) else {
                return Err(format!("invalid number at {start}"));
            };
            out.push(Tok::Num(number.iter().collect()));
            continue;
        }
        return Err(format!("unexpected character {c:?}"));
    }
    Ok(out)
}

fn parse_add(tokens: &[Tok], i: usize) -> Result<(Decimal, usize), String> {
    let mut left = parse_mul(tokens, i)?;
    while left.1 < tokens.len() {
        match tokens.get(left.1) {
            Some(Tok::Op('+')) => {
                let right = parse_mul(tokens, left.1 + 1)?;
                left = (left.0 + right.0, right.1);
            }
            Some(Tok::Op('-')) => {
                let right = parse_mul(tokens, left.1 + 1)?;
                left = (left.0 - right.0, right.1);
            }
            _ => break,
        }
    }
    Ok(left)
}

fn parse_mul(tokens: &[Tok], i: usize) -> Result<(Decimal, usize), String> {
    let mut left = parse_pow(tokens, i)?;
    while left.1 < tokens.len() {
        match tokens.get(left.1) {
            Some(Tok::Op('*')) => {
                let right = parse_pow(tokens, left.1 + 1)?;
                left = (left.0 * right.0, right.1);
            }
            Some(Tok::Op('/')) => {
                let right = parse_pow(tokens, left.1 + 1)?;
                if right.0.is_zero() {
                    return Err("division by zero".into());
                }
                left = (left.0 / right.0, right.1);
            }
            Some(Tok::Op('%')) => {
                let right = parse_pow(tokens, left.1 + 1)?;
                if right.0.is_zero() {
                    return Err("modulo by zero".into());
                }
                left = (left.0 % right.0, right.1);
            }
            _ => break,
        }
    }
    Ok(left)
}

fn parse_pow(tokens: &[Tok], i: usize) -> Result<(Decimal, usize), String> {
    let left = parse_unary(tokens, i)?;
    if left.1 < tokens.len() {
        if let Some(Tok::Op('^')) = tokens.get(left.1) {
            let right = parse_pow(tokens, left.1 + 1)?;
            return Ok((left.0.powd(right.0), right.1));
        }
    }
    Ok(left)
}

fn parse_unary(tokens: &[Tok], i: usize) -> Result<(Decimal, usize), String> {
    let t = tokens.get(i).ok_or("unexpected end of expression")?;
    match t {
        Tok::Op('+') => parse_unary(tokens, i + 1),
        Tok::Op('-') => {
            let inner = parse_unary(tokens, i + 1)?;
            Ok((-inner.0, inner.1))
        }
        _ => parse_primary(tokens, i),
    }
}

fn parse_primary(tokens: &[Tok], i: usize) -> Result<(Decimal, usize), String> {
    let t = tokens.get(i).ok_or("unexpected end of expression")?;
    match t {
        Tok::Num(s) => {
            let v = s
                .parse::<Decimal>()
                .map_err(|_| format!("invalid number {s}"))?;
            Ok((v, i + 1))
        }
        Tok::LParen => {
            let inner = parse_add(tokens, i + 1)?;
            match tokens.get(inner.1) {
                Some(Tok::RParen) => Ok((inner.0, inner.1 + 1)),
                _ => Err("missing closing parenthesis".into()),
            }
        }
        _ => Err("expected number or parenthesis".into()),
    }
}

pub fn execute(args: &CalculatorArgs) -> String {
    match eval_decimal(&args.expression) {
        Ok(v) => v,
        Err(e) => format!("calculator error: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gravity_like() {
        let v = eval_decimal("1.03 * 9.8").unwrap();
        assert!(v.starts_with("10.094"));
    }

    #[test]
    fn rejects_ident() {
        assert!(eval_decimal("eval(1)").is_err());
    }

    #[test]
    fn pow_and_parens() {
        assert_eq!(eval_decimal("(2 + 3)^2").unwrap(), "25");
        assert!(eval_decimal("1/0").unwrap_err().contains("zero"));
    }
}
