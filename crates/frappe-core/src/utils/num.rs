//! Numbers as `frappe.utils.data` treats them: Python's `round`, `repr(float)` and `%`, the three
//! rounding methods of `rounded` (frappe:frappe/utils/data.py:1242-1337) and the digits of
//! `fmt_money` (frappe:frappe/utils/data.py:1416-1500).
//!
//! A Python number reaches these kernels as a [`Num`]: an `int` that fits in 128 bits or a
//! `float`. Anything else is refused by the caller, which fails visibly.

/// A Python `int` (within 128 bits) or `float`, and which of the two it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Num {
    Int(i128),
    Float(f64),
}

/// A Python exception the kernel would raise, by class name and message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PyErrSpec {
    pub class: &'static str,
    pub message: String,
}

fn err(class: &'static str, message: impl Into<String>) -> PyErrSpec {
    PyErrSpec {
        class,
        message: message.into(),
    }
}

/// `out` with `n` more zeros. Rust's own ways to this end the process where Python raises: a width or a
/// precision of `format!` is at most 65,535 (a panic), and `repeat` and `with_capacity` abort when
/// there is no memory.
pub fn push_zeros(mut out: String, n: usize) -> Result<String, PyErrSpec> {
    out.try_reserve_exact(n)
        .map_err(|_| err("MemoryError", ""))?;
    out.extend(std::iter::repeat_n('0', n));
    Ok(out)
}

/// A value outside 128 bits, which the caller turns into a visible NotImplementedError.
pub const TOO_BIG: &str = "integer arithmetic past 128 bits is not built in RFrappe yet";

impl Num {
    pub fn as_f64(self) -> f64 {
        match self {
            Num::Int(i) => i as f64,
            Num::Float(f) => f,
        }
    }
    fn is_zero(self) -> bool {
        match self {
            Num::Int(i) => i == 0,
            Num::Float(f) => f == 0.0,
        }
    }
}

/// `repr(float)` (CPython's shortest round-trip form, `float_repr_style == "short"`).
pub fn py_repr_float(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let sci = format!("{:e}", x.abs());
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let digits = if digits.chars().all(|c| c == '0') {
        "0".to_string()
    } else {
        digits
    };
    let n = digits.len() as i32;
    let decpt = if digits == "0" { 1 } else { exp + 1 };
    let sign = if x.is_sign_negative() { "-" } else { "" };
    let body = if decpt <= -4 || decpt > 16 {
        let (first, rest) = digits.split_at(1);
        let e = decpt - 1;
        let frac = if rest.is_empty() {
            String::new()
        } else {
            format!(".{rest}")
        };
        format!(
            "{first}{frac}e{}{:02}",
            if e < 0 { '-' } else { '+' },
            e.abs()
        )
    } else if decpt <= 0 {
        format!("0.{}{}", "0".repeat((-decpt) as usize), digits)
    } else if decpt >= n {
        format!("{}{}.0", digits, "0".repeat((decpt - n) as usize))
    } else {
        let (a, b) = digits.split_at(decpt as usize);
        format!("{a}.{b}")
    };
    format!("{sign}{body}")
}

/// `str(n)` for a [`Num`].
pub fn py_str(n: Num) -> String {
    match n {
        Num::Int(i) => i.to_string(),
        Num::Float(f) => py_repr_float(f),
    }
}

/// `x % y` for floats (CPython `float_rem`): the result takes the divisor's sign.
pub fn py_fmod(x: f64, y: f64) -> Result<f64, PyErrSpec> {
    if y == 0.0 {
        return Err(err("ZeroDivisionError", "division by zero"));
    }
    let m = x % y;
    Ok(if m != 0.0 {
        if (y < 0.0) != (m < 0.0) {
            m + y
        } else {
            m
        }
    } else {
        0.0f64.copysign(y)
    })
}

/// The exact decimal expansion of a finite float, as (negative, integer digits, fraction digits).
fn exact_decimal(x: f64) -> (bool, String, String) {
    let s = format!("{:.1100}", x.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let frac = frac.trim_end_matches('0');
    (x.is_sign_negative(), int.to_string(), frac.to_string())
}

/// Round the decimal `negative int.frac` to `places` digits after the point (negative: before
/// it), ties to even or away from zero; returns the result as a decimal string.
fn round_decimal(negative: bool, int: &str, frac: &str, places: i64, half_even: bool) -> String {
    // All digits, and the index in them of the units digit's right edge.
    let mut digits: Vec<u8> = int.bytes().chain(frac.bytes()).map(|b| b - b'0').collect();
    let point = int.len() as i64;
    let keep = point.saturating_add(places); // digits kept from the left
    if keep < 0 {
        return if negative { "-0".into() } else { "0".into() };
    }
    let keep = keep as usize;
    if keep >= digits.len() {
        let mut out = String::new();
        if negative {
            out.push('-');
        }
        out.push_str(int);
        if !frac.is_empty() {
            out.push('.');
            out.push_str(frac);
        }
        return out;
    }
    let rest = &digits[keep..];
    let first = rest[0];
    let beyond_nonzero = rest[1..].iter().any(|d| *d != 0);
    let last_kept_odd = keep > 0 && digits[keep - 1] % 2 == 1;
    let up = match first.cmp(&5) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => beyond_nonzero || !half_even || last_kept_odd,
    };
    digits.truncate(keep);
    let mut digits = if digits.is_empty() { vec![0] } else { digits };
    let mut lead = 0usize; // digits added on the left by a carry
    if up {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, 1);
                lead = 1;
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    // Rebuild: the units digit sits at index point-1 (+lead); places < 0 pads zeros.
    let kept_before_point = (point as usize).min(keep) + lead;
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    let txt: String = digits.iter().map(|d| (b'0' + d) as char).collect();
    if keep as i64 <= point {
        out.push_str(&txt);
        out.push_str(&"0".repeat((point as usize) - keep.min(point as usize)));
        if keep == 0 && !up {
            return if negative { "-0".into() } else { "0".into() };
        }
    } else {
        let (a, b) = txt.split_at(kept_before_point);
        out.push_str(if a.is_empty() { "0" } else { a });
        out.push('.');
        out.push_str(b);
    }
    out
}

fn parse_rounded(s: &str) -> Result<f64, PyErrSpec> {
    let v: f64 = s.parse().unwrap_or(f64::NAN);
    if v.is_infinite() {
        return Err(err("OverflowError", "rounded value too large to represent"));
    }
    Ok(v)
}

/// `round(x, ndigits)` for a float (CPython `double_round`): ties to even on the exact value.
pub fn py_round(x: f64, ndigits: i64) -> Result<f64, PyErrSpec> {
    // NDIGITS_MAX and NDIGITS_MIN of Objects/floatobject.c.
    if ndigits > 323 {
        return Ok(x);
    }
    if ndigits < -308 {
        return Ok(0.0 * x);
    }
    if x == 0.0 || !x.is_finite() {
        return Ok(x);
    }
    if ndigits >= 0 {
        return parse_rounded(&format!("{:.*}", ndigits as usize, x));
    }
    let (neg, int, frac) = exact_decimal(x);
    parse_rounded(&round_decimal(neg, &int, &frac, ndigits, true))
}

/// `round(x)` for a float: the nearest integer, ties to even, as an integral float.
pub fn py_round_int(x: f64) -> Result<f64, PyErrSpec> {
    if x.is_nan() {
        return Err(err("ValueError", "cannot convert float NaN to integer"));
    }
    if x.is_infinite() {
        return Err(err(
            "OverflowError",
            "cannot convert float infinity to integer",
        ));
    }
    Ok(format!("{x:.0}").parse::<f64>().unwrap_or(x))
}

/// `math.floor(x)` for a float, as an integral float, with Python's errors.
fn py_floor(x: f64) -> Result<f64, PyErrSpec> {
    if x.is_nan() {
        return Err(err("ValueError", "cannot convert float NaN to integer"));
    }
    if x.is_infinite() {
        return Err(err(
            "OverflowError",
            "cannot convert float infinity to integer",
        ));
    }
    Ok(x.floor())
}

/// An integral float as a Python int.
fn int_of(x: f64) -> Result<Num, PyErrSpec> {
    if x.abs() < 1.7e38 {
        Ok(Num::Int(x as i128))
    } else {
        Err(err("NotImplementedError", TOO_BIG))
    }
}

/// `10 ** p` as Python computes it: an int for `p >= 0`, a float otherwise.
fn pow10(p: i64) -> Num {
    if (0..=38).contains(&p) {
        Num::Int(10i128.pow(p as u32))
    } else if p > 38 {
        Num::Float(f64::INFINITY) // only reachable through the overflow checks below
    } else {
        Num::Float(10f64.powf(p as f64))
    }
}

/// `int` to `float` as Python converts it for mixed arithmetic.
fn int_to_float(i: i128) -> f64 {
    i as f64
}

/// `num * 10**p` with Python's types.
fn times_pow10(num: Num, p: i64) -> Result<Num, PyErrSpec> {
    if p > 38 {
        return match num {
            Num::Float(f) if p > 308 => {
                let _ = f;
                Err(err("OverflowError", "int too large to convert to float"))
            }
            Num::Float(f) => Ok(Num::Float(f * format!("1e{p}").parse::<f64>().unwrap())),
            Num::Int(_) => Err(err("NotImplementedError", TOO_BIG)),
        };
    }
    Ok(match (num, pow10(p)) {
        (Num::Int(a), Num::Int(m)) => Num::Int(
            a.checked_mul(m)
                .ok_or_else(|| err("NotImplementedError", TOO_BIG))?,
        ),
        (Num::Float(a), Num::Int(m)) => Num::Float(a * int_to_float(m)),
        (Num::Int(a), Num::Float(m)) => Num::Float(int_to_float(a) * m),
        (Num::Float(a), Num::Float(m)) => Num::Float(a * m),
    })
}

/// The digits of an integer over `10**p`, correctly rounded: Python's true division of two ints.
/// Reading the quotient as a decimal is that rounding, for an integer of any size.
fn digits_over_pow10(digits: &str, p: i64) -> f64 {
    format!("{digits}e-{p}").parse().unwrap_or(f64::NAN)
}

/// Past 2**53 a float has no fraction: `math.floor` and `round` give that very integer.
fn is_large_integral(f: f64) -> bool {
    f.is_finite() && f.abs() >= 9_007_199_254_740_992.0
}

/// `int(f) / 10**p` for such a float.
fn large_over_pow10(f: f64, p: i64) -> Result<f64, PyErrSpec> {
    if p < 0 {
        return div_pow10(Num::Float(f), p);
    }
    Ok(digits_over_pow10(&format!("{f:.0}"), p))
}

/// `num / 10**p` (true division) with Python's types; always a float.
fn div_pow10(num: Num, p: i64) -> Result<f64, PyErrSpec> {
    if let (Num::Int(i), 0..) = (num, p) {
        return Ok(digits_over_pow10(&i.to_string(), p));
    }
    let divisor = match pow10(p) {
        Num::Int(m) => int_to_float(m),
        Num::Float(m) if p > 38 => {
            if p > 308 {
                return Err(err("OverflowError", "int too large to convert to float"));
            }
            let _ = m;
            format!("1e{p}").parse::<f64>().unwrap()
        }
        Num::Float(m) => m,
    };
    if divisor == 0.0 {
        // `10 ** p` of a negative p past the smallest float
        return Err(err("ZeroDivisionError", "division by zero"));
    }
    let n = match num {
        Num::Int(i) => int_to_float(i),
        Num::Float(f) => f,
    };
    Ok(n / divisor)
}

/// `_bankers_rounding_legacy` (frappe:frappe/utils/data.py:1263-1279). With `precision == 0`
/// the result is an int, as stock's `math.floor`/`round` return.
pub fn bankers_rounding_legacy(num: Num, precision: i64) -> Result<Num, PyErrSpec> {
    if let (Num::Int(i), 1..) = (num, precision) {
        return Ok(Num::Float(int_to_float(i))); // i * 10**p / 10**p, whole all the way
    }
    let scaled = if precision != 0 {
        times_pow10(num, precision)?
    } else {
        num
    };
    // round(x, 8): an int stays as it is.
    let x = match scaled {
        Num::Int(i) => Num::Int(i),
        Num::Float(f) => Num::Float(py_round(f, 8)?),
    };
    if let (Num::Float(f), true) = (x, precision != 0) {
        if is_large_integral(f) {
            return Ok(Num::Float(large_over_pow10(f, precision)?));
        }
    }
    let (floor_num, decimal_part) = match x {
        Num::Int(i) => (i, Num::Int(0)),
        Num::Float(f) => {
            let fl = py_floor(f)?;
            let fl_int = match int_of(fl)? {
                Num::Int(i) => i,
                Num::Float(_) => unreachable!(),
            };
            (fl_int, Num::Float(f - fl))
        }
    };
    let half = matches!(decimal_part, Num::Float(d) if d == 0.5);
    let result = if precision == 0 && half {
        Num::Int(if floor_num % 2 == 0 {
            floor_num
        } else {
            floor_num + 1
        })
    } else if half {
        Num::Int(floor_num + 1)
    } else {
        match x {
            Num::Int(i) => Num::Int(i),
            Num::Float(f) => int_of(py_round_int(f)?)?,
        }
    };
    if precision != 0 {
        Ok(Num::Float(div_pow10(result, precision)?))
    } else {
        Ok(result)
    }
}

/// `math.ulp(x)`.
fn ulp(x: f64) -> f64 {
    let x = x.abs();
    if x.is_nan() || x.is_infinite() {
        return x;
    }
    if x == f64::MAX {
        return x - f64::from_bits(x.to_bits() - 1);
    }
    f64::from_bits(x.to_bits() + 1) - x
}

/// `_round_away_from_zero` (frappe:frappe/utils/data.py:1282-1313), "Commercial Rounding".
pub fn round_away_from_zero(num: Num, precision: i64) -> Result<f64, PyErrSpec> {
    if num.is_zero() {
        return Ok(0.0);
    }
    let x = num.as_f64();
    let epsilon = ulp(x.abs());
    let rounding_step = 10f64.powf(-(precision as f64));
    if rounding_step.is_infinite() {
        // Python's `10.0 ** 400`
        return Err(err(
            "OverflowError",
            "(34, 'Numerical result out of range')",
        ));
    }
    if x.is_finite() && epsilon >= rounding_step / 4.0 {
        // Decimal(num).quantize(Decimal(1).scaleb(-precision)) with ROUND_HALF_UP, exactly.
        let (neg, int, frac) = match num {
            Num::Int(i) => (i < 0, i.unsigned_abs().to_string(), String::new()),
            Num::Float(f) => exact_decimal(f),
        };
        return Ok(round_decimal(neg, &int, &frac, precision, false)
            .parse::<f64>()
            .unwrap_or(f64::INFINITY));
    }
    py_round(x + epsilon.copysign(x), precision)
}

/// `_bankers_rounding` (frappe:frappe/utils/data.py:1316-1337), "Banker's Rounding".
pub fn bankers_rounding(num: Num, precision: i64) -> Result<f64, PyErrSpec> {
    if num.is_zero() {
        return Ok(0.0);
    }
    if let (Num::Int(i), 1..) = (num, precision) {
        // `epsilon = 2.0 ** (math.log(num, 2) - 52.0)` of the scaled int
        let scaled = int_to_float(i).abs().log2() + precision as f64 * 10f64.log2();
        if scaled - 52.0 >= 1024.0 {
            return Err(err(
                "OverflowError",
                "(34, 'Numerical result out of range')",
            ));
        }
        return Ok(int_to_float(i));
    }
    let negative = match num {
        Num::Int(i) => i < 0,
        Num::Float(f) => f < 0.0,
    };
    let abs = match num {
        // -2**127 has no opposite in this type; as a float it is exact.
        Num::Int(i) => i.checked_abs().map_or(Num::Float(2f64.powi(127)), Num::Int),
        Num::Float(f) => Num::Float(f.abs()),
    };
    let scaled = match times_pow10(abs, precision)? {
        Num::Int(i) => Num::Int(i),
        Num::Float(f) => Num::Float(py_round(f, 12)?),
    };
    if scaled.is_zero() {
        return Ok(0.0);
    }
    let x = scaled.as_f64();
    if matches!(scaled, Num::Float(f) if is_large_integral(f)) {
        return large_over_pow10(if negative { -x } else { x }, precision);
    }
    let (floor_num, decimal_part) = match scaled {
        Num::Int(i) => (i, 0.0),
        Num::Float(f) => {
            let fl = py_floor(f)?;
            match int_of(fl)? {
                Num::Int(i) => (i, f - fl),
                Num::Float(_) => unreachable!(),
            }
        }
    };
    let epsilon = 2f64.powf(x.ln() / 2f64.ln() - 52.0);
    let rounded = if epsilon < 0.5 && (decimal_part - 0.5).abs() < epsilon {
        Num::Int(if floor_num % 2 == 0 {
            floor_num
        } else {
            floor_num + 1
        })
    } else {
        match scaled {
            Num::Int(i) => Num::Int(i),
            Num::Float(f) => int_of(py_round_int(f)?)?,
        }
    };
    let signed = match rounded {
        Num::Int(i) => Num::Int(if negative { -i } else { i }),
        Num::Float(f) => Num::Float(if negative { -f } else { f }),
    };
    div_pow10(signed, precision)
}

/// The rounding methods of System Settings (frappe:frappe/utils/data.py:1247-1251).
pub const ROUNDING_METHODS: [&str; 3] = [
    "Banker's Rounding (legacy)",
    "Banker's Rounding",
    "Commercial Rounding",
];

/// `rounded` once precision and method are known; `None` for an unknown method (stock throws).
pub fn rounded(num: Num, precision: i64, method: &str) -> Option<Result<Num, PyErrSpec>> {
    match method {
        "Banker's Rounding" => Some(bankers_rounding(num, precision).map(Num::Float)),
        "Banker's Rounding (legacy)" => Some(bankers_rounding_legacy(num, precision)),
        "Commercial Rounding" => Some(round_away_from_zero(num, precision).map(Num::Float)),
        _ => None,
    }
}

/// `NUMBER_FORMAT_MAP` (frappe:frappe/utils/number_format.py:3-15): format, decimal separator,
/// thousands separator, precision; in stock's order.
pub const NUMBER_FORMAT_MAP: [(&str, &str, &str, i64); 11] = [
    ("#,###.##", ".", ",", 2),
    ("#.###,##", ",", ".", 2),
    ("# ###.##", ".", " ", 2),
    ("# ###,##", ",", " ", 2),
    ("#'###.##", ".", "'", 2),
    ("#, ###.##", ".", ", ", 2),
    ("#,##,###.##", ".", ",", 2),
    ("#,###.###", ".", ",", 3),
    ("#.###", "", ".", 0),
    ("#,###", "", ",", 0),
    ("#.########", ".", "", 8),
];

/// `NumberFormat` (frappe:frappe/utils/number_format.py:18-36).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumberFormat {
    pub precision: i64,
    pub decimal_separator: String,
    pub thousands_separator: String,
    pub string: String,
}

impl NumberFormat {
    /// `NumberFormat.from_string`; `None` where stock raises `KeyError(number_format)`.
    pub fn from_string(format: &str) -> Option<NumberFormat> {
        NUMBER_FORMAT_MAP
            .iter()
            .find(|(f, ..)| *f == format)
            .map(|(f, d, t, p)| NumberFormat {
                precision: *p,
                decimal_separator: d.to_string(),
                thousands_separator: t.to_string(),
                string: f.to_string(),
            })
    }
}

/// `"%.*f" % (precision, x)` (C's `%f`, exact).
pub fn percent_f(x: f64, precision: usize) -> Result<String, PyErrSpec> {
    if precision > i32::MAX as usize {
        return Err(err(
            "OverflowError",
            "Python int too large to convert to C int",
        ));
    }
    if x.is_nan() {
        return Ok("nan".into());
    }
    if x.is_infinite() {
        return Ok(if x > 0.0 { "inf".into() } else { "-inf".into() });
    }
    // A float has at most 1,074 digits after the point: the rest are zeros.
    let exact = precision.min(1100);
    push_zeros(format!("{x:.exact$}"), precision - exact)
}

/// The digits of `fmt_money` after the amount is a number and the precision is settled
/// (frappe:frappe/utils/data.py:1441-1489). `fraction_units` answers the currency's
/// `fraction_units` lookup (stock's `frappe.db.get_value(...) or 100`) and is only asked when
/// stock asks.
pub fn fmt_money_digits(
    amount: Num,
    precision: i64,
    nf: &NumberFormat,
    has_currency: bool,
    decimals_after: Option<String>,
    fraction_units: &mut dyn FnMut() -> Result<String, PyErrSpec>,
) -> Result<String, PyErrSpec> {
    let mut precision = precision;
    if !nf.decimal_separator.is_empty() {
        // str(round(amount % 1, precision)); given by the caller for other operand types.
        let decimals_after = match (decimals_after, amount) {
            (Some(d), _) => d,
            (None, Num::Int(i)) => i.rem_euclid(1).to_string(),
            (None, Num::Float(f)) => py_repr_float(py_round(py_fmod(f, 1.0)?, precision)?),
        };
        let parts: Vec<&str> = decimals_after.split('.').collect();
        let decimals = if parts.len() > 1 { parts[1] } else { parts[0] };
        let len = decimals.chars().count() as i64;
        if precision > 2 {
            if len < 3 {
                if has_currency {
                    precision = fraction_units()?.chars().count() as i64 - 1;
                } else {
                    precision = nf.precision;
                }
            } else if len < precision {
                precision = len;
            }
        }
    }
    if precision < 0 {
        return Err(err(
            "NotImplementedError",
            "fmt_money with a negative precision (\"%.*f\", frappe:frappe/utils/data.py:1456) is not built in RFrappe yet",
        ));
    }
    let as_float = amount.as_f64();
    let amount_str = percent_f(py_round(as_float, precision)?, precision as usize)?;
    let decimals = amount_str.split_once('.').map(|(_, d)| d).unwrap_or("");
    let parsed: f64 = parse_py_float(&amount_str);
    let minus = if parsed < 0.0 { "-" } else { "" };
    let whole = py_repr_float(parsed.abs());
    let mut rest: Vec<char> = whole.split('.').next().unwrap_or("").chars().collect();
    let mut parts: Vec<String> = Vec::new();
    if rest.len() > 3 {
        parts.push(rest[rest.len() - 3..].iter().collect());
        rest.truncate(rest.len() - 3);
        let val = if nf.string == "#,##,###.##" { 2 } else { 3 };
        while rest.len() > val {
            parts.push(rest[rest.len() - val..].iter().collect());
            rest.truncate(rest.len() - val);
        }
    }
    parts.push(rest.iter().collect());
    parts.reverse();
    let mut out = parts.join(&nf.thousands_separator);
    if precision != 0 && !nf.decimal_separator.is_empty() {
        out.push_str(&nf.decimal_separator);
        out.push_str(decimals);
    }
    if out != "0" {
        out = format!("{minus}{out}");
    }
    Ok(out)
}

/// `float(s)` for the strings `"%f"` and `repr` produce.
fn parse_py_float(s: &str) -> f64 {
    match s {
        "inf" => f64::INFINITY,
        "-inf" => f64::NEG_INFINITY,
        "nan" => f64::NAN,
        _ => s.parse().unwrap_or(0.0),
    }
}

/// `format_duration` once `seconds` is an int (frappe:frappe/utils/data.py:801-833).
pub fn format_duration(seconds: i128, hide_days: bool) -> String {
    let negative = seconds < 0;
    let seconds = seconds.unsigned_abs();
    let days = if hide_days { 0 } else { seconds / (3600 * 24) };
    let hours = if hide_days {
        seconds / 3600
    } else {
        (seconds % (3600 * 24)) / 3600
    };
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;
    let mut parts = Vec::new();
    for (v, unit) in [(days, "d"), (hours, "h"), (minutes, "m"), (secs, "s")] {
        if v != 0 {
            parts.push(format!("{v}{unit}"));
        }
    }
    let duration = parts.join(" ");
    if negative && !duration.is_empty() {
        format!("-{duration}")
    } else {
        duration
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot03_sizes_from_input_do_not_end_the_process() {
        // Python: "%.*f" % (precision, 0.1)
        for precision in [1100, 1101, 65_535, 65_536, 100_000] {
            let text = percent_f(0.1, precision).unwrap();
            assert_eq!(text.len(), precision + 2);
            assert!(text.starts_with("0.1000000000000000055511151231257827"));
            assert!(text.ends_with('0'));
        }
        assert_eq!(percent_f(2.5, 3).unwrap(), "2.500");
        assert_eq!(percent_f(f64::INFINITY, 65_536).unwrap(), "inf");
        assert_eq!(percent_f(0.1, 1 << 31).unwrap_err().class, "OverflowError");
        assert_eq!(
            push_zeros("1".into(), usize::MAX).unwrap_err(),
            err("MemoryError", "")
        );
        // fmt_money reaches it with a number format that has no decimals.
        let nf = NumberFormat::from_string("#,###").unwrap();
        let mut none = || unreachable!();
        assert_eq!(
            fmt_money_digits(Num::Float(1234.5), 65_536, &nf, false, None, &mut none).unwrap(),
            "1,234"
        );
    }

    #[test]
    fn bot03_rounding_at_the_ends_of_the_range() {
        for method in ROUNDING_METHODS {
            for precision in [i64::MIN, -400, 65_536, i64::MAX] {
                let _ = rounded(Num::Float(5.5), precision, method).unwrap();
                let _ = rounded(Num::Float(-1e300), precision, method).unwrap();
                let _ = rounded(Num::Int(i128::MIN), precision, method).unwrap();
            }
        }
        // 5.5 * 10**-400 is 0.0, and the way back divides by 0.0
        assert_eq!(
            bankers_rounding_legacy(Num::Float(5.5), -400)
                .unwrap_err()
                .class,
            "ZeroDivisionError"
        );
        assert_eq!(bankers_rounding(Num::Float(5.5), -400).unwrap(), 0.0);
        assert_eq!(
            round_away_from_zero(Num::Float(5.5), -400)
                .unwrap_err()
                .class,
            "OverflowError"
        );
        assert_eq!(round_away_from_zero(Num::Float(5.5), 65_536).unwrap(), 5.5);
        assert_eq!(
            bankers_rounding(Num::Float(5.5), 65_536).unwrap_err().class,
            "OverflowError"
        );
        assert_eq!(
            bankers_rounding(Num::Int(5), 65_536).unwrap_err().class,
            "OverflowError"
        );
        assert_eq!(bankers_rounding(Num::Int(5), 300).unwrap(), 5.0);
        assert_eq!(
            bankers_rounding(Num::Int(i128::MIN), 0).unwrap(),
            -(2f64.powi(127))
        );
        assert!(format_duration(i128::MIN, true).starts_with('-'));
    }

    #[test]
    fn bot03_repr_float_matches_python() {
        for (x, s) in [
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (0.1, "0.1"),
            (1e16, "1e+16"),
            (1234567890123456.0, "1234567890123456.0"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (1.5e-7, "1.5e-07"),
            (123.456, "123.456"),
            (1e22, "1e+22"),
            (f64::INFINITY, "inf"),
        ] {
            assert_eq!(py_repr_float(x), s, "{x}");
        }
    }

    #[test]
    fn bot03_1b_rounding_past_2_53_divides_whole_numbers_as_python_does() {
        let legacy = |x: f64, p| py_str(bankers_rounding_legacy(Num::Float(x), p).unwrap());
        assert_eq!(legacy(1e14, 2), "100000000000000.0");
        assert_eq!(legacy(-123456789012345.67, 2), "-123456789012345.69");
        assert_eq!(legacy(1e40, 2), "1e+40");
        assert_eq!(bankers_rounding(Num::Float(1e300), 2).unwrap(), 1e300);
        assert_eq!(bankers_rounding(Num::Int(10i128.pow(30)), 9).unwrap(), 1e30);
        // -2**127 has no positive counterpart in an i128.
        assert_eq!(
            bankers_rounding(Num::Int(i128::MIN), 2).unwrap(),
            -(2f64.powi(127))
        );
    }

    #[test]
    fn bot03_round_is_half_even_on_the_exact_value() {
        assert_eq!(py_round(2.675, 2).unwrap(), 2.67);
        assert_eq!(py_round(0.125, 2).unwrap(), 0.12);
        assert_eq!(py_round(0.375, 2).unwrap(), 0.38);
        assert_eq!(py_round(1250.0, -2).unwrap(), 1200.0);
        assert_eq!(py_round(1350.0, -2).unwrap(), 1400.0);
        assert_eq!(py_round(149.6, -2).unwrap(), 100.0);
        assert_eq!(py_round(-0.001, 2).unwrap().to_bits(), (-0.0f64).to_bits());
        assert_eq!(py_round_int(2.5).unwrap(), 2.0);
        assert_eq!(py_round_int(3.5).unwrap(), 4.0);
    }

    #[test]
    fn bot03_rounding_methods_follow_stock_doctests() {
        // frappe:frappe/utils/data.py:1135-1141 (flt doctests, legacy rounding)
        assert_eq!(
            bankers_rounding_legacy(Num::Float(43.5), 0).unwrap(),
            Num::Int(44)
        );
        assert_eq!(
            bankers_rounding_legacy(Num::Float(42.5), 0).unwrap(),
            Num::Int(42)
        );
        assert_eq!(
            bankers_rounding_legacy(Num::Float(10500.5666), 2).unwrap(),
            Num::Float(10500.57)
        );
        assert_eq!(
            bankers_rounding_legacy(Num::Int(5), 0).unwrap(),
            Num::Int(5)
        );
        assert_eq!(
            bankers_rounding_legacy(Num::Int(5), 2).unwrap(),
            Num::Float(5.0)
        );
        assert_eq!(bankers_rounding(Num::Float(2.5), 0).unwrap(), 2.0);
        assert_eq!(bankers_rounding(Num::Float(-3.5), 0).unwrap(), -4.0);
        assert_eq!(round_away_from_zero(Num::Float(2.5), 0).unwrap(), 3.0);
        assert_eq!(round_away_from_zero(Num::Float(-2.5), 0).unwrap(), -3.0);
        assert_eq!(round_away_from_zero(Num::Float(1.005), 2).unwrap(), 1.01);
        assert!(rounded(Num::Int(1), 0, "nope").is_none());
    }

    #[test]
    fn bot03_fmt_money_digits_group_as_stock() {
        let nf = NumberFormat::from_string("#,###.##").unwrap();
        let mut none = || -> Result<String, PyErrSpec> { unreachable!() };
        assert_eq!(
            fmt_money_digits(Num::Float(-1234567.891), 2, &nf, false, None, &mut none).unwrap(),
            "-1,234,567.89"
        );
        let inr = NumberFormat::from_string("#,##,###.##").unwrap();
        assert_eq!(
            fmt_money_digits(Num::Int(12345678), 2, &inr, false, None, &mut none).unwrap(),
            "1,23,45,678.00"
        );
        let none_dec = NumberFormat::from_string("#,###").unwrap();
        assert_eq!(
            fmt_money_digits(Num::Float(0.4), 0, &none_dec, false, None, &mut none).unwrap(),
            "0"
        );
        assert!(NumberFormat::from_string("#").is_none());
    }

    #[test]
    fn bot03_format_duration_as_stock() {
        assert_eq!(format_duration(12885, false), "3h 34m 45s");
        assert_eq!(format_duration(-12885, false), "-3h 34m 45s");
        assert_eq!(format_duration(90000, false), "1d 1h");
        assert_eq!(format_duration(90000, true), "25h");
        assert_eq!(format_duration(0, false), "");
    }
}
