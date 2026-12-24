//! Text helpers of `frappe.utils` (frappe:frappe/utils/data.py, frappe:frappe/utils/__init__.py):
//! escaping, tag stripping, e-mail and phone patterns, URL quoting. Stock's regular expressions
//! are rebuilt as scanners with the same matches; each says which pattern it stands for.

use sha2::{Digest, Sha256};

/// `str.isspace()` for one character: Unicode White_Space plus the information separators
/// U+001C..U+001F, which Python also counts.
pub fn py_isspace(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// `str.strip()` (no argument).
pub fn py_strip(s: &str) -> &str {
    s.trim_matches(py_isspace)
}

/// `strip` (frappe:frappe/utils/data.py:2589-2595): zero-width marks removed, then `strip(chars)`.
pub fn strip(val: &str, chars: Option<&str>) -> String {
    let cleaned = val.replace(['\u{feff}', '\u{200b}'], "");
    match chars {
        None => py_strip(&cleaned).to_string(),
        Some(set) => cleaned.trim_matches(|c| set.contains(c)).to_string(),
    }
}

/// `escape_html` (frappe:frappe/utils/data.py:1843-1859).
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '>' => out.push_str("&gt;"),
            '<' => out.push_str("&lt;"),
            _ => out.push(c),
        }
    }
    out
}

/// `strip_html_tags` (frappe:frappe/utils/__init__.py:550-552, `\<[^>]*\>` removed).
pub fn strip_html_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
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

/// `sha256_hash` of bytes (frappe:frappe/utils/data.py:2657-2661).
pub fn sha256_hex(input: &[u8]) -> String {
    Sha256::digest(input)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

const ALPHANUMERIC: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

/// `random_string` (frappe:frappe/utils/__init__.py:377-383): `length` characters drawn uniformly
/// from ASCII letters and digits with the operating system's random source, as `secrets.choice`.
pub fn random_string(length: usize) -> std::io::Result<String> {
    use std::io::Read;
    let mut source = std::fs::File::open("/dev/urandom")?;
    let mut out = String::new();
    out.try_reserve_exact(length)?; // no room: ErrorKind::OutOfMemory
    let mut byte = [0u8; 1];
    while out.len() < length {
        source.read_exact(&mut byte)?;
        // 248 = 4 * 62: reject the tail so every character is equally likely.
        if byte[0] < 248 {
            out.push(ALPHANUMERIC[(byte[0] % 62) as usize] as char);
        }
    }
    Ok(out)
}

/// `get_table_name` (frappe:frappe/utils/__init__.py:1165-1171).
pub fn table_name(name: &str, wrap_in_backticks: bool) -> String {
    let name = if name.starts_with("__") {
        name.to_string()
    } else {
        format!("tab{name}")
    };
    if wrap_in_backticks {
        format!("`{name}`")
    } else {
        name
    }
}

/// `FORMULA_TRIGGER_CHARS` (frappe:frappe/utils/csvutils.py:15).
const FORMULA_TRIGGERS: [char; 6] = ['=', '+', '-', '@', '\t', '\r'];

/// `escape_formula_injection` for a string (frappe:frappe/utils/csvutils.py:18-22).
pub fn escape_formula(value: &str) -> Option<String> {
    value
        .starts_with(FORMULA_TRIGGERS)
        .then(|| format!("'{value}"))
}

/// `unescape_formula_injection` for a string (frappe:frappe/utils/csvutils.py:25-43).
pub fn unescape_formula(value: &str) -> &str {
    let mut chars = value.chars();
    if chars.next() == Some('\'') && value.chars().count() > 1 {
        let rest = &value[1..];
        if rest.starts_with(FORMULA_TRIGGERS) {
            return rest;
        }
    }
    value
}

/// `PHONE_NUMBER_PATTERN.match` after `strip()` (frappe:frappe/utils/__init__.py:48,218-234):
/// `([0-9\ \+\_\-\,\.\*\#\(\)]){1,20}$`.
pub fn is_phone_number(stripped: &str) -> bool {
    let allowed = |c: char| c.is_ascii_digit() || " +_-,.*#()".contains(c);
    let body = stripped.strip_suffix('\n').unwrap_or(stripped);
    let n = body.chars().count();
    (1..=20).contains(&n) && body.chars().all(allowed)
}

fn email_local(c: char) -> bool {
    c.is_ascii_alphanumeric() || "!#$%&'*+/=?^_`{|}~-".contains(c) || ignorecase_letter(c)
}

/// Characters outside ASCII that `[a-z]` matches under `re.IGNORECASE` (simple case folding).
fn ignorecase_letter(c: char) -> bool {
    matches!(c, '\u{130}' | '\u{131}' | '\u{17f}' | '\u{212a}')
}

fn label_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || ignorecase_letter(c)
}

/// `EMAIL_MATCH_PATTERN.match(addr)` (frappe:frappe/utils/__init__.py:52-55): whether a prefix of
/// `addr` is `local@label.(label.)*label`. The local part runs to the first `@`; the domain needs
/// one valid label, a dot and then a letter or digit.
pub fn email_match(addr: &str) -> bool {
    let Some((local, domain)) = addr.split_once('@') else {
        return false;
    };
    if local.is_empty()
        || !local
            .split('.')
            .all(|a| !a.is_empty() && a.chars().all(email_local))
    {
        return false;
    }
    let Some((label, after)) = domain.split_once('.') else {
        return false;
    };
    let valid_label = !label.is_empty()
        && label.chars().all(|c| label_char(c) || c == '-')
        && label.chars().next().is_some_and(label_char)
        && label.chars().last().is_some_and(label_char);
    valid_label && after.chars().next().is_some_and(label_char)
}

/// `check_format` (frappe:frappe/utils/__init__.py:896-909), on characters as Python indexes.
pub fn check_format(email_id: &str) -> bool {
    let chars: Vec<char> = email_id.chars().collect();
    let Some(at) = chars.iter().rposition(|c| *c == '@') else {
        return false;
    };
    let Some(dot) = chars.iter().rposition(|c| *c == '.') else {
        return false;
    };
    at > 0 && dot > at && chars.len() - at > 4
}

/// `get_name_from_email_string` (frappe:frappe/utils/__init__.py:912-917).
pub fn name_from_email_string(email_string: &str, email_id: &str) -> String {
    let replaced = if email_id.is_empty() {
        // str.replace("", "") leaves the text as it is.
        email_string.to_string()
    } else {
        email_string.replace(email_id, "")
    };
    // EMAIL_NAME_PATTERN = [^A-Za-z0-9\u00C0-\u024F\/\_\' ]+, removed.
    let kept: String = replaced
        .chars()
        .filter(|c| {
            c.is_ascii_alphanumeric()
                || ('\u{c0}'..='\u{24f}').contains(c)
                || matches!(c, '/' | '_' | '\'' | ' ')
        })
        .collect();
    let name = py_strip(&kept);
    if name.is_empty() {
        email_id.to_string()
    } else {
        name.to_string()
    }
}

/// `EMAIL_STRING_PATTERN.findall` (frappe:frappe/utils/__init__.py:44):
/// `([a-zA-Z0-9_.+-]+@[a-zA-Z0-9-]+\.[a-zA-Z0-9-.]+)`.
pub fn find_emails(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let local = |c: char| c.is_ascii_alphanumeric() || "_.+-".contains(c);
    let dom1 = |c: char| c.is_ascii_alphanumeric() || c == '-';
    let dom2 = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '.';
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !local(chars[i]) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < chars.len() && local(chars[j]) {
            j += 1;
        }
        let mut matched = None;
        if j < chars.len() && chars[j] == '@' {
            let mut k = j + 1;
            while k < chars.len() && dom1(chars[k]) {
                k += 1;
            }
            if k > j + 1 && k < chars.len() && chars[k] == '.' {
                let mut m = k + 1;
                while m < chars.len() && dom2(chars[m]) {
                    m += 1;
                }
                if m > k + 1 {
                    matched = Some(m);
                }
            }
        }
        match matched {
            Some(m) => {
                out.push(chars[i..m].iter().collect());
                i = m;
            }
            None => i = j.max(i + 1),
        }
    }
    out
}

/// `split_emails` (frappe:frappe/utils/__init__.py:299-310): tabs and line breaks become spaces,
/// then the text is split at each `,` or `\n` followed by balanced double quotes
/// (`[,\n](?=(?:[^"]|"[^"]*")*$)`), each part stripped as `frappe.utils.strip` does.
pub fn split_emails(txt: &str) -> Vec<String> {
    let s: String = txt
        .chars()
        .map(|c| {
            if matches!(c, '\t' | '\n' | '\r') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let chars: Vec<char> = s.chars().collect();
    // Quotes from each position to the end.
    let mut quotes_after = vec![0usize; chars.len() + 1];
    for i in (0..chars.len()).rev() {
        quotes_after[i] = quotes_after[i + 1] + usize::from(chars[i] == '"');
    }
    let mut parts = Vec::new();
    let mut current = String::new();
    for (i, c) in chars.iter().enumerate() {
        if (*c == ',' || *c == '\n') && quotes_after[i + 1].is_multiple_of(2) {
            parts.push(std::mem::take(&mut current));
        } else {
            current.push(*c);
        }
    }
    parts.push(current);
    parts
        .into_iter()
        .map(|p| strip(&p, None))
        .filter(|p| !p.is_empty())
        .collect()
}

/// `urllib.parse.quote(s, safe)` on UTF-8 bytes.
pub fn quote(s: &str, safe: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        let c = b as char;
        if b.is_ascii_alphanumeric() || "_.-~".contains(c) || (b < 128 && safe.contains(c)) {
            out.push(c);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `quoted` (frappe:frappe/utils/data.py:2563-2568).
pub fn quoted(url: &str) -> String {
    quote(url, "~@#$&()*!+=:;,.?/'")
}

/// `slug` (frappe:frappe/desk/utils.py:32-33) for the ASCII and Unicode text Python lowercases
/// the same way.
pub fn slug(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}

/// `url_contains_port` (frappe:frappe/utils/data.py:2045-2051).
pub fn url_contains_port(url: &str) -> bool {
    url.split(':').count() > 2
}

/// `re.sub(r"\b(veinti)?uno(?= mil| bill)", ...)` of frappe:frappe/utils/data.py:1619-1620.
pub fn spanish_apocope(text: &str) -> String {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let boundary = i == 0 || !word(chars[i - 1]);
        let rest: String = chars[i..].iter().collect();
        if boundary {
            for (prefix, replacement) in [("veintiuno", "veintiún"), ("uno", "un")] {
                if let Some(after) = rest.strip_prefix(prefix) {
                    if after.starts_with(" mil") || after.starts_with(" bill") {
                        out.push_str(replacement);
                        i += prefix.chars().count();
                        continue;
                    }
                }
            }
        }
        if i < chars.len() {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot03_escape_and_strip_as_stock() {
        assert_eq!(
            escape_html("<h1>'a'&\"b\"</h1>"),
            "&lt;h1&gt;&apos;a&apos;&amp;&quot;b&quot;&lt;/h1&gt;"
        );
        assert_eq!(strip_html_tags("<b>x</b> < y"), "x < y");
        assert_eq!(strip(",hello,bye,", Some(",")), "hello,bye");
        assert_eq!(strip("\u{200b} x \u{1f}", None), "x");
        assert_eq!(table_name("__Auth", true), "`__Auth`");
        assert_eq!(table_name("User", false), "tabUser");
    }

    #[test]
    fn bot03_email_patterns_as_stock() {
        assert!(email_match("a.b+c@example.com"));
        assert!(email_match("a@b.c trailing"));
        assert!(!email_match("a..b@example.com"));
        assert!(!email_match("a@-b.com"));
        assert!(!email_match("a@b"));
        assert!(check_format("ab@cd.ef"));
        assert!(!check_format("a@b.c"));
        assert_eq!(
            find_emails("x <a.b@c-d.org>, y@z.io"),
            ["a.b@c-d.org", "y@z.io"]
        );
        assert_eq!(
            split_emails("\"Doe, J\" <j@x.com>, k@y.com\nl@z.com"),
            ["\"Doe, J\" <j@x.com>", "k@y.com l@z.com"]
        );
        assert_eq!(name_from_email_string("John <j@x.com>", "j@x.com"), "John");
        assert!(is_phone_number("+91 (22) 1234-5678"));
        assert!(!is_phone_number("12a"));
    }

    #[test]
    fn bot03_spanish_apocope_as_stock_regex() {
        assert_eq!(spanish_apocope("veintiuno mil"), "veintiún mil");
        assert_eq!(spanish_apocope("uno billón"), "un billón");
        assert_eq!(spanish_apocope("treintaiuno mil"), "treintaiuno mil");
        assert_eq!(spanish_apocope("uno"), "uno");
    }

    #[test]
    fn bot03_random_string_and_hash() {
        assert_eq!(
            random_string(usize::MAX).unwrap_err().kind(),
            std::io::ErrorKind::OutOfMemory
        );
        let s = random_string(40).unwrap();
        assert_eq!(s.len(), 40);
        assert!(s.bytes().all(|b| ALPHANUMERIC.contains(&b)));
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(quote("a b/é", ""), "a%20b%2F%C3%A9");
        assert_eq!(quoted("/files/my file.jpg"), "/files/my%20file.jpg");
        assert_eq!(escape_formula("=1").as_deref(), Some("'=1"));
        assert_eq!(unescape_formula("'+91"), "+91");
    }
}
