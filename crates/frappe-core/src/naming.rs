//! Document naming (M5): the autoname rules RFrappe builds and the hash name
//! (`frappe:frappe/model/naming.py`).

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
    /// `frappe.throw(...)`: a ValidationError.
    Missing(String),
    /// `frappe.throw(..., frappe.NameError)`.
    Invalid(String),
}

/// `validate_name` for a text name.
pub fn validate_name(doctype: &str, name: &str, issingle: bool) -> Result<String, NameError> {
    if name.is_empty() {
        return Err(NameError::Missing(format!(
            "No Name Specified for {doctype}"
        )));
    }
    if name.starts_with(&format!("New {doctype}")) {
        return Err(NameError::Invalid(
            "There were some errors setting the name, please contact the administrator".into(),
        ));
    }
    let name = name.trim();
    if !issingle && doctype == name && name != "DocType" {
        return Err(NameError::Invalid(format!(
            "Name of {doctype} cannot be {name}"
        )));
    }
    if name.contains(['<', '>']) {
        return Err(NameError::Invalid(
            "Name cannot contain special characters like '<', '>'".into(),
        ));
    }
    Ok(name.to_string())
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
            Err(NameError::Missing(_))
        ));
        assert!(matches!(
            validate_name("M5 Order", "M5 Order", false),
            Err(NameError::Invalid(_))
        ));
        assert!(matches!(
            validate_name("M5 Order", "a<b", false),
            Err(NameError::Invalid(_))
        ));
    }
}
