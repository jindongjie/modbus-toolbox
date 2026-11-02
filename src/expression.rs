//! Value expression parser and evaluator for Modbus register display.
//!
//! Supports:
//! - Arithmetic operators: `+` `-` `*` `/`
//! - Unary minus: `-x`
//! - Parentheses for grouping
//! - Numeric literals: `42`, `3.14`, `1.5e-3`
//! - Named constants from config: `PI`, `scale_a`, etc.
//! - Holding register references: `reg[122]`
//! - Input register references: `ireg[122]`

use anyhow::{bail, Context, Result};
use std::collections::HashMap;

/// Abstract syntax tree for a value expression.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// Numeric literal
    Num(f64),
    /// Named constant (resolved at eval time from the constants map)
    Const(String),
    /// Holding register at the given 0-based address
    Reg(usize),
    /// Input register at the given 0-based address
    InputReg(usize),
    /// Addition
    Add(Box<Expr>, Box<Expr>),
    /// Subtraction
    Sub(Box<Expr>, Box<Expr>),
    /// Multiplication
    Mul(Box<Expr>, Box<Expr>),
    /// Division
    Div(Box<Expr>, Box<Expr>),
    /// Unary negation
    Neg(Box<Expr>),
}

impl Expr {
    /// Parse an expression string into an AST.
    pub fn parse(input: &str) -> Result<Self> {
        let mut p = Parser::new(input);
        let expr = p.parse_expr()?;
        p.skip_whitespace();
        if !p.at_end() {
            bail!(
                "unexpected trailing input at position {}: '{}'",
                p.pos,
                &p.input[p.pos..]
            );
        }
        Ok(expr)
    }

    /// Evaluate the expression with the given constants and register banks.
    pub fn eval(
        &self,
        constants: &HashMap<String, f64>,
        holding: &[u16],
        input: &[u16],
    ) -> Result<f64> {
        match self {
            Expr::Num(v) => Ok(*v),
            Expr::Const(name) => {
                constants
                    .get(name)
                    .copied()
                    .with_context(|| format!("unknown constant '{}'", name))
            }
            Expr::Reg(addr) => {
                holding
                    .get(*addr)
                    .copied()
                    .map(f64::from)
                    .with_context(|| format!("holding register address {} out of range", addr))
            }
            Expr::InputReg(addr) => {
                input
                    .get(*addr)
                    .copied()
                    .map(f64::from)
                    .with_context(|| format!("input register address {} out of range", addr))
            }
            Expr::Add(a, b) => Ok(a.eval(constants, holding, input)? + b.eval(constants, holding, input)?),
            Expr::Sub(a, b) => Ok(a.eval(constants, holding, input)? - b.eval(constants, holding, input)?),
            Expr::Mul(a, b) => Ok(a.eval(constants, holding, input)? * b.eval(constants, holding, input)?),
            Expr::Div(a, b) => {
                let d = b.eval(constants, holding, input)?;
                if d == 0.0 {
                    bail!("division by zero");
                }
                Ok(a.eval(constants, holding, input)? / d)
            }
            Expr::Neg(a) => Ok(-a.eval(constants, holding, input)?),
        }
    }
}

/// Format an f64 result for display: trim trailing zeros, show up to 6 decimal places.
pub fn format_f64(v: f64) -> String {
    if v == f64::INFINITY {
        return "inf".to_string();
    }
    if v == f64::NEG_INFINITY {
        return "-inf".to_string();
    }
    if v.is_nan() {
        return "nan".to_string();
    }
    if v == 0.0 {
        return "0".to_string();
    }
    if v.fract() == 0.0 && v.abs() < 1e15 {
        // integer value, display without decimal
        format!("{:.0}", v)
    } else if v.abs() >= 1e15 || v.abs() < 1e-6 {
        // very large or very small: scientific notation
        format!("{:.4e}", v)
    } else {
        let s = format!("{:.6}", v);
        // trim trailing zeros after decimal point
        let mut trimmed = s.trim_end_matches('0').to_string();
        if trimmed.ends_with('.') {
            trimmed.pop();
        }
        trimmed
    }
}

// ---------------------------------------------------------------------------
// Recursive-descent parser
// ---------------------------------------------------------------------------

struct Parser<'a> {
    input: &'a str,
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input,
            pos: 0,
        }
    }

    fn at_end(&self) -> bool {
        self.pos >= self.input.len()
    }

    fn peek(&self) -> Option<char> {
        self.input[self.pos..].chars().next()
    }

    fn advance(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn skip_whitespace(&mut self) {
        while let Some(ch) = self.peek() {
            if ch.is_whitespace() {
                self.advance();
            } else {
                break;
            }
        }
    }

    /// expr    -> term (('+' | '-') term)*
    fn parse_expr(&mut self) -> Result<Expr> {
        let mut left = self.parse_term()?;
        loop {
            self.skip_whitespace();
            match self.peek() {
                Some('+') => {
                    self.advance();
                    let right = self.parse_term()?;
                    left = Expr::Add(Box::new(left), Box::new(right));
                }
                Some('-') => {
                    self.advance();
                    let right = self.parse_term()?;
                    left = Expr::Sub(Box::new(left), Box::new(right));
                }
                _ => break,
            }
        }
        Ok(left)
    }

    /// term    -> factor (('*' | '/') factor)*
    fn parse_term(&mut self) -> Result<Expr> {
        let mut left = self.parse_factor()?;
        loop {
            self.skip_whitespace();
            match self.peek() {
                Some('*') => {
                    self.advance();
                    let right = self.parse_factor()?;
                    left = Expr::Mul(Box::new(left), Box::new(right));
                }
                Some('/') => {
                    self.advance();
                    let right = self.parse_factor()?;
                    left = Expr::Div(Box::new(left), Box::new(right));
                }
                _ => break,
            }
        }
        Ok(left)
    }

    /// factor  -> ('-' | '+') factor | primary
    fn parse_factor(&mut self) -> Result<Expr> {
        self.skip_whitespace();
        match self.peek() {
            Some('-') => {
                self.advance();
                let inner = self.parse_factor()?;
                Ok(Expr::Neg(Box::new(inner)))
            }
            Some('+') => {
                self.advance();
                self.parse_factor()
            }
            _ => self.parse_primary(),
        }
    }

    /// primary -> NUM | IDENT | 'reg' '[' NUM ']' | 'ireg' '[' NUM ']' | '(' expr ')'
    fn parse_primary(&mut self) -> Result<Expr> {
        self.skip_whitespace();
        match self.peek() {
            None => bail!("unexpected end of expression"),
            Some(c) if c.is_ascii_digit() => self.parse_number(),
            Some(c) if c.is_ascii_alphabetic() || c == '_' => self.parse_identifier(),
            Some('(') => {
                self.advance();
                let inner = self.parse_expr()?;
                self.skip_whitespace();
                match self.peek() {
                    Some(')') => {
                        self.advance();
                        Ok(inner)
                    }
                    _ => bail!("expected ')' at position {}", self.pos),
                }
            }
            Some(c) => bail!("unexpected character '{}' at position {}", c, self.pos),
        }
    }

    fn parse_number(&mut self) -> Result<Expr> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || c == '.' {
                self.advance();
            } else {
                break;
            }
        }
        // handle exponent: 1e-3, 2.5e10
        if let Some('e') | Some('E') = self.peek() {
            let save = self.pos;
            self.advance();
            if let Some('+') | Some('-') = self.peek() {
                self.advance();
            }
            if self.peek().is_some_and(|c| c.is_ascii_digit()) {
                while let Some(c) = self.peek() {
                    if c.is_ascii_digit() {
                        self.advance();
                    } else {
                        break;
                    }
                }
            } else {
                // not actually an exponent, rewind
                self.pos = save;
            }
        }
        let num_str = &self.input[start..self.pos];
        num_str
            .parse::<f64>()
            .with_context(|| format!("invalid number '{}'", num_str))
            .map(Expr::Num)
    }

    fn parse_identifier(&mut self) -> Result<Expr> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || c == '_' {
                self.advance();
            } else {
                break;
            }
        }
        let ident = &self.input[start..self.pos];
        match ident {
            "reg" => {
                // expect [ N ]
                self.skip_whitespace();
                match self.peek() {
                    Some('[') => {
                        self.advance();
                        self.skip_whitespace();
                        let addr = self.parse_number()?;
                        if let Expr::Num(n) = addr {
                            let addr = n as usize;
                            self.skip_whitespace();
                            match self.peek() {
                                Some(']') => {
                                    self.advance();
                                    Ok(Expr::Reg(addr))
                                }
                                _ => bail!("expected ']' after register address"),
                            }
                        } else {
                            bail!("register address must be a number");
                        }
                    }
                    _ => bail!("expected '[' after 'reg'"),
                }
            }
            "ireg" => {
                self.skip_whitespace();
                match self.peek() {
                    Some('[') => {
                        self.advance();
                        self.skip_whitespace();
                        let addr = self.parse_number()?;
                        if let Expr::Num(n) = addr {
                            let addr = n as usize;
                            self.skip_whitespace();
                            match self.peek() {
                                Some(']') => {
                                    self.advance();
                                    Ok(Expr::InputReg(addr))
                                }
                                _ => bail!("expected ']' after register address"),
                            }
                        } else {
                            bail!("register address must be a number");
                        }
                    }
                    _ => bail!("expected '[' after 'ireg'"),
                }
            }
            _ => Ok(Expr::Const(ident.to_string())),
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn eval_simple(expr_str: &str) -> Result<f64> {
        let expr = Expr::parse(expr_str)?;
        let constants: HashMap<String, f64> = HashMap::new();
        expr.eval(&constants, &[], &[])
    }

    fn eval_with_regs(
        expr_str: &str,
        holding: &[u16],
        input: &[u16],
        constants: &HashMap<String, f64>,
    ) -> Result<f64> {
        let expr = Expr::parse(expr_str)?;
        expr.eval(constants, holding, input)
    }

    #[test]
    fn test_simple_arithmetic() {
        assert_eq!(eval_simple("1 + 2").unwrap(), 3.0);
        assert_eq!(eval_simple("10 - 4").unwrap(), 6.0);
        assert_eq!(eval_simple("3 * 7").unwrap(), 21.0);
        assert_eq!(eval_simple("10 / 4").unwrap(), 2.5);
        assert_eq!(eval_simple("2 + 3 * 4").unwrap(), 14.0);
        assert_eq!(eval_simple("(2 + 3) * 4").unwrap(), 20.0);
        assert_eq!(eval_simple("10 / (5 - 3)").unwrap(), 5.0);
    }

    #[test]
    fn test_unary_minus() {
        assert_eq!(eval_simple("-5").unwrap(), -5.0);
        assert_eq!(eval_simple("-5 + 3").unwrap(), -2.0);
        assert_eq!(eval_simple("3 - -5").unwrap(), 8.0);
        assert_eq!(eval_simple("-2 * 3").unwrap(), -6.0);
    }

    #[test]
    fn test_float_literals() {
        assert!((eval_simple("3.14").unwrap() - 3.14).abs() < 1e-10);
        assert!((eval_simple("1.5e-3").unwrap() - 0.0015).abs() < 1e-10);
        assert!((eval_simple("2.5e10").unwrap() - 25000000000.0).abs() < 1e-3);
    }

    #[test]
    fn test_constants() {
        let mut constants: HashMap<String, f64> = HashMap::new();
        constants.insert("PI".to_string(), std::f64::consts::PI);
        constants.insert("scale".to_string(), 100.0);
        let expr = Expr::parse("PI * scale").unwrap();
        let result = expr.eval(&constants, &[], &[]).unwrap();
        assert!((result - std::f64::consts::PI * 100.0).abs() < 1e-8);
    }

    #[test]
    fn test_register_reference() {
        let holding = vec![10u16, 20, 30, 40];
        let input: Vec<u16> = vec![];
        let constants: HashMap<String, f64> = HashMap::new();

        assert_eq!(eval_with_regs("reg[0]", &holding, &input, &constants).unwrap(), 10.0);
        assert_eq!(eval_with_regs("reg[2] + reg[3]", &holding, &input, &constants).unwrap(), 70.0);
        assert_eq!(eval_with_regs("reg[1] * 2", &holding, &input, &constants).unwrap(), 40.0);
    }

    #[test]
    fn test_input_register_reference() {
        let holding: Vec<u16> = vec![];
        let input = vec![5u16, 15, 25];
        let constants: HashMap<String, f64> = HashMap::new();

        assert_eq!(eval_with_regs("ireg[0]", &holding, &input, &constants).unwrap(), 5.0);
        assert_eq!(eval_with_regs("ireg[1] + ireg[2]", &holding, &input, &constants).unwrap(), 40.0);
    }

    #[test]
    fn test_mixed_expression() {
        let mut constants: HashMap<String, f64> = HashMap::new();
        constants.insert("scale_a".to_string(), 2.5);
        let mut holding = vec![0u16; 200];
        holding[122] = 40;
        let input: Vec<u16> = vec![];

        // scale_a * 100 * reg[122] = 2.5 * 100 * 40 = 10000
        let result = eval_with_regs("scale_a * 100 * reg[122]", &holding, &input, &constants).unwrap();
        assert_eq!(result, 10000.0);
    }

    #[test]
    fn test_unknown_constant() {
        let holding: Vec<u16> = vec![];
        let input: Vec<u16> = vec![];
        let constants: HashMap<String, f64> = HashMap::new();
        assert!(eval_with_regs("unknown_const + 1", &holding, &input, &constants).is_err());
    }

    #[test]
    fn test_register_out_of_range() {
        let holding = vec![0u16; 10];
        let input: Vec<u16> = vec![];
        let constants: HashMap<String, f64> = HashMap::new();
        assert!(eval_with_regs("reg[99]", &holding, &input, &constants).is_err());
    }

    #[test]
    fn test_division_by_zero() {
        assert!(eval_simple("10 / 0").is_err());
    }

    #[test]
    fn test_parse_errors() {
        assert!(Expr::parse("").is_err());
        assert!(Expr::parse("1 +").is_err());
        assert!(Expr::parse("(1 + 2").is_err());
        assert!(Expr::parse("1 2 3").is_err());
    }

    #[test]
    fn test_nested_parens() {
        assert_eq!(eval_simple("((2 + 3))").unwrap(), 5.0);
        assert_eq!(eval_simple("((2 + 3) * (4 - 1))").unwrap(), 15.0);
    }

    #[test]
    fn test_whitespace_handling() {
        assert_eq!(eval_simple("  1  +  2  ").unwrap(), 3.0);
        let holding = vec![0u16; 25];
        let input: Vec<u16> = vec![];
        let constants: HashMap<String, f64> = HashMap::new();
        assert_eq!(eval_with_regs("reg[10]  *  reg[20]", &holding, &input, &constants).unwrap(), 0.0);
    }

    #[test]
    fn test_format_f64() {
        assert_eq!(format_f64(0.0), "0");
        assert_eq!(format_f64(100.0), "100");
        assert_eq!(format_f64(3.14), "3.14");
        assert_eq!(format_f64(10000.0), "10000");
        assert_eq!(format_f64(-5.5), "-5.5");
        assert_eq!(format_f64(f64::INFINITY), "inf");
        assert_eq!(format_f64(f64::NEG_INFINITY), "-inf");
        assert_eq!(format_f64(f64::NAN), "nan");
    }

    #[test]
    fn test_user_example() {
        // constant_a * 100 * holding-register_addr_122
        let mut constants: HashMap<String, f64> = HashMap::new();
        constants.insert("constant_a".to_string(), 3.0);
        let mut holding = vec![0u16; 200];
        holding[122] = 50;
        let input: Vec<u16> = vec![];

        let result = eval_with_regs("constant_a * 100 * reg[122]", &holding, &input, &constants).unwrap();
        // 3.0 * 100 * 50 = 15000
        assert_eq!(result, 15000.0);
    }

    #[test]
    fn test_precedence_and_associativity() {
        // multiplication binds tighter than addition
        assert_eq!(eval_simple("2 + 3 * 4").unwrap(), 14.0);
        // left-to-right for same precedence
        assert_eq!(eval_simple("10 - 3 - 2").unwrap(), 5.0);
        assert_eq!(eval_simple("100 / 10 / 2").unwrap(), 5.0);
        // mixed
        assert_eq!(eval_simple("2 * 3 + 4 * 5").unwrap(), 26.0);
        assert_eq!(eval_simple("(2 * 3 + 4) * 5").unwrap(), 50.0);
    }

    #[test]
    fn test_complex_expression() {
        let mut constants: HashMap<String, f64> = HashMap::new();
        constants.insert("gain".to_string(), 2.0);
        constants.insert("offset".to_string(), 10.0);
        let mut holding = vec![0u16; 200];
        holding[10] = 100;
        holding[20] = 50;
        let input: Vec<u16> = vec![];

        // (reg[10] - reg[20]) * gain + offset = (100 - 50) * 2 + 10 = 110
        let result = eval_with_regs("(reg[10] - reg[20]) * gain + offset", &holding, &input, &constants).unwrap();
        assert_eq!(result, 110.0);
    }
}
