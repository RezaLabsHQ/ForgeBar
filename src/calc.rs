//! Inline calculator for the main list: arithmetic, percentages, functions,
//! unit and currency conversion.

use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Cat {
    Length,
    Mass,
    Time,
    Data,
    Temperature,
    Volume,
    Area,
    Speed,
    Currency,
}

impl Cat {
    fn label(self) -> &'static str {
        match self {
            Cat::Length => "Length",
            Cat::Mass => "Mass",
            Cat::Time => "Duration",
            Cat::Data => "Data",
            Cat::Temperature => "Temperature",
            Cat::Volume => "Volume",
            Cat::Area => "Area",
            Cat::Speed => "Speed",
            Cat::Currency => "Currency",
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
struct Unit {
    cat: Cat,
    /// Factor to the base unit (for currency: units per 1 USD).
    factor: f64,
    symbol: String,
    plural: String,
}

fn unit_table() -> Vec<(&'static [&'static str], Cat, f64, &'static str, &'static str)> {
    use Cat::*;
    vec![
        (&["mm", "millimeter", "millimeters", "millimetre", "millimetres"], Length, 0.001, "mm", "mm"),
        (&["cm", "centimeter", "centimeters", "centimetre", "centimetres"], Length, 0.01, "cm", "cm"),
        (&["m", "meter", "meters", "metre", "metres"], Length, 1.0, "m", "m"),
        (&["km", "kilometer", "kilometers", "kilometre", "kilometres"], Length, 1000.0, "km", "km"),
        (&["in", "inch", "inches"], Length, 0.0254, "inch", "inches"),
        (&["ft", "foot", "feet"], Length, 0.3048, "foot", "feet"),
        (&["yd", "yard", "yards"], Length, 0.9144, "yard", "yards"),
        (&["mi", "mile", "miles"], Length, 1609.344, "mile", "miles"),
        (&["nmi"], Length, 1852.0, "nmi", "nmi"),
        (&["mg", "milligram", "milligrams"], Mass, 1e-6, "mg", "mg"),
        (&["g", "gram", "grams"], Mass, 0.001, "g", "g"),
        (&["kg", "kilogram", "kilograms", "kilo", "kilos"], Mass, 1.0, "kg", "kg"),
        (&["t", "tonne", "tonnes", "ton", "tons"], Mass, 1000.0, "t", "t"),
        (&["oz", "ounce", "ounces"], Mass, 0.028_349_523_125, "oz", "oz"),
        (&["lb", "lbs", "pound", "pounds"], Mass, 0.453_592_37, "lb", "lb"),
        (&["st", "stone", "stones"], Mass, 6.350_293_18, "stone", "stone"),
        (&["ms", "millisecond", "milliseconds"], Time, 0.001, "ms", "ms"),
        (&["s", "sec", "secs", "second", "seconds"], Time, 1.0, "second", "seconds"),
        (&["min", "mins", "minute", "minutes"], Time, 60.0, "minute", "minutes"),
        (&["h", "hr", "hrs", "hour", "hours"], Time, 3600.0, "hour", "hours"),
        (&["d", "day", "days"], Time, 86400.0, "day", "days"),
        (&["wk", "week", "weeks"], Time, 604_800.0, "week", "weeks"),
        (&["month", "months"], Time, 2_629_746.0, "month", "months"),
        (&["yr", "year", "years"], Time, 31_556_952.0, "year", "years"),
        (&["bit", "bits"], Data, 0.125, "bit", "bits"),
        (&["b", "byte", "bytes"], Data, 1.0, "B", "B"),
        (&["kb", "kilobyte", "kilobytes"], Data, 1e3, "KB", "KB"),
        (&["mb", "megabyte", "megabytes"], Data, 1e6, "MB", "MB"),
        (&["gb", "gigabyte", "gigabytes"], Data, 1e9, "GB", "GB"),
        (&["tb", "terabyte", "terabytes"], Data, 1e12, "TB", "TB"),
        (&["kib"], Data, 1024.0, "KiB", "KiB"),
        (&["mib"], Data, 1_048_576.0, "MiB", "MiB"),
        (&["gib"], Data, 1_073_741_824.0, "GiB", "GiB"),
        (&["tib"], Data, 1_099_511_627_776.0, "TiB", "TiB"),
        (&["c", "°c", "celsius"], Temperature, 1.0, "°C", "°C"),
        (&["f", "°f", "fahrenheit"], Temperature, 2.0, "°F", "°F"),
        (&["k", "kelvin"], Temperature, 3.0, "K", "K"),
        (&["ml", "milliliter", "milliliters", "millilitre", "millilitres"], Volume, 0.001, "mL", "mL"),
        (&["l", "liter", "liters", "litre", "litres"], Volume, 1.0, "L", "L"),
        (&["gal", "gallon", "gallons"], Volume, 3.785_411_784, "gallon", "gallons"),
        (&["qt", "quart", "quarts"], Volume, 0.946_352_946, "quart", "quarts"),
        (&["pt", "pint", "pints"], Volume, 0.473_176_473, "pint", "pints"),
        (&["cup", "cups"], Volume, 0.236_588_236_5, "cup", "cups"),
        (&["floz"], Volume, 0.029_573_529_562_5, "fl oz", "fl oz"),
        (&["tbsp", "tablespoon", "tablespoons"], Volume, 0.014_786_764_781_25, "tbsp", "tbsp"),
        (&["tsp", "teaspoon", "teaspoons"], Volume, 0.004_928_921_593_75, "tsp", "tsp"),
        (&["m2", "sqm"], Area, 1.0, "m²", "m²"),
        (&["km2", "sqkm"], Area, 1e6, "km²", "km²"),
        (&["cm2"], Area, 1e-4, "cm²", "cm²"),
        (&["ft2", "sqft"], Area, 0.092_903_04, "ft²", "ft²"),
        (&["acre", "acres"], Area, 4_046.856_422_4, "acre", "acres"),
        (&["ha", "hectare", "hectares"], Area, 10_000.0, "ha", "ha"),
        (&["mi2", "sqmi"], Area, 2_589_988.110_336, "mi²", "mi²"),
        (&["m/s", "mps"], Speed, 1.0, "m/s", "m/s"),
        (&["km/h", "kmh", "kph"], Speed, 1000.0 / 3600.0, "km/h", "km/h"),
        (&["mph"], Speed, 0.447_04, "mph", "mph"),
        (&["kn", "knot", "knots"], Speed, 0.514_444, "knots", "knots"),
    ]
}

fn currency_symbols() -> &'static [(char, &'static str)] {
    &[('$', "USD"), ('€', "EUR"), ('£', "GBP"), ('¥', "JPY"), ('₹', "INR"), ('₽', "RUB"), ('₩', "KRW"), ('₺', "TRY"), ('₪', "ILS"), ('₫', "VND"), ('₱', "PHP"), ('₴', "UAH")]
}

fn currency_prefix(code: &str) -> Option<char> {
    currency_symbols().iter().find(|(_, c)| *c == code).map(|(s, _)| *s)
}

// ---------------- currency rates ----------------

#[derive(serde::Serialize, serde::Deserialize, Default, Clone)]
pub struct Rates {
    pub updated: i64,
    pub rates: HashMap<String, f64>,
}

const RATES_FILE: &str = "currencies.json";

pub fn load_rates() -> Rates {
    crate::store::load(RATES_FILE)
}

/// Download rates (USD base) with curl; nothing personal is sent.
pub fn refresh_rates() -> Result<Rates, String> {
    let body = crate::platform::run_output("curl", &["-fsSL", "--proto", "=https", "--max-time", "8", "https://open.er-api.com/v6/latest/USD"])
        .ok_or("Could not reach the currency service (is curl installed and are you online?).")?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let map = v.get("rates").and_then(|r| r.as_object()).ok_or("The currency service sent no rates.")?;
    let mut rates = HashMap::new();
    for (k, val) in map {
        if let Some(f) = val.as_f64() {
            rates.insert(k.to_uppercase(), f);
        }
    }
    let r = Rates { updated: crate::store::now_i64(), rates };
    crate::store::save(RATES_FILE, &r);
    Ok(r)
}

pub fn rates_stale(r: &Rates) -> bool {
    r.rates.is_empty() || crate::store::now_i64() - r.updated > 86_400
}

/// Whether `query` converts money, so it needs rates. Every word of three letters passes for
/// a currency here: the real names only come with the rates.
pub fn asks_for_money(query: &str) -> bool {
    let words = query.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| w.len() == 3).map(str::to_uppercase);
    let known = ["USD", "EUR", "JPY", "INR"].into_iter().chain(currency_symbols().iter().map(|(_, code)| *code)).map(String::from);
    let rates = Rates { updated: 0, rates: words.chain(known).map(|code| (code, 1.0)).collect() };
    evaluate(query, &rates).is_some_and(|sum| sum.kind == Cat::Currency.label())
}

// ---------------- lexer ----------------

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Word(String),
    Op(char),
    LParen,
    RParen,
    Cur(String),
}

/// `e` at `i` starts an exponent: followed by a digit, or by a sign and a digit.
fn is_exponent(chars: &[char], i: usize) -> bool {
    match chars.get(i + 1) {
        Some(c) if c.is_ascii_digit() => true,
        Some('+') | Some('-') => chars.get(i + 2).map(|c| c.is_ascii_digit()).unwrap_or(false),
        _ => false,
    }
}

fn lex(input: &str) -> Option<Vec<Tok>> {
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).map(|d| d.is_ascii_digit()).unwrap_or(false)) {
            let mut s = String::new();
            while i < chars.len() {
                let d = chars[i];
                if d.is_ascii_digit() || d == '.' {
                    s.push(d);
                    i += 1;
                } else if d == ',' && chars.get(i + 1..i + 4).map(|w| w.iter().all(|x| x.is_ascii_digit())).unwrap_or(false)
                    && !chars.get(i + 4).map(|x| x.is_ascii_digit()).unwrap_or(false)
                {
                    i += 1; // thousands separator
                } else if (d == 'e' || d == 'E') && is_exponent(&chars, i) {
                    s.push('e');
                    i += 1;
                    if chars[i] == '-' || chars[i] == '+' {
                        s.push(chars[i]);
                        i += 1;
                    }
                } else {
                    break;
                }
            }
            out.push(Tok::Num(s.parse().ok()?));
            continue;
        }
        if let Some((_, code)) = currency_symbols().iter().find(|(s, _)| *s == c) {
            out.push(Tok::Cur(code.to_string()));
            i += 1;
            continue;
        }
        if c.is_alphabetic() || c == '°' || c == 'π' {
            let mut s = String::new();
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '°' || chars[i] == 'π') {
                s.push(chars[i]);
                i += 1;
            }
            // compound speed units: km/h, m/s
            if i + 1 < chars.len() && chars[i] == '/' && chars[i + 1].is_alphabetic() {
                let mut j = i + 1;
                let mut tail = String::new();
                while j < chars.len() && chars[j].is_alphabetic() {
                    tail.push(chars[j]);
                    j += 1;
                }
                let combined = format!("{}/{}", s.to_lowercase(), tail.to_lowercase());
                if combined == "km/h" || combined == "m/s" {
                    s = combined;
                    i = j;
                }
            }
            out.push(Tok::Word(s));
            continue;
        }
        match c {
            '+' | '-' | '*' | '/' | '^' | '%' | '!' => out.push(Tok::Op(c)),
            '×' | '·' => out.push(Tok::Op('*')),
            '÷' => out.push(Tok::Op('/')),
            '−' => out.push(Tok::Op('-')),
            '(' => out.push(Tok::LParen),
            ')' => out.push(Tok::RParen),
            '=' => out.push(Tok::Word("=".into())),
            _ => return None,
        }
        i += 1;
    }
    Some(out)
}

// ---------------- values and parser ----------------

#[derive(Clone, Debug)]
struct Val {
    v: f64,
    unit: Option<Unit>,
    percent: bool,
}

impl Val {
    fn num(v: f64) -> Val {
        Val { v, unit: None, percent: false }
    }
}

struct Parser<'a> {
    toks: Vec<Tok>,
    pos: usize,
    rates: &'a Rates,
    depth: u8,
    units: Vec<(&'static [&'static str], Cat, f64, &'static str, &'static str)>,
    used_operator: bool,
    used_conversion: bool,
}

fn to_base(v: f64, u: &Unit) -> f64 {
    match u.cat {
        Cat::Temperature => match u.factor as i32 {
            1 => v + 273.15,
            2 => (v - 32.0) * 5.0 / 9.0 + 273.15,
            _ => v,
        },
        Cat::Currency => v / u.factor,
        _ => v * u.factor,
    }
}

fn from_base(v: f64, u: &Unit) -> f64 {
    match u.cat {
        Cat::Temperature => match u.factor as i32 {
            1 => v - 273.15,
            2 => (v - 273.15) * 9.0 / 5.0 + 32.0,
            _ => v,
        },
        Cat::Currency => v * u.factor,
        _ => v / u.factor,
    }
}

fn convert(v: f64, from: &Unit, to: &Unit) -> Option<f64> {
    if from.cat != to.cat {
        return None;
    }
    Some(from_base(to_base(v, from), to))
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn peek_at(&self, k: usize) -> Option<&Tok> {
        self.toks.get(self.pos + k)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        self.pos += 1;
        t
    }

    fn unit_named(&self, word: &str) -> Option<Unit> {
        let w = word.to_lowercase();
        for (names, cat, factor, sym, plural) in &self.units {
            if names.iter().any(|n| *n == w) {
                return Some(Unit { cat: *cat, factor: *factor, symbol: sym.to_string(), plural: plural.to_string() });
            }
        }
        let code = match w.as_str() {
            "dollar" | "dollars" | "usd" => "USD".to_string(),
            "euro" | "euros" => "EUR".to_string(),
            "yen" => "JPY".to_string(),
            "rupee" | "rupees" => "INR".to_string(),
            _ => w.to_uppercase(),
        };
        if code.len() == 3 {
            if let Some(rate) = self.rates.rates.get(&code) {
                return Some(Unit { cat: Cat::Currency, factor: *rate, symbol: code.clone(), plural: code });
            }
        }
        None
    }

    fn currency_unit(&self, code: &str) -> Option<Unit> {
        let rate = if code == "USD" { Some(1.0) } else { self.rates.rates.get(code).copied() };
        rate.map(|r| Unit { cat: Cat::Currency, factor: r, symbol: code.to_string(), plural: code.to_string() })
    }

    fn is_conv_word(t: Option<&Tok>) -> bool {
        matches!(t, Some(Tok::Word(w)) if ["in", "to", "as", "into", "="].contains(&w.to_lowercase().as_str()))
    }

    /// statement := expr [("in"|"to"|"as"|"=") unit]
    fn statement(&mut self) -> Option<Val> {
        let v = self.expr()?;
        if Self::is_conv_word(self.peek()) {
            if let Some(Tok::Word(u)) = self.peek_at(1).cloned() {
                if let Some(unit) = self.unit_named(&u) {
                    self.pos += 2;
                    let from = v.unit.clone()?;
                    let out = convert(v.v, &from, &unit)?;
                    self.used_conversion = true;
                    return Some(Val { v: out, unit: Some(unit), percent: false });
                }
            }
            if let Some(Tok::Cur(code)) = self.peek_at(1).cloned() {
                let unit = self.currency_unit(&code)?;
                self.pos += 2;
                let from = v.unit.clone()?;
                let out = convert(v.v, &from, &unit)?;
                self.used_conversion = true;
                return Some(Val { v: out, unit: Some(unit), percent: false });
            }
        }
        Some(v)
    }

    fn combine_add(&mut self, a: Val, b: Val, sub: bool) -> Option<Val> {
        self.used_operator = true;
        if b.percent && !a.percent {
            let pct = if sub { -b.v } else { b.v };
            let f = 1.0 + pct / 100.0;
            return Some(Val { v: a.v * f, unit: a.unit, percent: false });
        }
        let bv = match (&a.unit, &b.unit) {
            (Some(ua), Some(ub)) => convert(b.v, ub, ua)?,
            _ => b.v,
        };
        let unit = a.unit.clone().or(b.unit.clone());
        Some(Val { v: if sub { a.v - bv } else { a.v + bv }, unit, percent: a.percent && b.percent })
    }

    fn expr(&mut self) -> Option<Val> {
        let mut a = self.term()?;
        loop {
            match self.peek() {
                Some(Tok::Op('+')) => {
                    self.pos += 1;
                    let b = self.term()?;
                    a = self.combine_add(a, b, false)?;
                }
                Some(Tok::Op('-')) => {
                    self.pos += 1;
                    let b = self.term()?;
                    a = self.combine_add(a, b, true)?;
                }
                _ => return Some(a),
            }
        }
    }

    fn term(&mut self) -> Option<Val> {
        let mut a = self.power()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Op('*')) => '*',
                Some(Tok::Op('/')) => '/',
                Some(Tok::Word(w)) if w == "x" || w == "X" => '*',
                Some(Tok::Word(w)) if w.to_lowercase() == "mod" => 'm',
                Some(Tok::Word(w)) if w.to_lowercase() == "per" => '/',
                _ => return Some(a),
            };
            self.pos += 1;
            let b = self.power()?;
            self.used_operator = true;
            let bv = if b.percent { b.v / 100.0 } else { b.v };
            a = match op {
                '*' => Val { v: a.v * bv, unit: a.unit.or(b.unit), percent: false },
                '/' => {
                    if let (Some(ua), Some(ub)) = (&a.unit, &b.unit) {
                        let conv = convert(b.v, ub, ua)?;
                        Val::num(a.v / conv)
                    } else {
                        Val { v: a.v / bv, unit: a.unit, percent: false }
                    }
                }
                _ => Val { v: a.v.rem_euclid(bv), unit: a.unit, percent: false },
            };
        }
    }

    /// Go one level deeper, and give up where nobody would nest a sum by hand: a window has
    /// only so much stack.
    fn nested(&mut self, part: fn(&mut Self) -> Option<Val>) -> Option<Val> {
        const DEEPEST: u8 = 48;
        if self.depth == DEEPEST {
            return None;
        }
        self.depth += 1;
        let value = part(self);
        self.depth -= 1;
        value
    }

    fn power(&mut self) -> Option<Val> {
        self.nested(Self::power_here)
    }

    fn power_here(&mut self) -> Option<Val> {
        let base = self.unary()?;
        if let Some(Tok::Op('^')) = self.peek() {
            self.pos += 1;
            let e = self.power()?;
            self.used_operator = true;
            return Some(Val { v: base.v.powf(e.v), unit: base.unit, percent: false });
        }
        Some(base)
    }

    fn unary(&mut self) -> Option<Val> {
        match self.peek() {
            Some(Tok::Op('-')) => {
                self.pos += 1;
                let v = self.nested(Self::unary)?;
                Some(Val { v: -v.v, ..v })
            }
            Some(Tok::Op('+')) => {
                self.pos += 1;
                self.nested(Self::unary)
            }
            _ => self.postfix(),
        }
    }

    fn postfix(&mut self) -> Option<Val> {
        let mut v = self.primary()?;
        loop {
            match self.peek() {
                Some(Tok::Op('%')) => {
                    self.pos += 1;
                    // "20% of 50"
                    if matches!(self.peek(), Some(Tok::Word(w)) if w.to_lowercase() == "of") {
                        self.pos += 1;
                        let of = self.power()?;
                        self.used_operator = true;
                        v = Val { v: of.v * v.v / 100.0, unit: of.unit, percent: false };
                    } else {
                        v.percent = true;
                    }
                }
                Some(Tok::Op('!')) => {
                    self.pos += 1;
                    self.used_operator = true;
                    let n = v.v;
                    if n < 0.0 || n.fract() != 0.0 || n > 170.0 {
                        return None;
                    }
                    v.v = (1..=n as u64).fold(1.0, |acc, k| acc * k as f64);
                }
                Some(Tok::Word(w)) if v.unit.is_none() => {
                    let w = w.clone();
                    // "in" right after a number is the inch only when no unit follows it.
                    if Self::is_conv_word(Some(&Tok::Word(w.clone()))) {
                        if let Some(Tok::Word(next)) = self.peek_at(1) {
                            if self.unit_named(next).is_some() {
                                return Some(v);
                            }
                        }
                        if matches!(self.peek_at(1), Some(Tok::Cur(_))) {
                            return Some(v);
                        }
                        if w.to_lowercase() != "in" {
                            return Some(v);
                        }
                    }
                    if let Some(u) = self.unit_named(&w) {
                        self.pos += 1;
                        v.unit = Some(u);
                    } else {
                        return Some(v);
                    }
                }
                _ => return Some(v),
            }
        }
    }

    fn primary(&mut self) -> Option<Val> {
        match self.next()? {
            Tok::Num(n) => Some(Val::num(n)),
            Tok::Cur(code) => {
                let unit = self.currency_unit(&code)?;
                let v = self.postfix_number()?;
                Some(Val { v, unit: Some(unit), percent: false })
            }
            Tok::LParen => {
                let v = self.expr()?;
                match self.next()? {
                    Tok::RParen => Some(v),
                    _ => None,
                }
            }
            Tok::Word(w) => {
                let lw = w.to_lowercase();
                // Constants alone are not a calculation ("e" is a common first letter).
                match lw.as_str() {
                    "pi" | "π" => return Some(Val::num(std::f64::consts::PI)),
                    "tau" => return Some(Val::num(std::f64::consts::TAU)),
                    "e" => return Some(Val::num(std::f64::consts::E)),
                    _ => {}
                }
                let f: fn(f64) -> f64 = match lw.as_str() {
                    "sqrt" => f64::sqrt,
                    "cbrt" => f64::cbrt,
                    "abs" => f64::abs,
                    "round" => f64::round,
                    "floor" => f64::floor,
                    "ceil" => f64::ceil,
                    "ln" => f64::ln,
                    "log" => f64::log10,
                    "log2" => f64::log2,
                    "sin" => f64::sin,
                    "cos" => f64::cos,
                    "tan" => f64::tan,
                    "asin" => f64::asin,
                    "acos" => f64::acos,
                    "atan" => f64::atan,
                    "exp" => f64::exp,
                    _ => return None,
                };
                self.used_operator = true;
                let arg = if matches!(self.peek(), Some(Tok::LParen)) { self.primary()? } else { self.power()? };
                Some(Val::num(f(arg.v)))
            }
            _ => None,
        }
    }

    fn postfix_number(&mut self) -> Option<f64> {
        match self.next()? {
            Tok::Num(n) => Some(n),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sum {
    pub expression: String,
    pub answer: String,
    /// What was measured ("Length"); empty for plain numbers.
    pub kind: &'static str,
}

fn group_thousands(int_part: &str) -> String {
    let neg = int_part.starts_with('-');
    let digits: Vec<char> = int_part.trim_start_matches('-').chars().collect();
    let mut out = String::new();
    for (i, c) in digits.iter().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(*c);
    }
    if neg {
        format!("-{out}")
    } else {
        out
    }
}

pub fn format_number(v: f64, max_decimals: usize) -> String {
    if !v.is_finite() {
        return if v.is_nan() { "Not a number".into() } else if v > 0.0 { "∞".into() } else { "-∞".into() };
    }
    let a = v.abs();
    if a != 0.0 && (a >= 1e15 || a < 1e-9) {
        return format!("{v:.6e}");
    }
    let s = format!("{v:.max_decimals$}");
    let (int_part, frac) = match s.split_once('.') {
        Some((i, f)) => (i.to_string(), f.trim_end_matches('0').to_string()),
        None => (s.clone(), String::new()),
    };
    let int_part = if int_part == "-0" && frac.is_empty() { "0".to_string() } else { int_part };
    if frac.is_empty() {
        group_thousands(&int_part)
    } else {
        format!("{}.{}", group_thousands(&int_part), frac)
    }
}

fn format_val(v: &Val) -> String {
    match &v.unit {
        None => {
            if v.percent {
                format!("{}%", format_number(v.v, 10))
            } else {
                format_number(v.v, 10)
            }
        }
        Some(u) if u.cat == Cat::Currency => {
            let n = format_number(v.v, 2);
            let n = if n.contains('.') {
                let (i, f) = n.split_once('.').unwrap_or((n.as_str(), ""));
                format!("{i}.{f:0<2}")
            } else {
                format!("{n}.00")
            };
            match currency_prefix(&u.symbol) {
                Some(sym) => format!("{sym}{n}"),
                None => format!("{n} {}", u.symbol),
            }
        }
        Some(u) => {
            let n = format_number(v.v, 6);
            let name = if (v.v - 1.0).abs() < f64::EPSILON { &u.symbol } else { &u.plural };
            format!("{n} {name}")
        }
    }
}

/// Work out what was typed. None when it is not a calculation.
pub fn evaluate(query: &str, rates: &Rates) -> Option<Sum> {
    let q = query.trim();
    if q.is_empty() || q.len() > 200 {
        return None;
    }
    let toks = lex(q)?;
    if toks.is_empty() {
        return None;
    }
    let mut p = Parser { toks, pos: 0, rates, units: unit_table(), depth: 0, used_operator: false, used_conversion: false };
    let v = p.statement()?;
    if p.pos != p.toks.len() {
        return None;
    }
    if !p.used_operator && !p.used_conversion {
        return None;
    }
    if v.v.is_nan() {
        return None;
    }
    let kind = v.unit.as_ref().map_or("", |u| u.cat.label());
    Some(Sum { expression: q.to_string(), answer: format_val(&v), kind })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ev(s: &str) -> Option<String> {
        evaluate(s, &Rates::default()).map(|r| r.answer)
    }
    #[test]
    fn basics() {
        assert_eq!(ev("2+2").as_deref(), Some("4"));
        assert_eq!(ev("1,000 * 3").as_deref(), Some("3,000"));
        assert_eq!(ev("20% of 50").as_deref(), Some("10"));
        assert_eq!(ev("50 + 10%").as_deref(), Some("55"));
        assert_eq!(ev("2^10").as_deref(), Some("1,024"));
        assert_eq!(ev("10 km in miles").as_deref(), Some("6.213712 miles"));
        assert_eq!(ev("100 c to f").as_deref(), Some("212 °F"));
        assert_eq!(ev("42"), None);
        assert_eq!(ev("hello"), None);
    }

    #[test]
    fn only_money_asks_for_exchange_rates() {
        for money in ["100 usd to eur", "€20 in dollars", "15 chf in gbp", "$5 * 3"] {
            assert!(asks_for_money(money), "{money}");
        }
        for other in ["", "2+2", "10 km in miles", "firefox", "usd", "my cat", "20% of 80"] {
            assert!(!asks_for_money(other), "{other}");
        }
    }

    #[test]
    fn deep_nesting_does_not_run_out_of_stack() {
        let small_stack = std::thread::Builder::new().stack_size(768 * 1024);
        small_stack.spawn(|| ["(", "-", "2^", "-("].map(|s| assert_eq!(ev(&s.repeat(100)), None))).unwrap().join().unwrap();
        assert_eq!(ev(&format!("{}1+1{}", "(".repeat(20), ")".repeat(20))).as_deref(), Some("2"));
    }
}
