//! A small interpreter for the expression language BuildCraft's `lib/expression` uses in
//! variable models (`bcmodels/*.json`). Host independent: no `mod_api` types.
//!
//! It covers what the shipped models use: long/double/bool/string/enum values, arithmetic,
//! comparison, boolean operators, the ternary, string concatenation, a few math functions and
//! enum constants such as `Facing.west`.

use std::rc::Rc;

pub const MICRO_MJ_PER_MJ: i64 = 1_000_000;

/// An enum type the expressions can name, as `ExpressionCompat` registers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnumType {
    pub name: &'static str,
    pub members: &'static [&'static str],
}

pub static FACING: EnumType = EnumType {
    name: "Facing",
    members: &["down", "up", "north", "south", "west", "east"],
};
pub static DYE_COLOUR: EnumType = EnumType {
    name: "DyeColor",
    members: &[
        "white",
        "orange",
        "magenta",
        "light_blue",
        "yellow",
        "lime",
        "pink",
        "gray",
        "light_gray",
        "cyan",
        "purple",
        "blue",
        "brown",
        "green",
        "red",
        "black",
    ],
};
pub static POWER_STAGE: EnumType = EnumType {
    name: "EnginePowerStage",
    members: &["blue", "green", "yellow", "red", "overheat", "black"],
};

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Long(i64),
    Double(f64),
    Bool(bool),
    Str(Rc<str>),
    Enum(&'static EnumType, u8),
}

impl Value {
    pub fn str(text: &str) -> Self {
        Self::Str(Rc::from(text))
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Long(value) => Some(*value as f64),
            Self::Double(value) => Some(*value),
            _ => None,
        }
    }

    /// Java's `Double.toString` for the simple cases a model prints.
    pub fn text(&self) -> String {
        match self {
            Self::Long(value) => value.to_string(),
            Self::Double(value) => {
                if value.is_finite() && value.fract() == 0.0 && value.abs() < 1e7 {
                    format!("{value:.1}")
                } else {
                    format!("{value}")
                }
            }
            Self::Bool(value) => value.to_string(),
            Self::Str(value) => value.to_string(),
            Self::Enum(kind, index) => kind.members[*index as usize].to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Const(Value),
    /// Index into the variable table the model declares.
    Var(usize),
    /// A variable supplied by the host, by name.
    Input(Rc<str>),
    Negate(Box<Expr>),
    Not(Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    Call(Func, Box<Expr>),
    Call2(Func, Box<Expr>, Box<Expr>),
    Call3(Func, Box<Expr>, Box<Expr>, Box<Expr>),
    /// `Facing.west`: a constant of an enum type.
    Enum(&'static EnumType, u8),
    /// `expr.getOpposite()`: a method on an enum value.
    Method(Box<Expr>, Rc<str>),
    /// `(string) expr`: the cast a model writes as a member name.
    ToString(Box<Expr>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BinOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Equal,
    NotEqual,
    And,
    Or,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Func {
    Abs,
    Round,
    Floor,
    Ceil,
    Sign,
    Sqrt,
    Log,
    Log10,
    Sin,
    Cos,
    Tan,
    Min,
    Max,
    Pow,
    Clamp,
    ConvertColourToArgb,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprError {
    UnexpectedChar(char),
    UnexpectedEnd,
    UnexpectedToken(String),
    UnknownFunction(String),
    UnknownVariable(String),
    UnknownEnum(String),
    UnknownMember(String, String),
    Type(String),
}

/// Tokenizer: `Result` is boxed because a parse error is rare and the AST is returned by value.
type Parsed<T> = Result<T, Box<ExprError>>;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Name(String),
    Number(String),
    Text(String),
    Op(&'static str),
}

const OPERATORS: [&str; 23] = [
    "<=", ">=", "==", "!=", "&&", "||", "+", "-", "*", "/", "%", "^", "<", ">", "!", "&", "|",
    "?", ":", ".", "(", ")", ",",
];

fn tokenize(source: &str) -> Parsed<Vec<Token>> {
    let mut tokens = Vec::new();
    let mut rest = source;
    while !rest.is_empty() {
        let first = rest.chars().next().unwrap();
        if first.is_whitespace() {
            rest = &rest[first.len_utf8()..];
            continue;
        }
        if first == '\'' || first == '"' {
            let mut text = String::new();
            let mut inner = &rest[1..];
            let mut closed = false;
            while !inner.is_empty() {
                let character = inner.chars().next().unwrap();
                inner = &inner[character.len_utf8()..];
                if character == first {
                    closed = true;
                    break;
                }
                text.push(character);
            }
            if !closed {
                return Err(Box::new(ExprError::UnexpectedEnd));
            }
            tokens.push(Token::Text(text));
            rest = inner;
            continue;
        }
        if first.is_ascii_digit()
            || (first == '.' && rest[1..].starts_with(|character: char| character.is_ascii_digit()))
        {
            let end = rest
                .find(|character: char| !(character.is_ascii_alphanumeric() || "._".contains(character)))
                .unwrap_or(rest.len());
            let number = &rest[..end];
            // "6.sub(1)"-like member access: the trailing dot is not part of the number.
            let number = number.strip_suffix('.').unwrap_or(number);
            tokens.push(Token::Number(number.to_owned()));
            rest = &rest[number.len()..];
            continue;
        }
        if first.is_alphabetic() || first == '_' {
            let end = rest
                .find(|character: char| !(character.is_alphanumeric() || character == '_'))
                .unwrap_or(rest.len());
            tokens.push(Token::Name(rest[..end].to_owned()));
            rest = &rest[end..];
            continue;
        }
        let operator = OPERATORS
            .into_iter()
            .find(|candidate| rest.starts_with(candidate))
            .ok_or_else(|| Box::new(ExprError::UnexpectedChar(first)))?;
        tokens.push(Token::Op(operator));
        rest = &rest[operator.len()..];
    }
    Ok(tokens)
}

fn parse_number(text: &str) -> Parsed<Value> {
    let digits: String = text.chars().filter(|&character| character != '_').collect();
    if let Some(hex) = digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")) {
        return i64::from_str_radix(hex, 16)
            .map(Value::Long)
            .map_err(|_| Box::new(ExprError::UnexpectedToken(text.to_owned())));
    }
    if digits.contains('.') || digits.contains('e') || digits.contains('E') {
        return digits
            .parse::<f64>()
            .map(Value::Double)
            .map_err(|_| Box::new(ExprError::UnexpectedToken(text.to_owned())));
    }
    digits
        .parse::<i64>()
        .map(Value::Long)
        .map_err(|_| Box::new(ExprError::UnexpectedToken(text.to_owned())))
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    names: Vec<String>,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn take(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.at).cloned();
        if token.is_some() {
            self.at += 1;
        }
        token
    }

    fn eat_operator(&mut self, operator: &str) -> bool {
        if matches!(self.peek(), Some(Token::Op(found)) if *found == operator) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn ternary(&mut self) -> Parsed<Expr> {
        let condition = self.boolean()?;
        if self.eat_operator("?") {
            let yes = self.ternary()?;
            if !self.eat_operator(":") {
                return Err(Box::new(ExprError::UnexpectedEnd));
            }
            let no = self.ternary()?;
            Ok(Expr::Ternary(Box::new(condition), Box::new(yes), Box::new(no)))
        } else {
            Ok(condition)
        }
    }

    fn binary_level(&mut self, operators: &[&'static str], next: fn(&mut Self) -> Parsed<Expr>) -> Parsed<Expr> {
        let mut left = next(self)?;
        while let Some(Token::Op(found)) = self.peek() {
            let Some(found) = operators.iter().find(|candidate| *candidate == found).copied() else {
                break;
            };
            self.at += 1;
            let right = next(self)?;
            left = Expr::Binary(operator(found), Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn boolean(&mut self) -> Parsed<Expr> {
        self.binary_level(&["|", "||"], Self::conjunction)
    }

    fn conjunction(&mut self) -> Parsed<Expr> {
        self.binary_level(&["&", "&&"], Self::equality)
    }

    fn equality(&mut self) -> Parsed<Expr> {
        self.binary_level(&["==", "!=", "<=", ">=", "<", ">"], Self::additive)
    }

    fn additive(&mut self) -> Parsed<Expr> {
        self.binary_level(&["+", "-", "%"], Self::multiplicative)
    }

    fn multiplicative(&mut self) -> Parsed<Expr> {
        self.binary_level(&["*", "/"], Self::power)
    }

    fn power(&mut self) -> Parsed<Expr> {
        self.binary_level(&["^"], Self::unary)
    }

    fn unary(&mut self) -> Parsed<Expr> {
        if self.eat_operator("!") {
            return Ok(Expr::Not(Box::new(self.unary()?)));
        }
        if self.eat_operator("-") {
            return Ok(Expr::Negate(Box::new(self.unary()?)));
        }
        self.postfix()
    }

    fn postfix(&mut self) -> Parsed<Expr> {
        let mut expression = self.primary()?;
        loop {
            if self.eat_operator(".") {
                let Some(Token::Name(member)) = self.take() else {
                    return Err(Box::new(ExprError::UnexpectedEnd));
                };
                if self.eat_operator("(") {
                    if !self.eat_operator(")") {
                        let _argument = self.ternary()?;
                        if !self.eat_operator(")") {
                            return Err(Box::new(ExprError::UnexpectedEnd));
                        }
                    }
                    expression = Expr::Method(Box::new(expression), Rc::from(member.as_str()));
                } else if member == "(string)" {
                    expression = Expr::ToString(Box::new(expression));
                } else if let Expr::Input(name) = expression {
                    expression = member_of(&name, &member)?;
                } else {
                    return Err(Box::new(ExprError::UnexpectedToken(member)));
                }
            } else {
                return Ok(expression);
            }
        }
    }

    fn primary(&mut self) -> Parsed<Expr> {
        match self.take() {
            Some(Token::Number(number)) => Ok(Expr::Const(parse_number(&number)?)),
            Some(Token::Text(text)) => Ok(Expr::Const(Value::str(&text))),
            Some(Token::Op("(")) => {
                // "(string)expr" is written as a cast whose parentheses the tokenizer splits.
                if let Some(Token::Name(name)) = self.peek() {
                    if name == "string"
                        && matches!(self.tokens.get(self.at + 1), Some(Token::Op(")")))
                    {
                        self.at += 2;
                        let inner = self.unary()?;
                        return Ok(Expr::ToString(Box::new(inner)));
                    }
                }
                let inner = self.ternary()?;
                if !self.eat_operator(")") {
                    return Err(Box::new(ExprError::UnexpectedEnd));
                }
                Ok(inner)
            }
            Some(Token::Name(name)) if name == "true" || name == "false" => {
                Ok(Expr::Const(Value::Bool(name == "true")))
            }
            Some(Token::Name(name)) => {
                if self.eat_operator("(") {
                    let function = match name.as_str() {
                        "abs" => Func::Abs,
                        "round" => Func::Round,
                        "floor" => Func::Floor,
                        "ceil" => Func::Ceil,
                        "sign" => Func::Sign,
                        "sqrt" => Func::Sqrt,
                        "log" => Func::Log,
                        "log10" => Func::Log10,
                        "sin" => Func::Sin,
                        "cos" => Func::Cos,
                        "tan" => Func::Tan,
                        "convertColourToArgb" => Func::ConvertColourToArgb,
                        "min" => Func::Min,
                        "max" => Func::Max,
                        "pow" => Func::Pow,
                        "clamp" => Func::Clamp,
                        other => return Err(Box::new(ExprError::UnknownFunction(other.to_owned()))),
                    };
                    let first = self.ternary()?;
                    let expression = if self.eat_operator(",") {
                        let second = self.ternary()?;
                        if self.eat_operator(",") {
                            let third = self.ternary()?;
                            Expr::Call3(function, Box::new(first), Box::new(second), Box::new(third))
                        } else {
                            Expr::Call2(function, Box::new(first), Box::new(second))
                        }
                    } else {
                        Expr::Call(function, Box::new(first))
                    };
                    if !self.eat_operator(")") {
                        return Err(Box::new(ExprError::UnexpectedEnd));
                    }
                    return Ok(expression);
                }
                // Names ignore case, as `NodeVariable` lower-cases them.
                let lower = name.to_ascii_lowercase();
                if let Some(index) = self.names.iter().position(|known| known == &lower) {
                    return Ok(Expr::Var(index));
                }
                Ok(Expr::Input(Rc::from(lower.as_str())))
            }
            token => Err(Box::new(ExprError::UnexpectedToken(format!("{token:?}")))),
        }
    }
}

fn operator(text: &str) -> BinOp {
    match text {
        "+" => BinOp::Add,
        "-" => BinOp::Subtract,
        "*" => BinOp::Multiply,
        "/" => BinOp::Divide,
        "%" => BinOp::Remainder,
        "<" => BinOp::Less,
        "<=" => BinOp::LessEqual,
        ">" => BinOp::Greater,
        ">=" => BinOp::GreaterEqual,
        "==" => BinOp::Equal,
        "!=" => BinOp::NotEqual,
        "&" | "&&" => BinOp::And,
        _ => BinOp::Or,
    }
}

fn member_of(kind: &str, member: &str) -> Parsed<Expr> {
    let kinds = [&FACING, &DYE_COLOUR, &POWER_STAGE];
    let Some(found) = kinds.into_iter().find(|candidate| candidate.name.eq_ignore_ascii_case(kind)) else {
        return Err(Box::new(ExprError::UnknownEnum(kind.to_owned())));
    };
    let index = found
        .members
        .iter()
        .position(|name| name.eq_ignore_ascii_case(member))
        .ok_or_else(|| Box::new(ExprError::UnknownMember(kind.to_owned(), member.to_owned())))?;
    Ok(Expr::Enum(found, index as u8))
}

/// Parse `source` against the model's own variable `names`; other names are host inputs.
pub fn parse(source: &str, names: &[&str]) -> Parsed<Expr> {
    let tokens = tokenize(source)?;
    let mut parser = Parser {
        tokens,
        at: 0,
        names: names.iter().map(|name| name.to_string()).collect(),
    };
    let expression = parser.ternary()?;
    if parser.at != parser.tokens.len() {
        return Err(Box::new(ExprError::UnexpectedToken(format!(
            "{:?}",
            parser.tokens.get(parser.at)
        ))));
    }
    Ok(expression)
}

/// Where an expression reads from: the model's variables by index, host inputs by name.
pub trait Scope {
    fn variable(&self, index: usize) -> Value;
    fn input(&self, name: &str) -> Option<Value>;
}

type Evaluated = Result<Value, ExprError>;

fn arithmetic(operator: BinOp, left: Value, right: Value) -> Evaluated {
    use BinOp::*;
    match (operator, &left, &right) {
        (Add, Value::Str(_), _) | (Add, _, Value::Str(_)) => {
            Ok(Value::str(&format!("{}{}", left.text(), right.text())))
        }
        (Add, _, _) | (Subtract, _, _) | (Multiply, _, _) | (Divide, _, _) | (Remainder, _, _) => {
            if let (Value::Long(a), Value::Long(b)) = (&left, &right) {
                let value = match operator {
                    Add => a.checked_add(*b),
                    Subtract => a.checked_sub(*b),
                    Multiply => a.checked_mul(*b),
                    Divide => a.checked_div(*b),
                    _ => {
                        if *b == 0 {
                            None
                        } else {
                            Some(a.rem_euclid(*b))
                        }
                    }
                };
                return value
                    .map(Value::Long)
                    .ok_or(ExprError::Type("long arithmetic overflow or division by zero".into()));
            }
            let (a, b) = (number(&left)?, number(&right)?);
            let value = match operator {
                Add => a + b,
                Subtract => a - b,
                Multiply => a * b,
                Divide => a / b,
                _ => a % b,
            };
            Ok(Value::Double(value))
        }
        (Less, _, _)
        | (LessEqual, _, _)
        | (Greater, _, _)
        | (GreaterEqual, _, _)
        | (Equal, _, _)
        | (NotEqual, _, _) => {
            let same_kind = match (&left, &right) {
                (Value::Long(_) | Value::Double(_), Value::Long(_) | Value::Double(_)) => true,
                _ => std::mem::discriminant(&left) == std::mem::discriminant(&right),
            };
            if !same_kind {
                return Err(ExprError::Type(format!("cannot compare {} and {}", left.text(), right.text())));
            }
            let order = match (&left, &right) {
                _ if matches!((&left, &right), (Value::Long(_) | Value::Double(_), Value::Long(_) | Value::Double(_))) => {
                    number(&left)?.partial_cmp(&number(&right)?).ok_or_else(|| ExprError::Type("NaN compare".into()))?
                }
                (Value::Str(a), Value::Str(b)) => a.cmp(b),
                (Value::Enum(a_kind, a), Value::Enum(b_kind, b)) if a_kind == b_kind => a.cmp(b),
                (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
                _ => unreachable!("checked above"),
            };
            let answer = match operator {
                Less => order.is_lt(),
                LessEqual => order.is_le(),
                Greater => order.is_gt(),
                GreaterEqual => order.is_ge(),
                Equal => order.is_eq(),
                _ => order.is_ne(),
            };
            Ok(Value::Bool(answer))
        }
        (And, _, _) | (Or, _, _) => {
            let (a, b) = (boolean(&left)?, boolean(&right)?);
            Ok(Value::Bool(if operator == And { a && b } else { a || b }))
        }
    }
}

fn number(value: &Value) -> Result<f64, ExprError> {
    value
        .as_f64()
        .ok_or_else(|| ExprError::Type(format!("{} is not a number", value.text())))
}

fn boolean(value: &Value) -> Result<bool, ExprError> {
    match value {
        Value::Bool(answer) => Ok(*answer),
        // A number or a text is not a boolean unless the game's own string form of one.
        Value::Str(text) if text.eq_ignore_ascii_case("true") => Ok(true),
        Value::Str(text) if text.eq_ignore_ascii_case("false") => Ok(false),
        other => Err(ExprError::Type(format!("{} is not a boolean", other.text()))),
    }
}

/// Dye colour names to their light ARGB, as `ColourUtil.getLightHex` gives them.
const DYE_LIGHT: [u32; 16] = [
    0xe4_e4_e4, 0xea_78_35, 0xd9_43_c6, 0x66_aa_ff, 0xff_d9_1c, 0x39_d5_2e, 0xd9_71_99, 0x7a_7a_7a,
    0xa0_a7_a7, 0x29_97_99, 0x7e_34_bf, 0x25_31_93, 0x89_50_2d, 0x00_7f_0e, 0xbe_2b_27, 0x18_14_14,
];

pub fn evaluate(expression: &Expr, scope: &dyn Scope) -> Evaluated {
    match expression {
        Expr::Const(value) => Ok(value.clone()),
        Expr::Var(index) => Ok(scope.variable(*index)),
        Expr::Input(name) => scope
            .input(name)
            .ok_or_else(|| ExprError::UnknownVariable(name.to_string())),
        Expr::Negate(inner) => match evaluate(inner, scope)? {
            Value::Long(value) => value
 .checked_neg()
                .map(Value::Long)
                .ok_or(ExprError::Type("long negation overflow".into())),
            Value::Double(value) => Ok(Value::Double(-value)),
            other => Err(ExprError::Type(format!("cannot negate {}", other.text()))),
        },
        Expr::Not(inner) => Ok(Value::Bool(!boolean(&evaluate(inner, scope)?)?)),
        Expr::Binary(operator, left, right) => {
            arithmetic(*operator, evaluate(left, scope)?, evaluate(right, scope)?)
        }
        Expr::Ternary(condition, yes, no) => {
            if boolean(&evaluate(condition, scope)?)? {
                evaluate(yes, scope)
            } else {
                evaluate(no, scope)
            }
        }
        Expr::Call(function, argument) => {
            let value = evaluate(argument, scope)?;
            if *function == Func::ConvertColourToArgb {
                // `ExpressionCompat.convertColourToArgb`: a dye colour's light hex, or white.
                let name: &str = match &value {
                    Value::Str(name) => name,
                    Value::Enum(kind, index) => kind.members[*index as usize],
                    other => return Err(ExprError::Type(format!("{} is not a colour", other.text()))),
                };
                return Ok(Value::Long(match DYE_COLOUR
                    .members
                    .iter()
                    .position(|member| member.eq_ignore_ascii_case(name.as_ref()))
                {
                    Some(index) => 0xff_00_00_00 | DYE_LIGHT[index] as i64,
                    None => 0xff_ff_ff_ff,
                }));
            }
            let number = number(&value)?;
            Ok(match function {
                Func::Abs => {
                    if let Value::Long(value) = value {
                        Value::Long(value.abs())
                    } else {
                        Value::Double(number.abs())
                    }
                }
                Func::Round => Value::Long(number.round() as i64),
                Func::Floor => Value::Long(number.floor() as i64),
                Func::Ceil => Value::Long(number.ceil() as i64),
                Func::Sign => Value::Long(number.signum() as i64),
                Func::Sqrt => Value::Double(number.sqrt()),
                Func::Log => Value::Double(number.ln()),
                Func::Log10 => Value::Double(number.log10()),
                Func::Sin => Value::Double(number.to_radians().sin()),
                Func::Cos => Value::Double(number.to_radians().cos()),
                Func::Tan => Value::Double(number.to_radians().tan()),
                Func::ConvertColourToArgb => {
                    unreachable!("handled before, it takes a colour name")
                }
                Func::Min | Func::Max | Func::Pow | Func::Clamp => {
                    return Err(ExprError::Type(format!("{function:?} needs more arguments")))
                }
            })
        }
        Expr::Call2(function, first, second) => {
            let (a, b) = (
                evaluate(first, scope)?,
                evaluate(second, scope)?,
            );
            Ok(match (function, &a, &b) {
                (Func::Min, Value::Long(a), Value::Long(b)) => Value::Long(*a.min(b)),
                (Func::Max, Value::Long(a), Value::Long(b)) => Value::Long(*a.max(b)),
                (Func::Min, _, _) => Value::Double(number(&a)?.min(number(&b)?)),
                (Func::Max, _, _) => Value::Double(number(&a)?.max(number(&b)?)),
                (Func::Pow, _, _) => Value::Double(number(&a)?.powf(number(&b)?)),
                _ => return Err(ExprError::Type(format!("{function:?} takes other arguments"))),
            })
        }
        Expr::Call3(Func::Clamp, value, low, high) => {
            let (value, low, high) = (
                evaluate(value, scope)?,
                evaluate(low, scope)?,
                evaluate(high, scope)?,
            );
            if let (Value::Long(value), Value::Long(low), Value::Long(high)) = (&value, &low, &high) {
                Ok(Value::Long((*value).min(*high).max(*low)))
            } else {
                let value = number(&value)?;
                Ok(Value::Double(value.min(number(&high)?).max(number(&low)?)))
            }
        }
        Expr::Call3(..) => Err(ExprError::Type("unknown three-argument call".into())),
        Expr::Enum(kind, index) => Ok(Value::Enum(kind, *index)),
        Expr::Method(inner, method) => match evaluate(inner, scope)? {
            Value::Enum(kind, index) if method.as_ref() == "getOpposite" => {
                let opposed = match kind.name {
                    "Facing" => Some(index ^ 1),
                    _ => None,
                };
                opposed
                    .map(|index| Value::Enum(kind, index))
                    .ok_or_else(|| ExprError::UnknownMember(kind.name.to_string(), method.to_string()))
            }
            other => Err(ExprError::Type(format!("no method {method} on {}", other.text()))),
        },
        Expr::ToString(inner) => {
            let value = evaluate(inner, scope)?;
            Ok(Value::str(&value.text()))
        }
    }
}
