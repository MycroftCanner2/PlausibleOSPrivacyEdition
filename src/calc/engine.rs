//! Rust translation of WIN31/APPS/CALC calculator routines. ProcessCommands
//! (SCICOMM.C) becomes execute, operator_key, reduce, equals, digit and sign.
//! The Win16 file-scope/static variables live on Engine for each application.
//! std float methods and Result replace matherr/SIGFPE and the Win16 dialogs.
//! Store untouched input separately so "2.00", exponent signs and backspace
//! make sense. Computation keeps guard digits beyond the visible precision.

use std::f64::consts::PI;

type Result<T = ()> = std::result::Result<T, &'static str>;
const ZERO_DIVISION: &str = "Cannot divide by zero.";
const INVALID: &str = "Invalid value for this function.";
const UNDEFINED: &str = "Result of function is undefined.";
const OVERFLOW: &str = "Result is too large to store.";
const UNDERFLOW: &str = "Result is too small to store.";
const PRECISION: usize = 13; // SCIDISP.C DIGITS
const TOP_LONG: f64 = u32::MAX as f64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Power,
    Root,
    Or,
    Xor,
    And,
    Left,
    Right,
}
impl Op {
    // SCICOMM.C rgbPrec, including equal precedence for OR and XOR.
    fn precedence(self) -> u8 {
        match self {
            Self::Or | Self::Xor => 0,
            Self::And => 1,
            Self::Add | Self::Sub => 2,
            Self::Left | Self::Right | Self::Mul | Self::Div | Self::Mod => 3,
            Self::Power | Self::Root => 4,
        }
    }
}

/// Function identifiers are internal; the two different C keys and the two
/// meanings of % deliberately have distinct identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Button {
    Digit(u8),
    Point,
    Sign,
    Equals,
    Binary(Op),
    Percent,
    Clear,
    ClearEntry,
    Back,
    Store,
    Recall,
    AddMemory,
    ClearMemory,
    Sqrt,
    Reciprocal,
    Pi,
    Exp,
    Square,
    Cube,
    Log,
    Ln,
    Factorial,
    Sin,
    Cos,
    Tan,
    Dms,
    Int,
    Not,
    Open,
    Close,
    Inverse,
    Hyperbolic,
    Exponential,
    Base(u8),
    Mode(u8),
    Statistics,
    Data,
    Sum,
    Average,
    Deviation,
}

#[derive(Clone, Debug)]
pub(super) struct Engine {
    pub scientific: bool,
    pub base: u8,  // 2, 8, 10 or 16
    pub angle: u8, // degrees, radians, grads
    pub word: u8,  // dword, word, byte
    pub inverse: bool,
    pub hyperbolic: bool,
    pub memory: f64,
    pub stats: Vec<f64>,
    pub stats_open: bool,
    opening: bool,
    settled: bool,
    pub error: Option<&'static str>,
    force_exp: bool,
    value: f64,
    entry: Option<String>,
    // Each element holds the LHS. An open parenthesis records a stack
    // boundary so the inner expression cannot consume the outer operators.
    pending: Vec<(f64, Op)>,
    levels: Vec<usize>,
    waiting: bool,
    repeat: Option<(Op, f64)>,
}
impl Default for Engine {
    fn default() -> Self {
        Self {
            scientific: false,
            base: 10,
            angle: 0,
            word: 0,
            inverse: false,
            hyperbolic: false,
            memory: 0.,
            stats: Vec::new(),
            stats_open: false,
            opening: false,
            settled: false,
            error: None,
            force_exp: false,
            value: 0.,
            entry: None,
            pending: Vec::new(),
            levels: Vec::new(),
            waiting: false,
            repeat: None,
        }
    }
}

fn checked(v: f64) -> Result<f64> {
    if v.is_nan() {
        Err(INVALID)
    } else if !v.is_finite() {
        Err(OVERFLOW)
    } else {
        Ok(v)
    }
}

fn trim_fraction(s: &str) -> &str {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        s
    }
}

/// SCIDISP.C DisplayNum, decimal branch: maintain the Win16 display's
/// significant digits, fixed range and exponent format. Rust formatting
/// replaces gcvt and the original 0.00000000001 precision workaround.
/// Use a single rounded mantissa to decide the exponent, including carries
/// from 9.999... to 10. Avoid losing significant digits for small operands.
pub(super) fn decimal(v: f64, force_exp: bool) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let f = format!("{:.*e}", PRECISION - 1, v);
    let Some((mantissa, exponent)) = f.split_once('e') else {
        return f;
    };
    let power: i32 = exponent.parse().unwrap_or(0);
    if force_exp || v.abs() < 1e-13 || power >= PRECISION as i32 {
        return format!("{}e{:+04}", trim_fraction(mantissa), power);
    }
    let places = (PRECISION as i32 - 1 - power).max(0) as usize;
    trim_fraction(&format!("{v:.places$}")).to_owned()
}

impl Engine {
    pub fn display(&self) -> String {
        if self.opening && self.error.is_none() {
            return "(".repeat(self.depth());
        }
        let mut s = self.number();
        if self.error.is_none() && self.base == 10 {
            // MS C gcvt includes a trailing point on integers unless the
            // mantissa already occupies all thirteen significant digits.
            let mantissa_end = s.find('e').unwrap_or(s.len());
            if !s.contains('.') && s[..mantissa_end].trim_start_matches('-').len() < PRECISION {
                s.insert(mantissa_end, '.');
            }
            // SCIEXP.C ShowExponent: append e, the sign, and the padded
            // exponent while retaining the editable raw entry underneath.
            if let Some((mantissa, exp)) = s.split_once('e') {
                let sign = if exp.starts_with('-') { '-' } else { '+' };
                let n = exp
                    .trim_start_matches(['+', '-'])
                    .parse::<u32>()
                    .unwrap_or(0);
                return if n == 0 {
                    format!("{mantissa}e{sign}0")
                } else {
                    format!("{mantissa}e{sign}{n:03}")
                };
            }
        }
        s
    }
    pub fn number(&self) -> String {
        if let Some(e) = self.error {
            return e.into();
        }
        if self.base == 10
            && let Some(entry) = &self.entry
        {
            if !entry.contains('e')
                && (self.force_exp
                    || self.value.abs() >= 1e13
                    || entry.len() > if self.scientific { 32 } else { 22 }
                    || (self.value != 0. && self.value.abs() < 1e-13))
            {
                return decimal(self.value, self.force_exp);
            }
            return entry.clone();
        }
        // DisplayNum masks only the *display*. A byte-sized 0x100 shows
        // "0" and becomes "100" again when Word is selected. Keep fpNum
        // unmasked, including its sign, until the next arithmetic operation.
        let bits = self.bits(self.value) & self.mask();
        match self.base {
            2 => format!("{bits:b}"),
            8 => format!("{bits:o}"),
            16 => format!("{bits:X}"),
            _ => decimal(self.value, self.force_exp),
        }
    }

    // SCIMENU.C removes the display's automatically inserted trailing
    // point on Copy. Leave an explicitly typed point intact. On macOS
    // omit the Win16 positive-sign padding space from the clipboard.
    pub fn copy_text(&self) -> String {
        let mut text = self.display();
        if self.error.is_none()
            && text.ends_with('.')
            && !self.entry.as_ref().is_some_and(|s| s.ends_with('.'))
        {
            text.pop();
        }
        text
    }
    pub fn mode(&self) -> u8 {
        if self.base == 10 {
            self.angle
        } else {
            self.word
        }
    }
    pub fn depth(&self) -> usize {
        self.levels.len()
    }
    pub fn set_view(&mut self, scientific: bool) {
        if scientific != self.scientific {
            self.scientific = scientific;
            self.opening = false;
            self.stats_open = false;
            self.base = 10;
            self.force_exp = false;
            self.inverse = false;
            self.hyperbolic = false;
            self.pending.clear();
            self.levels.clear();
            self.entry = None;
            self.waiting = false;
            self.repeat = None;
        }
    }
    // SCICOMM.C dwLens and SCISET.C SetRadix keep the angle and width
    // selections independent when toggling Decimal and programmer modes.
    fn mask(&self) -> u32 {
        match self.word {
            1 => 0xffff,
            2 => 0xff,
            _ => u32::MAX,
        }
    }
    fn bits(&self, v: f64) -> u32 {
        v.trunc().rem_euclid(4_294_967_296.) as u32
    }
    fn limit(&self, v: f64) -> Result<f64> {
        let v = checked(v)?;
        if self.base == 10 {
            return Ok(v);
        }
        if v.trunc().abs() > TOP_LONG {
            return Err(if v.is_sign_negative() {
                UNDERFLOW
            } else {
                OVERFLOW
            });
        }
        Ok(v.trunc())
    }
    fn accept(&mut self, v: f64) -> Result {
        self.value = self.limit(v)?;
        self.entry = None;
        self.settled = false;
        self.waiting = false;
        self.repeat = None;
        self.error = None;
        Ok(())
    }
    pub fn load_stat(&mut self, idx: usize) {
        if let Some(&v) = self.stats.get(idx) {
            let _ = self.accept(v);
        }
    }
    fn reset(&mut self) {
        self.pending.clear();
        self.levels.clear();
        self.opening = false;
        self.repeat = None;
        self.value = 0.;
        self.force_exp = false;
        self.waiting = false;
        self.entry = None;
        self.error = None;
        self.inverse = false;
        self.hyperbolic = false;
    }

    // Parse possibly unfinished entry, such as "1e-" or "-0.".
    fn edit(&mut self, text: String) -> Result {
        let v = if self.base == 10 {
            text.trim_end_matches('-')
                .trim_end_matches('e')
                .parse::<f64>()
                .map_err(|_| INVALID)?
        } else {
            let bits = i64::from_str_radix(&text, self.base.into()).map_err(|_| OVERFLOW)?;
            bits as f64
        };
        if let Some((_, exp)) = text.split_once('e') {
            let n = exp.parse::<i32>().unwrap_or(0);
            if n > 307 || v.abs() >= 1.0e308 {
                return Err(OVERFLOW);
            }
            if n < -307 {
                return Err(UNDERFLOW);
            }
        }
        self.accept(v)?;
        self.entry = Some(text);
        Ok(())
    }
    fn digit(&mut self, n: u8) -> Result {
        if n >= self.base {
            return Ok(());
        }
        let mut text = self.entry.clone().unwrap_or_default();
        if self.base == 10 {
            if let Some((_, exp)) = text.split_once('e') {
                if exp.trim_start_matches('-').len() >= 3 {
                    return Ok(());
                }
            } else if text.len() >= 310 {
                // A finite decimal exponent cannot require more than this
                // much input. Avoid growing an all-zero fraction indefinitely.
                return Err(if text.contains('.') {
                    UNDERFLOW
                } else {
                    OVERFLOW
                });
            }
        }
        if text == "0" || text == "-0" {
            text.pop();
        }
        text.push(
            char::from_digit(n.into(), self.base.into())
                .unwrap()
                .to_ascii_uppercase(),
        );
        self.edit(text)
    }
    fn sign(&mut self) -> Result {
        if let Some(mut text) = self.entry.clone() {
            let at = text.find('e').map_or(0, |p| p + 1);
            if text[at..].starts_with('-') {
                text.remove(at);
            } else {
                text.insert(at, '-');
            }
            return self.edit(text);
        }
        if self.waiting || self.value == 0. {
            self.edit("-0".into())
        } else {
            self.accept(-self.value)
        }
    }
    // SCIOPER.C DoOperation: a is fpx, b is fpNum. Rust stores the
    // inverse modifier on the operation explicitly (Root/Right). Native
    // finite-value checks replace logarithmic overflow approximations.
    fn binary(&self, a: f64, op: Op, b: f64) -> Result<f64> {
        use Op::*;
        if matches!(op, And | Or | Xor | Left | Right) && (a.abs() > TOP_LONG || b.abs() > TOP_LONG)
        {
            return Err(OVERFLOW);
        }
        let lhs = self.bits(a);
        let rhs = self.bits(b);
        let out = match op {
            Div | Mod if b == 0. => return Err(ZERO_DIVISION),
            Add | Sub => {
                let c = if op == Add { a + b } else { a - b };
                // Cancellation at the last guard digit is invisible in
                // decimal input. Keep small *operands* otherwise intact.
                if c.abs() <= f64::EPSILON * a.abs().max(b.abs()) {
                    0.
                } else {
                    c
                }
            }
            Mul => a * b,
            Div => a / b,
            Mod => a % b,
            Power => a.powf(b),
            Root if b == 0. => return Err(ZERO_DIVISION),
            Root if a < 0. && b.abs() % 2. == 1. => -(-a).powf(1. / b),
            Root => a.powf(1. / b),
            // The Win16 long operands are signed and 32 bits wide.
            Or => (lhs | rhs) as i32 as f64,
            Xor => (lhs ^ rhs) as i32 as f64,
            And => (lhs & rhs) as i32 as f64,
            Left => (lhs as i32).checked_shl(rhs).unwrap_or(0) as f64,
            Right => (lhs as i32).checked_shr(rhs).unwrap_or(0) as f64,
        };
        self.limit(out)
    }
    fn floor(&self) -> usize {
        self.levels.last().copied().unwrap_or(0)
    }
    fn reduce(&mut self, min_precedence: u8) -> Result {
        while self.pending.len() > self.floor() {
            let &(a, op) = self.pending.last().unwrap();
            if self.scientific && op.precedence() < min_precedence {
                break;
            }
            let b = self.value;
            // PWR samples Inv when the operation is evaluated. In
            // particular both "27 Inv x^y 3 =" and "27 x^y 3 Inv =" work.
            let op = if op == Op::Power && self.inverse {
                self.inverse = false;
                Op::Root
            } else {
                op
            };
            self.value = self.binary(a, op, b)?;
            self.pending.pop();
            self.repeat = Some((op, b));
        }
        Ok(())
    }
    fn operator_key(&mut self, op: Op) -> Result {
        if self.waiting && self.pending.len() > self.floor() {
            self.value = self.pending.pop().unwrap().0;
        }
        self.reduce(op.precedence())?;
        self.pending.push((self.value, op));
        self.waiting = true;
        self.entry = None;
        self.repeat = None;
        Ok(())
    }
    fn equals(&mut self) -> Result {
        if self.pending.is_empty() && self.repeat.is_none() && self.levels.is_empty() {
            // EQU with no operator leaves the current formatted entry on
            // screen, but the next typed digit starts a fresh calculation.
            self.settled = true;
            return Ok(());
        }
        if self.pending.is_empty()
            && let Some((op, b)) = self.repeat
        {
            self.value = self.binary(self.value, op, b)?;
        }
        while !self.levels.is_empty() {
            self.reduce(0)?;
            self.levels.pop();
        }
        self.reduce(0)?;
        self.entry = None;
        self.waiting = false;
        Ok(())
    }
    // SCIFUNC.C SciCalcFunctions, SIN/COS/TAN including Inv/Hyp.
    fn trig(&self, kind: Button) -> Result<f64> {
        let v = self.value;
        let unit = match self.angle {
            1 => 1.,
            2 => PI / 200.,
            _ => PI / 180.,
        };
        if self.hyperbolic {
            return checked(match (kind, self.inverse) {
                (Button::Sin, false) => v.sinh(),
                (Button::Cos, false) => v.cosh(),
                (Button::Sin, true) => v.asinh(),
                (Button::Cos, true) => v.acosh(),
                (_, true) if v.abs() >= 1. => return Err(INVALID),
                (_, true) => v.atanh(),
                _ => v.tanh(),
            });
        }
        if self.inverse {
            return checked(
                match kind {
                    Button::Sin => v.asin(),
                    Button::Cos => v.acos(),
                    _ => v.atan(),
                } / unit,
            );
        }
        let a = match self.angle {
            0 => v % 360.,
            2 => v % 400.,
            _ => v,
        } * unit;
        let (mut s, mut c) = a.sin_cos();
        if a.abs() >= 1. && s.abs() < 1e-15 {
            s = 0.
        }
        if c.abs() < 1e-15 {
            c = 0.
        }
        match kind {
            Button::Sin => Ok(s),
            Button::Cos => Ok(c),
            _ if c == 0. || (s / c).abs() > 1e15 => Err(UNDEFINED),
            _ => Ok(s / c),
        }
    }
    // SCISTAT.C StatFunctions. Two-pass deviation avoids cancellation of
    // large values and eliminates loss of significance for close samples.
    fn statistic(&self, kind: Button) -> Result<f64> {
        let n = self.stats.len() as f64;
        if n == 0. {
            return if kind == Button::Average {
                Err(ZERO_DIVISION)
            } else {
                Ok(0.)
            };
        }
        let sum: f64 = self.stats.iter().sum();
        let mean = sum / n;
        match kind {
            Button::Sum if self.inverse => Ok(self.stats.iter().map(|x| x * x).sum()),
            Button::Sum => Ok(sum),
            Button::Average if self.inverse => {
                Ok(self.stats.iter().map(|x| x * x).sum::<f64>() / n)
            }
            Button::Average => Ok(mean),
            _ if n < 2. => Ok(0.),
            _ => {
                let divisor = if self.inverse { n } else { n - 1. };
                Ok((self.stats.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / divisor).sqrt())
            }
        }
    }
    fn execute(&mut self, key: Button) -> Result {
        use Button::*;
        if self.error.is_some() {
            // SCIFUNC.C DisplayError and SCICOMM.C ProcessCommands
            // latch the error state until C or CE is pressed.
            if !matches!(key, Clear | ClearEntry) {
                return Ok(());
            }
            self.reset();
        }
        if matches!(key, Data | Average | Sum | Deviation) && !self.stats_open {
            return Ok(());
        }
        self.opening = false;
        if self.settled && key != Equals {
            self.settled = false;
            self.entry = None;
        }
        let v = self.value;
        let inv = self.inverse;
        let next = match key {
            Clear => {
                self.reset();
                return Ok(());
            }
            ClearEntry => 0.,
            Back => {
                if let Some(mut text) = self.entry.clone() {
                    text.pop();
                    if text.is_empty() || text == "-" {
                        text = "0".into()
                    }
                    return self.edit(text);
                }
                // The original BACK command truncates the last digit of
                // a previously evaluated result too.
                if !self.waiting {
                    return self.accept((v / self.base as f64).trunc());
                }
                return Ok(());
            }
            Digit(n) => return self.digit(n),
            Point => {
                let mut text = self.entry.clone().unwrap_or_else(|| "0".into());
                if self.base == 10 && !text.contains(['.', 'e']) {
                    text.push('.');
                    return self.edit(text);
                }
                return Ok(());
            }
            Exp => {
                let mut text = if v == 0. {
                    "1".to_owned()
                } else {
                    self.number()
                };
                if self.base == 10 && !text.contains('e') {
                    text.push('e');
                    return self.edit(text);
                }
                return Ok(());
            }
            Sign => return self.sign(),
            Equals => return self.equals(),
            Binary(op) => {
                let op = if op == Op::Left && inv {
                    self.inverse = false;
                    Op::Right
                } else {
                    op
                };
                return self.operator_key(op);
            }
            Open => {
                if self.levels.len() >= 25 {
                    return Err("Too many parentheses.");
                }
                if !self.waiting && (self.entry.is_some() || v != 0.) {
                    self.operator_key(Op::Mul)?;
                }
                self.levels.push(self.pending.len());
                self.opening = true;
                return self.accept(0.);
            }
            Close => {
                if self.levels.is_empty() {
                    return Err("Unmatched parenthesis.");
                }
                self.reduce(0)?;
                self.levels.pop();
                self.value
            }
            // SCIFUNC.C PERCENT uses the previous value for every operator.
            Percent => self.pending.last().map_or(0., |&(lhs, _)| v * (lhs / 100.)),
            Sqrt => v.sqrt(),
            Reciprocal if v == 0. => return Err(ZERO_DIVISION),
            Reciprocal => 1. / v,
            Store | AddMemory | ClearMemory => {
                self.memory = match key {
                    Store => v,
                    AddMemory => self.limit(self.memory + v)?,
                    _ => 0.,
                };
                self.entry = None;
                return Ok(());
            }
            Recall => self.memory,
            Pi if self.base != 10 => return Ok(()),
            Pi => {
                if inv {
                    2. * PI
                } else {
                    PI
                }
            }
            Square if !inv && v.abs() > 1e154 => return Err(OVERFLOW),
            Square => {
                if inv {
                    v.sqrt()
                } else {
                    v * v
                }
            }
            Cube if !inv && v.abs() > 1e102 => return Err(OVERFLOW),
            Cube => {
                if inv {
                    v.cbrt()
                } else {
                    v * v * v
                }
            }
            Sin | Cos | Tan => self.trig(key)?,
            Dms => {
                // SCIFUNC.C DMS. Carry a fraction just shy of one minute,
                // as occurs for binary representations of decimal input.
                let a = v.abs();
                let minutes = a.fract() * if inv { 100. } else { 60. };
                let (mut whole, mut secs) = (minutes.trunc(), minutes.fract());
                if secs > 1. - 1e-11 {
                    whole += 1.;
                    secs = 0.;
                }
                let tail = if inv {
                    whole / 60. + secs / 36.
                } else {
                    whole / 100. + secs * 0.006
                };
                (a.trunc() + tail).copysign(v)
            }
            Ln | Log if !inv && v <= 0. => return Err(UNDEFINED),
            Ln => {
                if inv {
                    v.exp()
                } else {
                    v.ln()
                }
            }
            Log => {
                if inv {
                    10f64.powf(v)
                } else {
                    v.log10()
                }
            }
            Factorial if v < 0. => return Err(INVALID),
            Factorial if v > 170. || v.fract() != 0. => return Err(OVERFLOW),
            Factorial => (2..=v as i32).fold(1., |acc, i| acc * f64::from(i)),
            Int => {
                if inv {
                    v.fract()
                } else {
                    v.trunc()
                }
            }
            Not if v.abs() > TOP_LONG => return Err(INVALID),
            Not => (!(self.bits(v) as i32)) as f64,
            Inverse => {
                self.inverse = !self.inverse;
                return Ok(());
            }
            Hyperbolic => {
                self.hyperbolic = !self.hyperbolic;
                return Ok(());
            }
            Exponential => {
                self.force_exp = !self.force_exp;
                self.entry = None;
                return Ok(());
            }
            Base(base) => {
                self.base = base;
                self.entry = None;
                self.value = self.limit(v)?;
                return Ok(());
            }
            Mode(mode) => {
                if self.base == 10 {
                    self.angle = mode
                } else {
                    self.word = mode;
                    self.value = self.limit(v)?;
                    self.entry = None;
                }
                return Ok(());
            }
            Data => {
                self.stats.push(v);
                self.entry = None;
                self.inverse = false;
                return Ok(());
            }
            Average | Sum | Deviation => self.statistic(key)?,
            Statistics => return Ok(()),
        };
        if matches!(
            key,
            ClearEntry
                | Sin
                | Cos
                | Tan
                | Int
                | Square
                | Cube
                | Log
                | Ln
                | Dms
                | Pi
                | Average
                | Sum
                | Deviation
        ) {
            self.inverse = false;
        }
        if matches!(key, ClearEntry | Sin | Cos | Tan) {
            self.hyperbolic = false;
        }
        self.accept(next)
    }
    pub fn press(&mut self, key: Button) {
        if let Err(err) = self.execute(key) {
            self.error = Some(err);
            self.entry = None;
        }
    }

    /// Paste a single number, including a negative RHS or scientific notation.
    /// Validate the whole string before changing state. A malformed clipboard
    /// should never clear the user's calculation or affect stored memory.
    pub fn paste(&mut self, raw: &str) -> Result {
        const BAD: &str = "The clipboard does not contain a valid number.";
        if raw.len() > 1024 {
            return Err(BAD);
        }
        let s = raw.trim().replace('−', "-").replace(',', ".");
        let v = if self.base == 10 {
            let v = s.parse::<f64>().map_err(|_| BAD)?;
            if !v.is_finite() {
                return Err(BAD);
            }
            v
        } else {
            let v = u32::from_str_radix(&s, self.base.into()).map_err(|_| BAD)?;
            v as f64
        };
        if self.error.is_some() {
            self.reset();
        }
        self.opening = false;
        self.accept(v)?;
        // Preserve explicit decimal padding on an ordinary numeric paste.
        // Canonicalize the integer part so "-.5" and "00.5" display correctly.
        if self.base == 10
            && !s.contains(['e', 'E'])
            && let Some((_, fraction)) = s.split_once('.')
            && fraction.len() < PRECISION
            && v.abs() < 1e13
        {
            self.entry = Some(format!("{:.0}.{fraction}", v.trunc()));
        }
        Ok(())
    }
}
