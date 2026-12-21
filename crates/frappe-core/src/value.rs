//! A field value as the pure kernels see it (M5).
//!
//! The PyO3 layer converts each Python value it hands to a kernel into a `Val`; the kernels never
//! touch Python. The conversions follow stock's `cint`, `flt` and `cstr`
//! (`frappe:frappe/utils/data.py`).

/// One value of a document field.
#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Null,
    /// `int` and `bool`.
    Int(i64),
    /// `float` and `Decimal`.
    Float(f64),
    Str(String),
    /// A list (a child table); only its length matters to the kernels.
    List(usize),
    /// Anything else (dates, times), as `str()` gives it.
    Other(String),
}

impl Val {
    pub fn is_null(&self) -> bool {
        matches!(self, Val::Null)
    }

    /// Python truthiness.
    pub fn truthy(&self) -> bool {
        match self {
            Val::Null => false,
            Val::Int(i) => *i != 0,
            Val::Float(f) => *f != 0.0,
            Val::Str(s) | Val::Other(s) => !s.is_empty(),
            Val::List(n) => *n > 0,
        }
    }

    /// `cint`: `int(float(s))`, 0 when that fails (`frappe:frappe/utils/data.py`, `cint`).
    pub fn cint(&self) -> i64 {
        match self {
            Val::Int(i) => *i,
            Val::Float(f) if f.is_finite() => f.trunc() as i64,
            Val::Str(s) | Val::Other(s) => parse_float(s).map(|f| f.trunc() as i64).unwrap_or(0),
            _ => 0,
        }
    }

    /// `flt` without precision: commas removed from text, 0.0 when it is not a number.
    pub fn flt(&self) -> f64 {
        match self {
            Val::Int(i) => *i as f64,
            Val::Float(f) => *f,
            Val::Str(s) | Val::Other(s) => parse_float(&s.replace(',', "")).unwrap_or(0.0),
            _ => 0.0,
        }
    }

    /// `cstr`: None becomes "", everything else `str()`.
    pub fn cstr(&self) -> String {
        match self {
            Val::Null => String::new(),
            Val::Int(i) => i.to_string(),
            Val::Float(f) => py_float(*f),
            Val::Str(s) | Val::Other(s) => s.clone(),
            Val::List(_) => "[...]".into(),
        }
    }
}

/// Python's `float(str)`: surrounding white space allowed, `inf` and `nan` accepted.
fn parse_float(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<f64>().ok()
}

/// `repr(float)` for the values a field takes.
pub fn py_float(f: f64) -> String {
    if f.is_finite() && f.fract() == 0.0 && f.abs() < 1e16 {
        format!("{f:.1}")
    } else {
        format!("{f}")
    }
}

/// `frappe.bold` (`frappe:frappe/__init__.py`): `<strong>{text}</strong>`.
pub fn bold(text: &str) -> String {
    format!("<strong>{text}</strong>")
}

/// `strip_html`: remove comments and anything enclosed in and including `<>`
/// (`frappe:frappe/utils/data.py:1835-1840`, `re.compile(r"(<!--.*?-->|<[^>]*>)")`; `.` does not
/// cross a line break).
pub fn strip_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let comment_end = tail.strip_prefix("<!--").and_then(|body| {
            let line = body.split('\n').next().unwrap_or("");
            line.find("-->").map(|end| 4 + end + 3)
        });
        if let Some(end) = comment_end {
            rest = &tail[end..];
            continue;
        }
        match tail.find('>') {
            Some(end) => rest = &tail[end + 1..],
            None => {
                out.push('<');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// `has_html_tags`: `<` followed by a letter, up to a `>` (`frappe:frappe/utils/html_utils.py:13,138-140`).
pub fn has_html_tags(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.iter().enumerate().any(|(i, &b)| {
        b == b'<'
            && bytes.get(i + 1).is_some_and(u8::is_ascii_alphabetic)
            && text[i..].contains('>')
    })
}

/// `escape_unfinished_tags(text)` (`frappe:frappe/utils/html_utils.py:143-148`): every `<`
/// before an ASCII letter becomes `&lt;` (`UNFINISHED_TAG_START_PATTERN`, :14). Document
/// `_sanitize_content` applies it to an editor field's value that has no complete tag
/// (`frappe:frappe/model/document.py:3481-3482`).
pub fn escape_unfinished_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '<' && chars.peek().is_some_and(char::is_ascii_alphabetic) {
            out.push_str("&lt;");
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot03_5b_escape_unfinished_tags_is_stocks() {
        // re.compile(r"<(?=[a-zA-Z])").sub("&lt;", text): ASCII letters only.
        assert_eq!(
            escape_unfinished_tags("q5b a <b and 1 < 2"),
            "q5b a &lt;b and 1 < 2"
        );
        assert_eq!(escape_unfinished_tags("<<a"), "<&lt;a");
        assert_eq!(escape_unfinished_tags("<é <1 <Z"), "<é <1 &lt;Z");
        assert_eq!(escape_unfinished_tags("plain"), "plain");
        assert!(!has_html_tags("q5b a <b and 1 < 2"));
    }

    #[test]
    fn doc_cint_flt_cstr_follow_stock() {
        assert_eq!(Val::Str(" 1.9 ".into()).cint(), 1);
        assert_eq!(Val::Str("abc".into()).cint(), 0);
        assert_eq!(Val::Null.cint(), 0);
        assert_eq!(Val::Float(-1.5).cint(), -1);
        assert_eq!(Val::Str("1,234.5".into()).flt(), 1234.5);
        assert_eq!(Val::Null.cstr(), "");
        assert_eq!(Val::Float(2.0).cstr(), "2.0");
        assert!(!Val::Str(String::new()).truthy());
        assert!(Val::List(1).truthy());
    }

    #[test]
    fn doc_strip_html_removes_tags_only() {
        assert_eq!(strip_html("<b>x</b> y"), "x y");
        assert_eq!(strip_html("a < b"), "a < b");
        assert_eq!(strip_html("<p></p>"), "");
    }
}
