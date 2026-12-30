//! The small expression language used by skins.
//!
//! `cpu * 2.4 + 10`, `playing ? "pause" : "play"`, `min(w, h) / 2`, `alpha(accent, 0.4)`.

use crate::gfx::Col;

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    N(f64),
    S(String),
}

impl Val {
    pub fn num(&self) -> f64 {
        match self {
            Val::N(n) => *n,
            Val::S(s) => s.trim().parse().unwrap_or(0.0),
        }
    }
    pub fn truthy(&self) -> bool {
        match self {
            Val::N(n) => *n != 0.0,
            Val::S(s) => !s.is_empty() && s != "0" && s != "false",
        }
    }
    pub fn text(&self) -> String {
        match self {
            Val::S(s) => s.clone(),
            Val::N(n) => {
                if (n - n.round()).abs() < 1e-6 {
                    format!("{}", n.round() as i64)
                } else {
                    let s = format!("{n:.2}");
                    s.trim_end_matches('0').trim_end_matches('.').to_string()
                }
            }
        }
    }
}

pub trait Env {
    fn get(&self, name: &str) -> Option<Val>;
    /// Functions that need live data, such as `band(i, n)`.
    fn call(&self, _name: &str, _args: &[Val]) -> Option<Val> {
        None
    }
}

#[derive(Clone, Debug)]
pub enum Expr {
    Lit(Val),
    Var(String),
    Call(String, Vec<Expr>),
    Un(char, Box<Expr>),
    Bin(&'static str, Box<Expr>, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    N(f64),
    S(String),
    Id(String),
    Op(&'static str),
}

const OPS: &[&str] = &[
    "<=", ">=", "==", "!=", "&&", "||", "+", "-", "*", "/", "%", "(", ")", ",", "?", ":", "<", ">", "!", "^",
];

fn lex(s: &str) -> Result<Vec<Tok>, String> {
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut out = vec![];
    'next: while i < b.len() {
        let c = b[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || (c == '.' && b.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let st = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == '.') {
                i += 1;
            }
            let t: String = b[st..i].iter().collect();
            out.push(Tok::N(t.parse().map_err(|_| format!("bad number '{t}'"))?));
        } else if c == '\'' || c == '"' {
            let st = i + 1;
            i = st;
            while i < b.len() && b[i] != c {
                i += 1;
            }
            if i >= b.len() {
                return Err("text is missing its closing quote".into());
            }
            out.push(Tok::S(b[st..i].iter().collect()));
            i += 1;
        } else if c.is_alphabetic() || c == '_' {
            let st = i;
            while i < b.len() && (b[i].is_alphanumeric() || b[i] == '_' || b[i] == '.') {
                i += 1;
            }
            out.push(Tok::Id(b[st..i].iter().collect()));
        } else {
            for op in OPS {
                let n = op.chars().count();
                if i + n <= b.len() && b[i..i + n].iter().copied().eq(op.chars()) {
                    out.push(Tok::Op(op));
                    i += n;
                    continue 'next;
                }
            }
            return Err(format!("unexpected '{c}'"));
        }
    }
    Ok(out)
}

struct P {
    t: Vec<Tok>,
    i: usize,
    depth: usize,
}

impl P {
    fn op(&mut self, o: &str) -> bool {
        if matches!(self.t.get(self.i), Some(Tok::Op(x)) if *x == o) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn tern(&mut self) -> Result<Expr, String> {
        self.depth += 1;
        if self.depth > 60 {
            return Err("nested too deeply".into());
        }
        let c = self.bin(0)?;
        let r = if self.op("?") {
            let a = self.tern()?;
            if !self.op(":") {
                return Err("expected ':'".into());
            }
            Expr::If(c.into(), a.into(), self.tern()?.into())
        } else {
            c
        };
        self.depth -= 1;
        Ok(r)
    }
    fn bin(&mut self, lv: usize) -> Result<Expr, String> {
        const LV: &[&[&str]] =
            &[&["||"], &["&&"], &["==", "!="], &["<=", ">=", "<", ">"], &["+", "-"], &["*", "/", "%"], &["^"]];
        if lv == LV.len() {
            return self.unary();
        }
        let mut l = self.bin(lv + 1)?;
        'o: loop {
            for o in LV[lv] {
                if self.op(o) {
                    let r = self.bin(lv + 1)?;
                    l = Expr::Bin(o, l.into(), r.into());
                    continue 'o;
                }
            }
            return Ok(l);
        }
    }
    fn unary(&mut self) -> Result<Expr, String> {
        if self.op("-") {
            return Ok(Expr::Un('-', self.unary()?.into()));
        }
        if self.op("!") {
            return Ok(Expr::Un('!', self.unary()?.into()));
        }
        let t = self.t.get(self.i).cloned().ok_or("expression ends too early")?;
        self.i += 1;
        match t {
            Tok::N(n) => Ok(Expr::Lit(Val::N(n))),
            Tok::S(s) => Ok(Expr::Lit(Val::S(s))),
            Tok::Id(n) => {
                if self.op("(") {
                    let mut a = vec![];
                    if !self.op(")") {
                        loop {
                            a.push(self.tern()?);
                            if self.op(")") {
                                break;
                            }
                            if !self.op(",") {
                                return Err(format!("expected ',' or ')' in {n}()"));
                            }
                        }
                    }
                    Ok(Expr::Call(n, a))
                } else {
                    Ok(Expr::Var(n))
                }
            }
            Tok::Op("(") => {
                let e = self.tern()?;
                if self.op(")") {
                    Ok(e)
                } else {
                    Err("missing ')'".into())
                }
            }
            Tok::Op(o) => Err(format!("unexpected '{o}'")),
        }
    }
}

pub fn parse(s: &str) -> Result<Expr, String> {
    let mut p = P { t: lex(s)?, i: 0, depth: 0 };
    let e = p.tern()?;
    if p.i < p.t.len() {
        return Err(format!("unexpected text after the expression in '{s}'"));
    }
    Ok(e)
}

/// Stable pseudo random number in 0..1.
pub fn rnd(x: f64) -> f64 {
    let v = (x * 127.1 + 311.7).sin() * 43758.545_312_3;
    v - v.floor()
}

fn noise(x: f64) -> f64 {
    let i = x.floor();
    let f = x - i;
    let u = f * f * (3.0 - 2.0 * f);
    rnd(i) * (1.0 - u) + rnd(i + 1.0) * u
}

impl Expr {
    pub fn eval(&self, e: &dyn Env) -> Val {
        match self {
            Expr::Lit(v) => v.clone(),
            Expr::Var(n) => match n.as_str() {
                "true" => Val::N(1.0),
                "false" => Val::N(0.0),
                "pi" => Val::N(std::f64::consts::PI),
                _ => e.get(n).unwrap_or(Val::N(0.0)),
            },
            Expr::Un('-', a) => Val::N(-a.eval(e).num()),
            Expr::Un(_, a) => Val::N(!a.eval(e).truthy() as u8 as f64),
            Expr::If(c, a, b) => {
                if c.eval(e).truthy() {
                    a.eval(e)
                } else {
                    b.eval(e)
                }
            }
            Expr::Bin(o, a, b) => {
                let a = a.eval(e);
                match *o {
                    "&&" => return if a.truthy() { Val::N(b.eval(e).truthy() as u8 as f64) } else { Val::N(0.0) },
                    "||" => return if a.truthy() { a } else { b.eval(e) },
                    _ => {}
                }
                let b = b.eval(e);
                let t = |v: bool| Val::N(v as u8 as f64);
                let text = matches!(a, Val::S(_)) || matches!(b, Val::S(_));
                match *o {
                    "+" if text => Val::S(a.text() + &b.text()),
                    "==" if text => t(a.text() == b.text()),
                    "!=" if text => t(a.text() != b.text()),
                    "==" => t((a.num() - b.num()).abs() < 1e-9),
                    "!=" => t((a.num() - b.num()).abs() >= 1e-9),
                    _ => {
                        let (x, y) = (a.num(), b.num());
                        match *o {
                            "+" => Val::N(x + y),
                            "-" => Val::N(x - y),
                            "*" => Val::N(x * y),
                            "/" => Val::N(if y == 0.0 { 0.0 } else { x / y }),
                            "%" => Val::N(if y == 0.0 { 0.0 } else { x.rem_euclid(y) }),
                            "^" => Val::N(x.powf(y)),
                            "<" => t(x < y),
                            ">" => t(x > y),
                            "<=" => t(x <= y),
                            _ => t(x >= y),
                        }
                    }
                }
            }
            Expr::Call(n, a) => {
                let v: Vec<Val> = a.iter().map(|x| x.eval(e)).collect();
                call(n, &v).or_else(|| e.call(n, &v)).unwrap_or(Val::N(0.0))
            }
        }
    }

    /// Calls `f` with every variable and function name used.
    pub fn names(&self, f: &mut dyn FnMut(&str)) {
        match self {
            Expr::Lit(_) => {}
            Expr::Var(n) => f(n),
            Expr::Un(_, a) => a.names(f),
            Expr::Bin(_, a, b) => {
                a.names(f);
                b.names(f)
            }
            Expr::If(a, b, c) => {
                a.names(f);
                b.names(f);
                c.names(f)
            }
            Expr::Call(n, a) => {
                f(n);
                a.iter().for_each(|x| x.names(f))
            }
        }
    }
}

fn call(n: &str, a: &[Val]) -> Option<Val> {
    let x = |i: usize| a.get(i).map_or(0.0, Val::num);
    let s = |i: usize| a.get(i).map_or(String::new(), Val::text);
    let col = |i: usize| Col::parse(&s(i)).unwrap_or(Col::rgb(0xffffff));
    Some(match n {
        "min" => Val::N(a.iter().map(Val::num).fold(f64::INFINITY, f64::min)),
        "max" => Val::N(a.iter().map(Val::num).fold(f64::NEG_INFINITY, f64::max)),
        "clamp" => Val::N(x(0).max(x(1)).min(x(2).max(x(1)))),
        "abs" => Val::N(x(0).abs()),
        "floor" => Val::N(x(0).floor()),
        "ceil" => Val::N(x(0).ceil()),
        "round" => Val::N(x(0).round()),
        "sqrt" => Val::N(x(0).max(0.0).sqrt()),
        "sin" => Val::N(x(0).to_radians().sin()),
        "cos" => Val::N(x(0).to_radians().cos()),
        "lerp" => Val::N(x(0) + (x(1) - x(0)) * x(2)),
        "smooth" => {
            let t = ((x(2) - x(0)) / (x(1) - x(0)).max(1e-9)).clamp(0.0, 1.0);
            Val::N(t * t * (3.0 - 2.0 * t))
        }
        "rnd" => Val::N(rnd(x(0))),
        "noise" => Val::N(noise(x(0))),
        "upper" => Val::S(s(0).to_uppercase()),
        "lower" => Val::S(s(0).to_lowercase()),
        "len" => Val::N(s(0).chars().count() as f64),
        "char" => Val::S(s(0).chars().nth(x(1).max(0.0) as usize).map(String::from).unwrap_or_default()),
        "cut" => {
            let t = s(0);
            let n = x(1).max(1.0) as usize;
            Val::S(if t.chars().count() > n { t.chars().take(n - 1).collect::<String>().trim_end().to_string() + "…" } else { t })
        }
        "pad" => Val::S(format!("{:0>w$}", s(0), w = x(1).clamp(0.0, 32.0) as usize)),
        "fill" => Val::S(format!("{:<w$}", s(0), w = x(1).clamp(0.0, 200.0) as usize)),
        "fix" => Val::S(format!("{:.*}", x(1).clamp(0.0, 8.0) as usize, x(0))),
        "pick" => Val::S(s(1).split('|').nth(x(0).max(0.0) as usize).unwrap_or("").to_string()),
        "alpha" => Val::S(col(0).fade(x(1) as f32).hex()),
        "mix" => Val::S(col(0).mix(col(1), x(2) as f32).hex()),
        "kanji" => Val::S(kanji(x(0) as u32)),
        _ => return None,
    })
}

/// 0 to 99 in Japanese numerals.
fn kanji(n: u32) -> String {
    const D: [&str; 10] = ["〇", "一", "二", "三", "四", "五", "六", "七", "八", "九"];
    if n < 10 {
        return D[n as usize].into();
    }
    let (t, o) = (n / 10 % 10, n % 10);
    let mut s = String::new();
    if t > 1 {
        s += D[t as usize];
    }
    s += "十";
    if o > 0 {
        s += D[o as usize];
    }
    s
}

/// Text with `{expression}` holes; `{time:%H:%M}` formats the clock.
#[derive(Clone, Debug)]
pub enum Part {
    Lit(String),
    Ex(Expr),
    Time(String),
}

pub fn template(s: &str) -> Result<Vec<Part>, String> {
    let mut out = vec![];
    let mut lit = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '{' if it.peek() == Some(&'{') => {
                it.next();
                lit.push('{');
            }
            '}' if it.peek() == Some(&'}') => {
                it.next();
                lit.push('}');
            }
            '{' => {
                if !lit.is_empty() {
                    out.push(Part::Lit(std::mem::take(&mut lit)));
                }
                let mut e = String::new();
                loop {
                    match it.next() {
                        Some('}') => break,
                        Some(c) => e.push(c),
                        None => return Err(format!("'{{' without '}}' in \"{s}\"")),
                    }
                }
                match e.strip_prefix("time:") {
                    Some(f) => {
                        use chrono::format::{Item, StrftimeItems};
                        if StrftimeItems::new(f).any(|i| matches!(i, Item::Error)) {
                            return Err(format!("unknown time format '{f}'"));
                        }
                        out.push(Part::Time(f.into()))
                    }
                    None => out.push(Part::Ex(parse(&e)?)),
                }
            }
            c => lit.push(c),
        }
    }
    if !lit.is_empty() || out.is_empty() {
        out.push(Part::Lit(lit));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct E;
    impl Env for E {
        fn get(&self, n: &str) -> Option<Val> {
            match n {
                "cpu" => Some(Val::N(0.5)),
                "name" => Some(Val::S("Seny".into())),
                _ => None,
            }
        }
    }
    fn ev(s: &str) -> Val {
        parse(s).unwrap().eval(&E)
    }
    #[test]
    fn maths_and_precedence() {
        assert_eq!(ev("1 + 2 * 3"), Val::N(7.0));
        assert_eq!(ev("-(2 + 3) % 4"), Val::N(3.0));
        assert_eq!(ev("cpu * 100 > 40 && cpu < 1"), Val::N(1.0));
        assert_eq!(ev("10 / 0"), Val::N(0.0));
    }
    #[test]
    fn text_and_choice() {
        assert_eq!(ev("cpu > 1 ? 'a' : name + '!'"), Val::S("Seny!".into()));
        assert_eq!(ev("pad(7, 2)"), Val::S("07".into()));
        assert_eq!(ev("kanji(28)"), Val::S("二十八".into()));
        assert_eq!(ev("alpha('#FF0000', 0.5)"), Val::S("#FF000080".into()));
    }
    #[test]
    fn bad_input_is_an_error_not_a_panic() {
        for s in ["", "1 +", "min(1,", "'x", "a b", "§", "{", "((((("] {
            assert!(parse(s).is_err(), "{s}");
        }
        assert!(template("{cpu").is_err());
        assert!(template("{time:%Q}").is_err());
        assert!(parse(&"(".repeat(500)).is_err());
    }
}
