//! A small arithmetic expression language for deriving attributes: `sqrt(vx^2 + vy^2)`,
//! `pressure / 1000`, `` `v magnitude` * 2 ``. Names of attributes with spaces go in backticks.

use crate::tensor::{q_criterion, von_mises};

/// A parsed expression. Evaluate it over whole columns with [`Expr::eval_columns`].
#[derive(Clone, Debug)]
pub struct Expr {
    root: Node,
    vars: Vec<String>,
    tensors: Vec<TensorUse>,
}

/// A tensor an expression computes with.
#[derive(Clone, Debug, PartialEq)]
pub struct TensorUse {
    pub name: String,
    /// The function it is given to.
    pub function: &'static str,
    /// All 9 components are needed, not only the 6 of a symmetric one.
    pub full: bool,
}

#[derive(Clone, Debug)]
enum Node {
    Num(f32),
    Var(usize),
    Neg(Box<Node>),
    Bin(char, Box<Node>, Box<Node>),
    Call(Func, Vec<Node>),
    /// A function of a whole tensor, which is named by its place among those the expression uses.
    Tensor(Func, usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Func {
    Sqrt,
    Cbrt,
    Abs,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Atan2,
    Sinh,
    Cosh,
    Tanh,
    Exp,
    Ln,
    Log2,
    Log10,
    Floor,
    Ceil,
    Round,
    Fract,
    Pow,
    Min,
    Max,
    Sign,
    Clamp,
    Step,
    Hypot,
    Mag,
    Mix,
    If,
    Radians,
    Degrees,
    VonMises,
    QCriterion,
}

struct FuncDef {
    name: &'static str,
    f: Func,
    arity: usize,
    group: &'static str,
    help: &'static str,
}

const fn def(name: &'static str, f: Func, arity: usize, group: &'static str, help: &'static str) -> FuncDef {
    FuncDef { name, f, arity, group, help }
}

const FUNCS: &[FuncDef] = &[
    def("abs", Func::Abs, 1, "Arithmetic", "abs(a): absolute value"),
    def("sign", Func::Sign, 1, "Arithmetic", "sign(a): -1, 0 or 1"),
    def("min", Func::Min, 2, "Arithmetic", "min(a, b): the smaller of two values"),
    def("max", Func::Max, 2, "Arithmetic", "max(a, b): the larger of two values"),
    def("clamp", Func::Clamp, 3, "Arithmetic", "clamp(a, lo, hi): a limited to the range lo .. hi"),
    def("sqrt", Func::Sqrt, 1, "Powers and logarithms", "sqrt(a): square root"),
    def("cbrt", Func::Cbrt, 1, "Powers and logarithms", "cbrt(a): cube root"),
    def("pow", Func::Pow, 2, "Powers and logarithms", "pow(a, b): a to the power b (same as a ^ b)"),
    def("exp", Func::Exp, 1, "Powers and logarithms", "exp(a): e to the power a"),
    def("ln", Func::Ln, 1, "Powers and logarithms", "ln(a): natural logarithm"),
    def("log2", Func::Log2, 1, "Powers and logarithms", "log2(a): logarithm base 2"),
    def("log10", Func::Log10, 1, "Powers and logarithms", "log10(a): logarithm base 10"),
    def("sin", Func::Sin, 1, "Trigonometry", "sin(a): sine of an angle in radians"),
    def("cos", Func::Cos, 1, "Trigonometry", "cos(a): cosine of an angle in radians"),
    def("tan", Func::Tan, 1, "Trigonometry", "tan(a): tangent of an angle in radians"),
    def("asin", Func::Asin, 1, "Trigonometry", "asin(a): inverse sine, in radians"),
    def("acos", Func::Acos, 1, "Trigonometry", "acos(a): inverse cosine, in radians"),
    def("atan", Func::Atan, 1, "Trigonometry", "atan(a): inverse tangent, in radians"),
    def("atan2", Func::Atan2, 2, "Trigonometry", "atan2(y, x): the angle of the point (x, y), in radians"),
    def("sinh", Func::Sinh, 1, "Trigonometry", "sinh(a): hyperbolic sine"),
    def("cosh", Func::Cosh, 1, "Trigonometry", "cosh(a): hyperbolic cosine"),
    def("tanh", Func::Tanh, 1, "Trigonometry", "tanh(a): hyperbolic tangent"),
    def("radians", Func::Radians, 1, "Trigonometry", "radians(a): degrees to radians"),
    def("degrees", Func::Degrees, 1, "Trigonometry", "degrees(a): radians to degrees"),
    def("floor", Func::Floor, 1, "Rounding", "floor(a): round down"),
    def("ceil", Func::Ceil, 1, "Rounding", "ceil(a): round up"),
    def("round", Func::Round, 1, "Rounding", "round(a): round to the nearest whole number"),
    def("fract", Func::Fract, 1, "Rounding", "fract(a): the part after the decimal point"),
    def("mag", Func::Mag, 3, "Vectors and choices", "mag(x, y, z): the length of a vector, e.g. mag(vx, vy, vz)"),
    def("hypot", Func::Hypot, 2, "Vectors and choices", "hypot(a, b): sqrt(a^2 + b^2)"),
    def("if", Func::If, 3, "Vectors and choices", "if(test, a, b): a where the test holds (is not 0), otherwise b. Tests: a > b, a <= b, a == b ..."),
    def("mix", Func::Mix, 3, "Vectors and choices", "mix(a, b, t): a + (b - a) * t"),
    def("step", Func::Step, 2, "Vectors and choices", "step(edge, a): 1 where a is at least edge, otherwise 0"),
    def(
        "von_mises",
        Func::VonMises,
        1,
        "Tensors",
        "von_mises(stress): the von Mises stress of a stress tensor, kept as stress_xx, stress_yy, ... or stress_0 ... stress_5",
    ),
    def(
        "q_criterion",
        Func::QCriterion,
        1,
        "Tensors",
        "q_criterion(grad): the Q-criterion of a velocity gradient with all 9 components, grad_xx, grad_xy, ... or grad_0 ... grad_8",
    ),
];

/// A function the calculator offers, for listing in the interface.
#[derive(Clone, Copy, Debug)]
pub struct FunctionInfo {
    pub name: &'static str,
    /// How many arguments it takes.
    pub arity: usize,
    /// Heading to list it under.
    pub group: &'static str,
    /// One line: how to call it and what it does.
    pub help: &'static str,
}

/// All functions, in the order they are listed.
pub fn functions() -> Vec<FunctionInfo> {
    FUNCS.iter().map(|f| FunctionInfo { name: f.name, arity: f.arity, group: f.group, help: f.help }).collect()
}

/// Named constants: name, value, description.
pub const CONSTANTS: [(&str, f32, &str); 2] = [("pi", std::f32::consts::PI, "pi, 3.14159…"), ("e", std::f32::consts::E, "e, 2.71828…")];

/// The operators, loosest binding last: symbol and what it does.
pub const OPERATORS: [(&str, &str); 13] = [
    ("+", "add"),
    ("-", "subtract (or negate)"),
    ("*", "multiply"),
    ("/", "divide"),
    ("%", "remainder of a division"),
    ("^", "power"),
    ("<", "less than: 1 where true, else 0"),
    ("<=", "less than or equal"),
    (">", "greater than"),
    (">=", "greater than or equal"),
    ("==", "equal"),
    ("!=", "not equal"),
    ("( )", "group, and the brackets of a function call"),
];

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f32),
    Ident(String),
    Op(char),
    Cmp(char),
    LParen,
    RParen,
    Comma,
}

fn tokenize(src: &str) -> Result<Vec<Tok>, String> {
    let cs: Vec<char> = src.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        match c {
            c if c.is_whitespace() => i += 1,
            '+' | '-' | '*' | '/' | '^' | '%' => {
                out.push(Tok::Op(c));
                i += 1;
            }
            '<' | '>' | '=' | '!' => {
                // Comparisons: < <= > >= == !=, each stored as one letter (see `eval`).
                let with_eq = cs.get(i + 1) == Some(&'=');
                let code = match (c, with_eq) {
                    ('<', false) => '<',
                    ('<', true) => 'l',
                    ('>', false) => '>',
                    ('>', true) => 'g',
                    ('=', true) => '=',
                    ('!', true) => '!',
                    _ => return Err(format!("unexpected character '{c}' (did you mean {c}=?)")),
                };
                out.push(Tok::Cmp(code));
                i += if with_eq { 2 } else { 1 };
            }
            '(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            ')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            ',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            '`' => {
                let end = cs[i + 1..].iter().position(|&c| c == '`').ok_or("missing closing ` ")?;
                let name: String = cs[i + 1..i + 1 + end].iter().collect();
                if name.trim().is_empty() {
                    return Err("empty name between backticks".into());
                }
                out.push(Tok::Ident(name));
                i += end + 2;
            }
            c if c.is_ascii_digit() || c == '.' => {
                let start = i;
                while i < cs.len() && (cs[i].is_ascii_digit() || cs[i] == '.') {
                    i += 1;
                }
                // Exponent: e or E, an optional sign, digits.
                if i < cs.len() && (cs[i] == 'e' || cs[i] == 'E') {
                    let mut j = i + 1;
                    if j < cs.len() && (cs[j] == '+' || cs[j] == '-') {
                        j += 1;
                    }
                    if j < cs.len() && cs[j].is_ascii_digit() {
                        while j < cs.len() && cs[j].is_ascii_digit() {
                            j += 1;
                        }
                        i = j;
                    }
                }
                let text: String = cs[start..i].iter().collect();
                out.push(Tok::Num(text.parse().map_err(|_| format!("bad number {text}"))?));
            }
            c if c.is_alphabetic() || c == '_' => {
                let start = i;
                while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_' || cs[i] == '.') {
                    i += 1;
                }
                out.push(Tok::Ident(cs[start..i].iter().collect()));
            }
            other => return Err(format!("unexpected character '{other}'")),
        }
    }
    Ok(out)
}

/// The longest expression (in tokens) and the deepest nesting (of brackets and signs) that are read: the parser and the
/// evaluation recurse as deep as the expression does, and an expression may come from a file.
const MAX_TOKENS: usize = 2000;
const MAX_DEPTH: usize = 100;

struct Parser {
    depth: usize,
    toks: Vec<Tok>,
    pos: usize,
    vars: Vec<String>,
    tensors: Vec<TensorUse>,
}

impl Parser {
    /// Go one level deeper, `f` being what is read there.
    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, String>) -> Result<T, String> {
        if self.depth >= MAX_DEPTH {
            return Err("the expression is nested too deeply".into());
        }
        self.depth += 1;
        let r = f(self);
        self.depth -= 1;
        r
    }

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        self.pos += 1;
        t
    }

    // a comparison of two sums, the loosest level: `a + 1 < b`
    fn compare(&mut self) -> Result<Node, String> {
        let left = self.expr()?;
        if let Some(Tok::Cmp(op)) = self.peek().cloned() {
            self.pos += 1;
            return Ok(Node::Bin(op, Box::new(left), Box::new(self.expr()?)));
        }
        Ok(left)
    }

    fn expr(&mut self) -> Result<Node, String> {
        let mut left = self.term()?;
        while let Some(Tok::Op(op @ ('+' | '-'))) = self.peek().cloned() {
            self.pos += 1;
            left = Node::Bin(op, Box::new(left), Box::new(self.term()?));
        }
        Ok(left)
    }

    fn term(&mut self) -> Result<Node, String> {
        let mut left = self.unary()?;
        while let Some(Tok::Op(op @ ('*' | '/' | '%'))) = self.peek().cloned() {
            self.pos += 1;
            left = Node::Bin(op, Box::new(left), Box::new(self.unary()?));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Node, String> {
        match self.peek() {
            Some(Tok::Op('-')) => {
                self.pos += 1;
                Ok(Node::Neg(Box::new(self.nested(Self::unary)?)))
            }
            Some(Tok::Op('+')) => {
                self.pos += 1;
                self.nested(Self::unary)
            }
            _ => self.power(),
        }
    }

    // `^` binds tighter than unary minus and groups to the right: -2^2 = -4, 2^3^2 = 2^9.
    fn power(&mut self) -> Result<Node, String> {
        let base = self.atom()?;
        if let Some(Tok::Op('^')) = self.peek() {
            self.pos += 1;
            return Ok(Node::Bin('^', Box::new(base), Box::new(self.nested(Self::unary)?)));
        }
        Ok(base)
    }

    fn atom(&mut self) -> Result<Node, String> {
        match self.next() {
            Some(Tok::Num(v)) => Ok(Node::Num(v)),
            Some(Tok::LParen) => {
                let e = self.nested(Self::compare)?;
                match self.next() {
                    Some(Tok::RParen) => Ok(e),
                    _ => Err("missing )".into()),
                }
            }
            Some(Tok::Ident(name)) => {
                if self.peek() == Some(&Tok::LParen) {
                    let FuncDef { name: function, f, arity, .. } = *FUNCS.iter().find(|f| f.name == name).ok_or_else(|| format!("unknown function {name}"))?;
                    self.pos += 1;
                    // These take the name of a tensor rather than a value.
                    if matches!(f, Func::VonMises | Func::QCriterion) {
                        let (Some(Tok::Ident(tensor)), Some(Tok::RParen)) = (self.next(), self.next()) else {
                            return Err(format!("{name} takes the name of a tensor, e.g. {name}(stress)"));
                        };
                        let used = TensorUse { name: tensor, function, full: f == Func::QCriterion };
                        let i = self.tensors.iter().position(|t| *t == used).unwrap_or_else(|| {
                            self.tensors.push(used);
                            self.tensors.len() - 1
                        });
                        return Ok(Node::Tensor(f, i));
                    }
                    let mut args = vec![];
                    if self.peek() == Some(&Tok::RParen) {
                        self.pos += 1;
                    } else {
                        loop {
                            args.push(self.nested(Self::compare)?);
                            match self.next() {
                                Some(Tok::Comma) => {}
                                Some(Tok::RParen) => break,
                                _ => return Err(format!("missing ) after the arguments of {name}")),
                            }
                        }
                    }
                    if args.len() != arity {
                        return Err(format!("{name} takes {arity} argument(s), got {}", args.len()));
                    }
                    return Ok(Node::Call(f, args));
                }
                match CONSTANTS.iter().find(|c| c.0 == name) {
                    Some(c) => Ok(Node::Num(c.1)),
                    None => {
                        let i = self.vars.iter().position(|v| *v == name).unwrap_or_else(|| {
                            self.vars.push(name);
                            self.vars.len() - 1
                        });
                        Ok(Node::Var(i))
                    }
                }
            }
            Some(Tok::Op(c)) | Some(Tok::Cmp(c)) => Err(format!(
                "unexpected '{}'",
                match c {
                    'l' => "<=".into(),
                    'g' => ">=".into(),
                    '=' => "==".into(),
                    '!' => "!=".into(),
                    c => c.to_string(),
                }
            )),
            Some(Tok::RParen) => Err("unexpected )".into()),
            Some(Tok::Comma) => Err("unexpected ,".into()),
            None => Err("the expression ends too early".into()),
        }
    }
}

impl Expr {
    pub fn parse(src: &str) -> Result<Expr, String> {
        let toks = tokenize(src)?;
        if toks.is_empty() {
            return Err("the expression is empty".into());
        }
        if toks.len() > MAX_TOKENS {
            return Err("the expression is too long".into());
        }
        let mut p = Parser { depth: 0, toks, pos: 0, vars: vec![], tensors: vec![] };
        let root = p.compare()?;
        if p.pos < p.toks.len() {
            return Err("unexpected text after the expression".into());
        }
        Ok(Expr { root, vars: p.vars, tensors: p.tensors })
    }

    /// The names the expression uses (attributes and coordinates), in order of first use.
    pub fn variables(&self) -> &[String] {
        &self.vars
    }

    /// The tensors it computes with, in order of first use.
    pub fn tensors(&self) -> &[TensorUse] {
        &self.tensors
    }

    /// Evaluate for `n` elements; `columns[i]` holds the values of `variables()[i]`. For expressions without
    /// tensors; see [`Expr::eval_with_tensors`].
    pub fn eval_columns(&self, columns: &[&[f32]], n: usize) -> Vec<f32> {
        self.eval_with_tensors(columns, &[], n)
    }

    /// Like [`Expr::eval_columns`], with `tensors[k]` holding the 9 components of `tensors()[k]`, row by row.
    pub fn eval_with_tensors(&self, columns: &[&[f32]], tensors: &[[&[f32]; 9]], n: usize) -> Vec<f32> {
        (0..n).map(|i| eval(&self.root, columns, tensors, i)).collect()
    }
}

fn eval(node: &Node, cols: &[&[f32]], tensors: &[[&[f32]; 9]], i: usize) -> f32 {
    match node {
        Node::Num(v) => *v,
        Node::Var(k) => cols[*k][i],
        Node::Neg(a) => -eval(a, cols, tensors, i),
        Node::Tensor(f, k) => {
            let t = std::array::from_fn(|c| tensors[*k][c][i]);
            if *f == Func::VonMises { von_mises(t) } else { q_criterion(t) }
        }
        Node::Bin(op, a, b) => {
            let (a, b) = (eval(a, cols, tensors, i), eval(b, cols, tensors, i));
            let flag = |t: bool| if t { 1.0 } else { 0.0 };
            match op {
                '+' => a + b,
                '-' => a - b,
                '*' => a * b,
                '/' => a / b,
                '%' => a % b,
                '<' => flag(a < b),
                'l' => flag(a <= b),
                '>' => flag(a > b),
                'g' => flag(a >= b),
                '=' => flag(a == b),
                '!' => flag(a != b),
                _ => a.powf(b),
            }
        }
        Node::Call(f, args) => {
            // (Each argument once: a function that uses one twice must not make a nest of them take 2^depth.)
            let mut values = [0.0f32; 3];
            for (v, arg) in values.iter_mut().zip(args) {
                *v = eval(arg, cols, tensors, i);
            }
            let a = |k: usize| values[k];
            match f {
                Func::Sqrt => a(0).sqrt(),
                Func::Abs => a(0).abs(),
                Func::Sin => a(0).sin(),
                Func::Cos => a(0).cos(),
                Func::Tan => a(0).tan(),
                Func::Asin => a(0).asin(),
                Func::Acos => a(0).acos(),
                Func::Atan => a(0).atan(),
                Func::Atan2 => a(0).atan2(a(1)),
                Func::Exp => a(0).exp(),
                Func::Ln => a(0).ln(),
                Func::Log10 => a(0).log10(),
                Func::Floor => a(0).floor(),
                Func::Ceil => a(0).ceil(),
                Func::Round => a(0).round(),
                Func::Pow => a(0).powf(a(1)),
                Func::Min => a(0).min(a(1)),
                Func::Max => a(0).max(a(1)),
                Func::Sign => {
                    if a(0) == 0.0 {
                        0.0
                    } else {
                        a(0).signum()
                    }
                }
                Func::Clamp => a(0).clamp(a(1).min(a(2)), a(1).max(a(2))),
                Func::Step => {
                    if a(1) >= a(0) {
                        1.0
                    } else {
                        0.0
                    }
                }
                Func::Hypot => a(0).hypot(a(1)),
                Func::Cbrt => a(0).cbrt(),
                Func::Sinh => a(0).sinh(),
                Func::Cosh => a(0).cosh(),
                Func::Tanh => a(0).tanh(),
                Func::Log2 => a(0).log2(),
                Func::Fract => a(0) - a(0).floor(),
                Func::Radians => a(0).to_radians(),
                Func::Degrees => a(0).to_degrees(),
                Func::Mag => (a(0) * a(0) + a(1) * a(1) + a(2) * a(2)).sqrt(),
                Func::Mix => a(0) + (a(1) - a(0)) * a(2),
                Func::If => {
                    if a(0) != 0.0 {
                        a(1)
                    } else {
                        a(2)
                    }
                }
                // (Parsed as `Node::Tensor`.)
                Func::VonMises | Func::QCriterion => f32::NAN,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_calls_that_use_an_argument_twice_do_not_take_exponential_time() {
        // Found by fuzzing: `sign`, `fract`, `clamp` and others read an argument more than once.
        for f in ["sign(", "fract(", "mix(1, 2, ", "clamp(1, 2, ", "step(1, ", "mag(1, 2, "] {
            let text = format!("{}1{}", f.repeat(40), ")".repeat(40));
            let started = std::time::Instant::now();
            if let Ok(e) = Expr::parse(&text) {
                let _ = e.eval_columns(&[], 1);
            }
            assert!(started.elapsed().as_secs() < 2, "{f}: {:?}", started.elapsed());
        }
    }

    #[test]
    fn tensor_functions_take_the_name_of_a_tensor() {
        let e = Expr::parse("von_mises(`my stress`) / 2 + q_criterion(g) - von_mises(`my stress`) + p").unwrap();
        assert_eq!(e.variables(), ["p".to_string()]);
        assert_eq!(
            e.tensors().iter().map(|t| (t.name.as_str(), t.function, t.full)).collect::<Vec<_>>(),
            [("my stress", "von_mises", false), ("g", "q_criterion", true)]
        );
        // A pull of 4 in x, and a solid-body turn with rate 1.
        let (zero, one, minus, four, p) = ([0.0f32], [1.0f32], [-1.0f32], [4.0f32], [10.0f32]);
        let stress: [&[f32]; 9] = [&four, &zero, &zero, &zero, &zero, &zero, &zero, &zero, &zero];
        let g: [&[f32]; 9] = [&zero, &minus, &zero, &one, &zero, &zero, &zero, &zero, &zero];
        assert_eq!(e.eval_with_tensors(&[&p], &[stress, g], 1), vec![4.0 / 2.0 + 1.0 - 4.0 + 10.0]);
        for bad in ["von_mises(1 + 2)", "von_mises()", "q_criterion(a, b)", "von_mises(s + t)"] {
            assert!(Expr::parse(bad).unwrap_err().contains("name of a tensor"), "{bad}");
        }
    }

    fn run(src: &str, cols: &[(&str, &[f32])]) -> Result<Vec<f32>, String> {
        let e = Expr::parse(src)?;
        let data: Vec<&[f32]> =
            e.variables().iter().map(|v| cols.iter().find(|c| c.0 == v).map(|c| c.1).ok_or(format!("unknown {v}"))).collect::<Result<_, _>>()?;
        Ok(e.eval_columns(&data, cols.first().map_or(1, |c| c.1.len())))
    }

    #[test]
    fn arithmetic_follows_the_usual_precedence() {
        let one = |s: &str| run(s, &[]).unwrap()[0];
        assert_eq!(one("1 + 2 * 3"), 7.0);
        assert_eq!(one("(1 + 2) * 3"), 9.0);
        assert_eq!(one("-2 ^ 2"), -4.0);
        assert_eq!(one("2 ^ 3 ^ 2"), 512.0);
        assert_eq!(one("10 - 4 - 3"), 3.0);
        assert_eq!(one("2 * -3"), -6.0);
        assert_eq!(one("7 % 4"), 3.0);
        assert!((one("1.5e1 + .5") - 15.5).abs() < 1e-6);
        assert!((one("2 * pi") - std::f32::consts::TAU).abs() < 1e-6);
    }

    #[test]
    fn variables_are_columns_and_functions_work() {
        let vx: &[f32] = &[3.0, 0.0, -5.0];
        let vy: &[f32] = &[4.0, 0.0, 12.0];
        assert_eq!(run("sqrt(vx^2 + vy^2)", &[("vx", vx), ("vy", vy)]).unwrap(), vec![5.0, 0.0, 13.0]);
        assert_eq!(run("max(vx, 0) + abs(vy)", &[("vx", vx), ("vy", vy)]).unwrap(), vec![7.0, 0.0, 12.0]);
        assert_eq!(run("clamp(vx, -1, 1)", &[("vx", vx)]).unwrap(), vec![1.0, 0.0, -1.0]);
        assert_eq!(run("`v magnitude` * 2", &[("v magnitude", vx)]).unwrap(), vec![6.0, 0.0, -10.0]);
        assert_eq!(run("force.x + force_y", &[("force.x", vx), ("force_y", vy)]).unwrap(), vec![7.0, 0.0, 7.0]);
        let e = Expr::parse("a + b * a").unwrap();
        assert_eq!(e.variables(), ["a", "b"], "each name once, in order of first use");
        // Division by zero is infinite like in any float arithmetic.
        assert!(run("1 / vx", &[("vx", vx)]).unwrap()[1].is_infinite());
    }

    #[test]
    fn comparisons_and_choices() {
        let one = |s: &str| run(s, &[]).unwrap()[0];
        assert_eq!((one("1 < 2"), one("2 < 1"), one("2 <= 2"), one("3 > 2"), one("2 >= 3"), one("2 == 2"), one("2 != 2")), (1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0));
        assert_eq!(one("1 + 1 < 1 + 2"), 1.0, "sums bind tighter than comparisons");
        assert_eq!(one("if(3 > 2, 10, 20)"), 10.0);
        assert_eq!(one("if(0, 10, 20) + 1"), 21.0);
        assert_eq!(one("(1 < 2) * 5"), 5.0, "a test is 1 or 0, so it can mask");
        let v: &[f32] = &[1.0, 5.0, 9.0];
        assert_eq!(run("if(v > 4, v, 0)", &[("v", v)]).unwrap(), vec![0.0, 5.0, 9.0]);
        assert_eq!(run("mag(v, v, v) > 8", &[("v", v)]).unwrap(), vec![0.0, 1.0, 1.0]);
        assert!(Expr::parse("a = 1").unwrap_err().contains("=="), "a single = is not a test");
        assert!(Expr::parse("1 < 2 < 3").unwrap_err().contains("after the expression"), "tests do not chain");
    }

    #[test]
    fn every_listed_function_constant_and_operator_works() {
        // Each function can be called with exactly its arity, and gives a number for a harmless input.
        for f in functions() {
            assert!(f.help.starts_with(f.name), "the help of {} says how to call it", f.name);
            // (Those of tensors take a name, which has its own test.)
            if f.group == "Tensors" {
                continue;
            }
            let args = vec!["0.5"; f.arity].join(", ");
            let value = run(&format!("{}({args})", f.name), &[]).unwrap_or_else(|e| panic!("{}: {e}", f.name))[0];
            assert!(value.is_finite(), "{} gave {value}", f.name);
            assert!(run(&format!("{}({})", f.name, vec!["1"; f.arity + 1].join(",")), &[]).is_err(), "{} refuses one argument too many", f.name);
        }
        for (name, value, _) in CONSTANTS {
            assert_eq!(run(name, &[]).unwrap()[0], value);
        }
        assert_eq!(OPERATORS.len(), 13);
        for (op, _) in OPERATORS.iter().filter(|o| o.0 != "( )") {
            assert!(Expr::parse(&format!("2 {op} 1")).is_ok(), "operator {op}");
        }
        // Spot checks of the newer functions.
        let one = |s: &str| run(s, &[]).unwrap()[0];
        assert!((one("cbrt(27)") - 3.0).abs() < 1e-5 && (one("log2(8)") - 3.0).abs() < 1e-5 && (one("fract(2.75)") - 0.75).abs() < 1e-6);
        assert!((one("degrees(pi)") - 180.0).abs() < 1e-3 && (one("radians(180)") - std::f32::consts::PI).abs() < 1e-5);
        assert_eq!((one("mag(3, 4, 12)"), one("mix(10, 20, 0.25)")), (13.0, 12.5));
        // The groups are listed together, in order.
        let groups: Vec<_> = functions().iter().map(|f| f.group).collect();
        let mut seen = vec![];
        for g in &groups {
            if seen.last() != Some(g) {
                assert!(!seen.contains(g), "{g} is split up");
                seen.push(g);
            }
        }
    }

    #[test]
    fn bad_expressions_say_what_is_wrong() {
        for (src, needle) in [
            ("", "empty"),
            ("1 +", "too early"),
            ("(1 + 2", "missing )"),
            ("1 2", "after the expression"),
            ("foo(1)", "unknown function"),
            ("sqrt(1, 2)", "takes 1"),
            ("1 $ 2", "unexpected character"),
            ("`abc", "closing"),
            ("* 3", "unexpected '*'"),
        ] {
            let err = Expr::parse(src).unwrap_err();
            assert!(err.contains(needle), "{src:?}: {err}");
        }
    }

    #[test]
    fn an_expression_that_is_too_deep_or_too_long_is_an_error_not_a_stack_overflow() {
        let deep = format!("{}1{}", "(".repeat(150), ")".repeat(150));
        assert!(Expr::parse(&deep).unwrap_err().contains("too deeply"));
        assert!(Expr::parse(&format!("{}1", "-".repeat(150))).unwrap_err().contains("too deeply"));
        assert!(Expr::parse(&format!("{}1{}", "sin(".repeat(150), ")".repeat(150))).unwrap_err().contains("too deeply"));
        // (And far deeper than that is stopped before it is read.)
        assert!(Expr::parse(&format!("{}1", "(".repeat(100_000))).is_err());
        assert!(Expr::parse(&vec!["1"; 5000].join("+")).unwrap_err().contains("too long"));
        // What people write is far below the limits.
        assert!(Expr::parse(&format!("{}1{}", "(".repeat(50), ")".repeat(50))).is_ok());
        assert!(Expr::parse(&vec!["x"; 500].join("+")).is_ok());
    }
}
