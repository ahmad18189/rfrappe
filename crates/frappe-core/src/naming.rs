//! Document naming (M5): the autoname rules RFrappe builds and the hash name
//! (`frappe:frappe/model/naming.py`).

use crate::utils::num::{push_zeros, PyErrSpec};

/// What a DocType's `autoname` asks for (`set_new_name`, `frappe:frappe/model/naming.py:140-197`,
/// `set_name_from_naming_options`, `:206-230`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Autoname {
    /// Empty: a name only from `autoname()` or else the hash fallback.
    None,
    Hash,
    /// `field:<fieldname>`.
    Field(String),
    Prompt,
    Uuid,
    Autoincrement,
    /// Anything RFrappe does not build yet (`naming_series:`, `format:`, `#` series, ...).
    Unsupported(String),
}

impl Autoname {
    pub fn parse(autoname: &str) -> Autoname {
        let lower = autoname.to_lowercase();
        if autoname.is_empty() {
            Autoname::None
        } else if autoname == "hash" {
            Autoname::Hash
        } else if lower.starts_with("field:") {
            Autoname::Field(autoname[6..].to_string())
        } else if lower == "prompt" || lower.starts_with("prompt") {
            Autoname::Prompt
        } else if autoname == "UUID" {
            Autoname::Uuid
        } else if autoname == "autoincrement" {
            Autoname::Autoincrement
        } else {
            Autoname::Unsupported(autoname.to_string())
        }
    }

    /// Whether `set_new_name` keeps a name given in advance (`naming.py:158-159`).
    pub fn keeps_given_name(autoname: &str) -> bool {
        matches!(autoname.to_lowercase().as_str(), "prompt" | "uuid")
    }
}

/// `base64.b32hexencode(...).decode()`: RFC 4648 base32 with the extended-hex alphabet, padded.
pub fn b32hexencode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHIJKLMNOPQRSTUV";
    let mut out = String::new();
    for chunk in bytes.chunks(5) {
        let mut buf = [0u8; 5];
        buf[..chunk.len()].copy_from_slice(chunk);
        let n = buf.iter().fold(0u64, |acc, &b| (acc << 8) | b as u64);
        let chars = match chunk.len() {
            1 => 2,
            2 => 4,
            3 => 5,
            4 => 7,
            _ => 8,
        };
        for i in 0..8 {
            if i < chars {
                out.push(ALPHABET[((n >> (35 - 5 * i)) & 31) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// `make_autoname("hash")` (`frappe:frappe/model/naming.py:290-322`):
/// `(request_part + ts_part + random7)[:10]`. `deciseconds` is `int(time.time() * 10)`,
/// `random` seven random bytes, `request_part` the last character of the trace id or "".
pub fn hash_name(deciseconds: u64, random: &[u8; 7], request_part: &str) -> String {
    let ts = deciseconds % 32u64.pow(4);
    let ts_bytes = ts.to_be_bytes();
    let ts_part = b32hexencode(&ts_bytes[3..8]);
    let ts_part = ts_part[ts_part.len() - 3..].to_lowercase();
    let random_part = b32hexencode(random)[..7].to_lowercase();
    let mut name = format!("{request_part}{ts_part}{random_part}");
    name.truncate(10);
    name
}

/// `_field_autoname` (`frappe:frappe/model/naming.py:581-587`): the field's text, stripped.
pub fn field_autoname(value: &str) -> String {
    value.trim().to_string()
}

/// Why `validate_name` refused a name (`frappe:frappe/model/naming.py:501-528`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameError {
    /// `frappe.throw(...)`: a ValidationError; the message to translate and what fills it.
    Missing(&'static str, Vec<String>),
    /// `frappe.throw(..., frappe.NameError)`, likewise.
    Invalid(&'static str, Vec<String>),
}

/// `validate_name` for a text name.
pub fn validate_name(doctype: &str, name: &str, issingle: bool) -> Result<String, NameError> {
    if name.is_empty() {
        return Err(NameError::Missing(
            "No Name Specified for {0}",
            vec![doctype.into()],
        ));
    }
    if name.starts_with(&format!("New {doctype}")) {
        return Err(NameError::Invalid(
            "There were some errors setting the name, please contact the administrator",
            Vec::new(),
        ));
    }
    let name = name.trim();
    if !issingle && doctype == name && name != "DocType" {
        return Err(NameError::Invalid(
            "Name of {0} cannot be {1}",
            vec![doctype.into(), name.into()],
        ));
    }
    if name.contains(['<', '>']) {
        return Err(NameError::Invalid(
            "Name cannot contain special characters like {0}",
            vec!["'<', '>'".into()],
        ));
    }
    Ok(name.to_string())
}

/// `NamingSeries.__init__` (`frappe:frappe/model/naming.py:50-55`): a series without a `#` gets
/// the default number part `.#####`.
pub fn series_with_number(series: &str) -> String {
    if series.contains('#') {
        series.to_string()
    } else {
        format!("{series}.#####")
    }
}

/// The first check of `NamingSeries.validate` (`naming.py:58-62`): the series has a dot.
pub fn series_has_dot(series: &str) -> bool {
    series.contains('.')
}

/// The third check of `NamingSeries.validate` (`naming.py:74-78`), applied after the pattern.
pub fn series_hash_has_dot(series: &str) -> bool {
    !series.contains('#') || series.contains(".#")
}

/// `("%0" + str(digits) + "d") % current` (`getseries`, `naming.py:431-432`). A negative number of
/// digits is a `-` before the width: spaces on the right.
pub fn zero_pad(current: i64, digits: i64) -> Result<String, PyErrSpec> {
    let (sign, number) = (
        if current < 0 { "-" } else { "" },
        current.unsigned_abs().to_string(),
    );
    let width = usize::try_from(digits.unsigned_abs()).unwrap_or(usize::MAX);
    if width > isize::MAX as usize {
        return Err(PyErrSpec {
            class: "ValueError",
            message: "width too big".into(),
        });
    }
    let fill = width.saturating_sub(sign.len() + number.len());
    if digits < 0 {
        let spaces = push_zeros(String::new(), fill)?.replace('0', " ");
        return Ok(sign.to_string() + &number + &spaces);
    }
    Ok(push_zeros(sign.into(), fill)? + &number)
}

/// `determine_consecutive_week_number` (`naming.py:395-405`) on the month and the ISO week
/// `strftime("%V")` gives.
pub fn consecutive_week(month: u32, iso_week: &str) -> String {
    let w: i64 = iso_week.trim().parse().unwrap_or(0);
    if month == 1 && w >= 52 {
        "00".into()
    } else if month == 12 && w <= 1 {
        "53".into()
    } else {
        iso_week.to_string()
    }
}

/// The key/name split of `revert_series_if_last` (`naming.py:466-476`), before the prefix's
/// placeholders are resolved: `None` when the key has a `.#` but no run of `#` at all (stock
/// returns), else `(prefix, name)`.
pub fn revert_prefix(key: &str, name: &str) -> Option<(String, String)> {
    if !key.contains(".#") {
        return Some((key.to_string(), name.to_string()));
    }
    let (prefix, hashes) = key.rsplit_once('.').unwrap_or(("", key));
    if hashes.contains('#') {
        return Some((prefix.to_string(), name.to_string()));
    }
    let start = key.find('#')?;
    let run: String = key[start..].chars().take_while(|c| *c == '#').collect();
    Some((prefix.replace(&run, ""), name.replace(hashes, "")))
}

/// `name[boundary:]` and `name[:boundary]` with Python's code-point slicing.
pub fn split_at_chars(name: &str, boundary: usize) -> (String, String) {
    let head: String = name.chars().take(boundary).collect();
    let tail: String = name.chars().skip(boundary).collect();
    (head, tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_autoname_rules() {
        assert_eq!(
            Autoname::parse("field:title"),
            Autoname::Field("title".into())
        );
        assert_eq!(Autoname::parse("hash"), Autoname::Hash);
        assert_eq!(Autoname::parse("Prompt"), Autoname::Prompt);
        assert_eq!(Autoname::parse(""), Autoname::None);
        assert!(matches!(
            Autoname::parse("naming_series:"),
            Autoname::Unsupported(_)
        ));
        assert!(Autoname::keeps_given_name("Prompt"));
        assert!(!Autoname::keeps_given_name("field:title"));
    }

    #[test]
    fn doc_b32hex_matches_python() {
        assert_eq!(b32hexencode(&[0, 0, 0, 1, 2]), "00000082");
        assert_eq!(b32hexencode(b"f"), "CO======");
        assert_eq!(b32hexencode(b"foobar"), "CPNMUOJ1E8======");
    }

    #[test]
    fn doc_hash_name_is_ten_base32hex_characters() {
        let name = hash_name(17_000_000_000, &[0xff; 7], "");
        assert_eq!(name.len(), 10);
        assert!(name
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='v').contains(&c)));
        assert_eq!(&name[3..], "vvvvvvv");
        assert_eq!(hash_name(0, &[0; 7], "x"), "x000000000");
    }

    #[test]
    fn doc_validate_name() {
        assert_eq!(validate_name("M5 Order", " O-1 ", false), Ok("O-1".into()));
        assert!(matches!(
            validate_name("M5 Order", "", false),
            Err(NameError::Missing(..))
        ));
        assert!(matches!(
            validate_name("M5 Order", "M5 Order", false),
            Err(NameError::Invalid(..))
        ));
        assert!(matches!(
            validate_name("M5 Order", "a<b", false),
            Err(NameError::Invalid(..))
        ));
    }

    #[test]
    fn doc_naming_series_default_number_part() {
        assert_eq!(series_with_number("QA-.YY.-"), "QA-.YY.-.#####");
        assert_eq!(series_with_number("QA-.####"), "QA-.####");
        assert!(!series_has_dot("QA-"));
        assert!(series_hash_has_dot("QA-.###"));
        assert!(!series_hash_has_dot("QA-###"));
    }

    #[test]
    fn doc_getseries_zero_pad_matches_python_percent_d() {
        let pad = |current, digits| zero_pad(current, digits).unwrap();
        assert_eq!(pad(7, 5), "00007");
        assert_eq!(pad(123456, 3), "123456");
        assert_eq!(pad(-3, 5), "-0003");
        assert_eq!(pad(7, 0), "7");
        assert_eq!(pad(7, -3), "7  ");
        assert_eq!(pad(-7, -3), "-7 ");
        for digits in [65_535, 65_536, 100_000] {
            assert_eq!(pad(7, digits), "0".repeat(digits as usize - 1) + "7");
            assert_eq!(pad(-7, digits).len(), digits as usize);
            assert!(pad(-7, digits).starts_with("-00"));
        }
        assert_eq!(zero_pad(7, i64::MAX).unwrap_err().class, "MemoryError");
        assert_eq!(zero_pad(7, i64::MIN).unwrap_err().message, "width too big");
    }

    #[test]
    fn doc_consecutive_week_number() {
        assert_eq!(consecutive_week(1, "53"), "00");
        assert_eq!(consecutive_week(12, "01"), "53");
        assert_eq!(consecutive_week(6, "23"), "23");
    }

    #[test]
    fn doc_revert_series_if_last_prefix() {
        assert_eq!(
            revert_prefix("SINV-.####", "SINV-0001"),
            Some(("SINV-".into(), "SINV-0001".into()))
        );
        assert_eq!(
            revert_prefix("SINV-.####.-2021", "SINV-0001-2021"),
            Some(("SINV-.".into(), "SINV-0001".into()))
        );
        assert_eq!(
            revert_prefix("SINV-.YYYY.-", "SINV-2021-"),
            Some(("SINV-.YYYY.-".into(), "SINV-2021-".into()))
        );
        assert_eq!(
            split_at_chars("ab\u{e9}cd", 3),
            ("ab\u{e9}".into(), "cd".into())
        );
    }
}
