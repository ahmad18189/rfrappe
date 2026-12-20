//! `clean_html` (frappe:frappe/utils/html_utils.py:30-57), which stock runs on every message it
//! shows (frappe:frappe/utils/messages.py:68-77).
//!
//! Stock calls `nh3.clean` (ammonia, through html5ever) with a tag allow-list, `script` and
//! `style` removed with their content, comments stripped and the default `link_rel`
//! (`noopener noreferrer`). Rebuilding html5ever's tree construction is out of scope, so this is
//! the subset whose result does not depend on it: well-nested allowed tags, `a` with a URL RFrappe
//! can classify, text without character references. Anything else is `Err(what)`, and the caller
//! fails visibly. Each case is checked against nh3 0.3.8 in the tests below.

const ALLOWED: &[&str] = &[
    "div", "p", "br", "ul", "ol", "li", "strong", "b", "em", "i", "u", "table", "thead", "tbody",
    "td", "tr", "a",
];
/// Elements whose placement html5ever rearranges (tables, implied end tags); not built.
const TREE_SENSITIVE: &[&str] = &[
    "table", "thead", "tbody", "td", "tr", "p", "li", "div", "ul", "ol",
];
/// ammonia's default attributes: generic `lang` and `title`, `a` also `href` and `hreflang`.
const GENERIC_ATTRIBUTES: &[&str] = &["lang", "title"];
const LINK_REL: &str = "noopener noreferrer";

fn escape_text(text: &str, out: &mut String) -> Result<(), String> {
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '&' => {
                if chars
                    .peek()
                    .is_some_and(|n| n.is_ascii_alphanumeric() || *n == '#')
                {
                    return Err("character references in message text".into());
                }
                out.push_str("&amp;");
            }
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '\0' => return Err("NUL in message text".into()),
            c => out.push(c),
        }
    }
    Ok(())
}

fn escape_attribute(value: &str, out: &mut String) -> Result<(), String> {
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '&' => {
                if chars
                    .peek()
                    .is_some_and(|n| n.is_ascii_alphanumeric() || *n == '#')
                {
                    return Err("character references in an attribute".into());
                }
                out.push_str("&amp;");
            }
            '"' => out.push_str("&quot;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            c => out.push(c),
        }
    }
    Ok(())
}

/// Whether ammonia keeps an `href`: relative URLs pass, absolute ones need an allowed scheme.
fn href_allowed(url: &str) -> Result<bool, String> {
    let trimmed = url.trim();
    if trimmed != url || url.chars().any(|c| c.is_control()) {
        return Err("an href with surrounding space or control characters".into());
    }
    let scheme_end = url.find(':');
    let path_start = url.find(['/', '?', '#']);
    match scheme_end {
        Some(i) if path_start.is_none_or(|p| i < p) => {
            let scheme = url[..i].to_ascii_lowercase();
            Ok(matches!(
                scheme.as_str(),
                "http" | "https" | "mailto" | "tel"
            ))
            .and_then(|ok| {
                if ok {
                    Ok(true)
                } else {
                    Err(format!("an href with the scheme {scheme:?}"))
                }
            })
        }
        _ => Ok(true),
    }
}

struct Tag {
    name: String,
    end: bool,
    self_closing: bool,
    attributes: Vec<(String, String)>,
}

/// Parse one tag starting after `<`; returns the tag and the bytes consumed after `<`.
fn parse_tag(s: &str) -> Result<(Tag, usize), String> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let end = bytes.first() == Some(&b'/');
    if end {
        i += 1;
    }
    let start = i;
    while i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
        i += 1;
    }
    let name = s[start..i].to_ascii_lowercase();
    let mut attributes: Vec<(String, String)> = Vec::new();
    let mut self_closing = false;
    loop {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        match bytes.get(i) {
            None => return Err("an unterminated tag".into()),
            Some(b'>') => {
                return Ok((
                    Tag {
                        name,
                        end,
                        self_closing,
                        attributes,
                    },
                    i + 1,
                ))
            }
            Some(b'/') if bytes.get(i + 1) == Some(&b'>') => {
                self_closing = true;
                i += 1;
            }
            Some(_) if end => return Err("attributes on an end tag".into()),
            Some(_) => {
                let a = i;
                while i < bytes.len()
                    && !bytes[i].is_ascii_whitespace()
                    && !matches!(bytes[i], b'=' | b'>' | b'/')
                {
                    i += 1;
                }
                let key = s[a..i].to_ascii_lowercase();
                if key.is_empty()
                    || !key
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                {
                    return Err("an unusual attribute name".into());
                }
                let mut value = String::new();
                if bytes.get(i) == Some(&b'=') {
                    i += 1;
                    match bytes.get(i) {
                        Some(q @ (b'"' | b'\'')) => {
                            let close = s[i + 1..]
                                .find(*q as char)
                                .ok_or("an unterminated attribute")?;
                            value = s[i + 1..i + 1 + close].to_string();
                            i += close + 2;
                        }
                        Some(_) => {
                            let a = i;
                            while i < bytes.len()
                                && !bytes[i].is_ascii_whitespace()
                                && bytes[i] != b'>'
                            {
                                i += 1;
                            }
                            value = s[a..i].to_string();
                            if value.contains(['"', '\'', '<', '=', '`']) {
                                return Err("an unusual unquoted attribute".into());
                            }
                        }
                        None => return Err("an unterminated tag".into()),
                    }
                }
                if attributes.iter().any(|(k, _)| *k == key) {
                    return Err("a repeated attribute".into());
                }
                attributes.push((key, value));
            }
        }
    }
}

/// `clean_html(html)` for the subset described in the module comment.
pub fn clean_html(html: &str) -> Result<String, String> {
    let mut out = String::with_capacity(html.len() + 32);
    let mut open: Vec<String> = Vec::new();
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        escape_text(&rest[..lt], &mut out)?;
        let after = &rest[lt + 1..];
        if let Some(comment) = after.strip_prefix("!--") {
            let close = comment.find("-->").ok_or("an unterminated comment")?;
            rest = &comment[close + 3..];
            continue;
        }
        let starts_tag = match after.as_bytes().first() {
            Some(b) if b.is_ascii_alphabetic() => true,
            Some(b'/') => after
                .as_bytes()
                .get(1)
                .is_some_and(|b| b.is_ascii_alphabetic()),
            Some(b'!' | b'?') => return Err("markup declarations".into()),
            _ => false,
        };
        if !starts_tag {
            out.push_str("&lt;");
            rest = after;
            continue;
        }
        let (tag, used) = parse_tag(after)?;
        rest = &after[used..];
        if matches!(tag.name.as_str(), "script" | "style") {
            return Err(format!("<{}> content removal", tag.name));
        }
        if !ALLOWED.contains(&tag.name.as_str()) {
            return Err(format!("the disallowed tag <{}>", tag.name));
        }
        if TREE_SENSITIVE.contains(&tag.name.as_str()) && !tag.end && !open.is_empty() {
            return Err(format!("<{}> nested in other elements", tag.name));
        }
        if tag.end {
            if tag.name == "br" {
                return Err("</br>".into());
            }
            match open.pop() {
                Some(top) if top == tag.name => out.push_str(&format!("</{}>", tag.name)),
                _ => return Err("mis-nested end tags".into()),
            }
            continue;
        }
        if tag.self_closing && tag.name != "br" {
            return Err(format!("a self-closing <{}>", tag.name));
        }
        if tag.name == "a" && open.iter().any(|t| t == "a") {
            return Err("nested links".into());
        }
        out.push('<');
        out.push_str(&tag.name);
        for (key, value) in &tag.attributes {
            let keep = GENERIC_ATTRIBUTES.contains(&key.as_str())
                || (tag.name == "a"
                    && (key == "hreflang" || (key == "href" && href_allowed(value)?)));
            if keep {
                out.push(' ');
                out.push_str(key);
                out.push_str("=\"");
                escape_attribute(value, &mut out)?;
                out.push('"');
            }
        }
        if tag.name == "a" {
            out.push_str(&format!(" rel=\"{LINK_REL}\""));
        }
        out.push('>');
        if tag.name != "br" {
            open.push(tag.name);
        }
    }
    escape_text(rest, &mut out)?;
    // html5ever closes what is still open at the end of the fragment.
    while let Some(top) = open.pop() {
        out.push_str(&format!("</{top}>"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected values are nh3 0.3.8's output (`frappe.utils.html_utils.clean_html` on the
    // stock bench).
    #[test]
    fn doc_clean_html_matches_nh3_on_message_shapes() {
        let cases = [
            ("Value cannot be negative for M5 Order: <strong>Amount</strong>", "Value cannot be negative for M5 Order: <strong>Amount</strong>"),
            (
                "<a href=\"http://m5a.localhost:8000/desk/m5-order/O-4\">O-4</a> & x",
                "<a href=\"http://m5a.localhost:8000/desk/m5-order/O-4\" rel=\"noopener noreferrer\">O-4</a> &amp; x",
            ),
            (
                "You must <a href='https://docs.frappe.io/x' target='_blank'> Cancel </a> it first.",
                "You must <a href=\"https://docs.frappe.io/x\" rel=\"noopener noreferrer\"> Cancel </a> it first.",
            ),
            ("a\"b'c", "a\"b'c"),
            ("x < y > z", "x &lt; y &gt; z"),
            ("<b>unclosed", "<b>unclosed</b>"),
            ("<A HREF=x>y</A>", "<a href=\"x\" rel=\"noopener noreferrer\">y</a>"),
            ("Error: O-1 (M5 Order) has been modified", "Error: O-1 (M5 Order) has been modified"),
            ("a<!-- note -->b", "ab"),
        ];
        for (input, expected) in cases {
            assert_eq!(clean_html(input).as_deref(), Ok(expected), "{input}");
        }
    }

    #[test]
    fn doc_clean_html_refuses_what_needs_tree_building() {
        for input in [
            "<script>x</script>",
            "<span>x</span>",
            "<p>a<p>b",
            "a &nbsp; b",
            "<a href='javascript:x'>y</a>",
            "<b><i>x</b></i>",
        ] {
            assert!(clean_html(input).is_err(), "{input}");
        }
    }
}
