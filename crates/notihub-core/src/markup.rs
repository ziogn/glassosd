// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Safe markup handling for notification text.
//!
//! The body of a freedesktop notification is markup, rendered by the UI with a
//! rich-text engine (`Text.StyledText` in the Qt front-end). Senders are
//! untrusted, so this module implements a restricted subset of HTML:
//!
//! * only `b`, `i`, `u`, `a`, `img` and `br` survive; every other tag is
//!   dropped while its inner text is kept as escaped plain text;
//! * only a safe `href` on `a` and a safe `src`/`alt`/`title` on `img` are
//!   kept; all presentation and event attributes are dropped;
//! * text and attribute values are HTML-escaped, so the output can never
//!   introduce a tag that was not generated here;
//! * entities in the input are decoded before re-escaping, which makes output
//!   safe and idempotent and blocks entity-obfuscated `javascript:` URLs;
//! * tags are balanced (unclosed tags are closed at the end of the input),
//! * `plain_to_markup` escapes plain text and turns newlines into `<br/>`.

/// Tags permitted in notification body markup (freedesktop spec + `br`).
pub const ALLOWED_TAGS: [&str; 6] = ["b", "i", "u", "a", "img", "br"];

/// Escape text for use as HTML character data or a quoted attribute value.
pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Convert plain notification text into safe markup: HTML characters are
/// escaped, CRLF/CR are normalised to LF, and newlines become `<br/>` so the
/// line breaks survive rendering as rich text.
pub fn plain_to_markup(input: &str) -> String {
    let normalised = input.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(input.len() + 16);
    for (index, line) in normalised.split('\n').enumerate() {
        if index > 0 {
            out.push_str("<br/>");
        }
        out.push_str(&escape_html(line));
    }
    out
}

/// Escape a summary for display where the UI uses a rich-text field: the
/// summary is plain text by contract, so no tags are interpreted.
pub fn sanitize_summary(summary: &str) -> String {
    escape_html(summary)
}

/// Decode the HTML entities relevant to markup and URL checks. Unknown
/// entities are left untouched.
fn decode_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some((decoded, consumed)) = decode_entity_at(input, i) {
                out.push(decoded);
                i += consumed;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn decode_entity_at(input: &str, start: usize) -> Option<(char, usize)> {
    let rest = &input[start..];
    let end = rest.find(';')?;
    if end < 2 || end > 12 {
        return None;
    }
    let entity = &rest[1..end];
    let ch = match entity {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{a0}'),
        _ if entity.starts_with("#x") || entity.starts_with("#X") => {
            u32::from_str_radix(&entity[2..], 16).ok().and_then(char::from_u32)
        }
        _ if entity.starts_with('#') => {
            entity[1..].parse::<u32>().ok().and_then(char::from_u32)
        }
        _ => None,
    }?;
    Some((ch, end + 1))
}

fn tag_static(name: &str) -> Option<&'static str> {
    match name {
        "b" => Some("b"),
        "i" => Some("i"),
        "u" => Some("u"),
        "a" => Some("a"),
        "img" => Some("img"),
        "br" => Some("br"),
        _ => None,
    }
}

struct ParsedTag {
    name: String,
    closing: bool,
    self_closing: bool,
    attrs: String,
    len: usize,
}

/// Parse one tag starting at `input[0] == '<'`. Returns `None` for anything
/// that is not a well-formed tag, which is then rendered as escaped text.
fn parse_tag(input: &str) -> Option<ParsedTag> {
    let bytes = input.as_bytes();
    if bytes.first() != Some(&b'<') {
        return None;
    }
    let mut i = 1;
    let mut closing = false;
    if i < bytes.len() && bytes[i] == b'/' {
        closing = true;
        i += 1;
    }
    // A tag name must start with a letter right after `<` (or `</`);
    // anything else such as `2 < 3 >` is literal text and gets escaped.
    if i >= bytes.len() || !bytes[i].is_ascii_alphabetic() {
        return None;
    }
    let name_start = i;
    while i < bytes.len()
        && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'_')
    {
        i += 1;
    }
    let name = input[name_start..i].to_ascii_lowercase();
    // Find the closing '>', refusing to swallow a nested '<'.
    let mut j = i;
    while j < bytes.len() && bytes[j] != b'>' {
        if bytes[j] == b'<' {
            return None;
        }
        j += 1;
    }
    if j >= bytes.len() {
        return None;
    }
    let mut attrs = input[i..j].to_string();
    let trimmed_end = attrs.trim_end();
    let self_closing = trimmed_end.ends_with('/');
    if self_closing {
        let cut = trimmed_end.len() - 1;
        attrs.truncate(cut);
    }
    Some(ParsedTag {
        name,
        closing,
        self_closing,
        attrs,
        len: j + 1,
    })
}

fn parse_attrs(input: &str) -> Vec<(String, String)> {
    let bytes = input.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        if i == name_start {
            i += 1;
            continue;
        }
        let name = input[name_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let quote = bytes[i];
                i += 1;
                let value_start = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                value = input[value_start..i].to_string();
                if i < bytes.len() {
                    i += 1;
                }
            } else {
                let value_start = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                value = input[value_start..i].to_string();
            }
        }
        out.push((name, value));
    }
    out
}

/// Validate and normalise a URL for an `href`/`src` attribute.
///
/// `allow_relative` permits relative links and fragments (used for `a`); image
/// sources must be absolute http(s) URLs. Returns the decoded URL when safe.
fn sanitize_url(raw: &str, allow_relative: bool) -> Option<String> {
    let decoded = decode_entities(raw);
    if decoded.chars().any(|c| c.is_control()) {
        return None;
    }
    // Schemes are matched after dropping whitespace and controls, so
    // `java\tscript:` and friends cannot slip past.
    let compact: String = decoded
        .chars()
        .filter(|c| !c.is_control() && !c.is_whitespace())
        .collect();
    if compact.is_empty() {
        return None;
    }
    let lower = compact.to_ascii_lowercase();
    let mut scheme: Option<&str> = None;
    for (idx, ch) in lower.char_indices() {
        if ch == ':' {
            scheme = Some(&lower[..idx]);
            break;
        }
        if ch == '/' || ch == '?' || ch == '#' {
            break;
        }
    }
    match scheme {
        Some(scheme) => {
            let allowed = match scheme {
                "http" | "https" => true,
                "mailto" => allow_relative,
                _ => false,
            };
            if allowed { Some(decoded.trim().to_string()) } else { None }
        }
        None => {
            if !allow_relative {
                return None;
            }
            Some(decoded.trim().to_string())
        }
    }
}

fn sanitize_text(text: &str, out: &mut String) {
    out.push_str(&escape_html(&decode_entities(text)));
}

fn close_until(out: &mut String, stack: &mut Vec<&'static str>, name: &'static str) {
    if let Some(pos) = stack.iter().rposition(|tag| *tag == name) {
        while stack.len() > pos {
            let tag = stack.pop().unwrap();
            out.push_str("</");
            out.push_str(tag);
            out.push('>');
        }
    }
}

/// Sanitise a notification body that is declared to be markup.
///
/// The result only contains the whitelisted tags (with safe attributes) and
/// escaped text; unknown tags are dropped while their inner text is kept.
/// Surrounding whitespace is trimmed, matching the C++ sanitiser.
pub fn sanitize_markup(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut stack: Vec<&'static str> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if input[i..].starts_with("<!--") {
                if let Some(end) = input[i + 4..].find("-->") {
                    i += 4 + end + 3;
                    continue;
                }
                out.push_str("&lt;");
                i += 1;
                continue;
            }
            match parse_tag(&input[i..]) {
                Some(tag) => {
                    let original = &input[i..i + tag.len];
                    i += tag.len;
                    let Some(name) = tag_static(&tag.name) else {
                        // Unknown or unparseable tag: drop the tag itself,
                        // keep the inner text (which is escaped as usual).
                        continue;
                    };
                    if tag.closing {
                        match name {
                            "br" | "img" => {}
                            _ => close_until(&mut out, &mut stack, name),
                        }
                        continue;
                    }
                    match name {
                        "br" => out.push_str("<br/>"),
                        "img" => {
                            let attrs = parse_attrs(&tag.attrs);
                            let mut src: Option<String> = None;
                            let mut alt = String::new();
                            let mut title: Option<String> = None;
                            for (key, value) in attrs {
                                match key.as_str() {
                                    "src" => src = sanitize_url(&value, false),
                                    "alt" => alt = decode_entities(&value),
                                    "title" => title = Some(decode_entities(&value)),
                                    _ => {}
                                }
                            }
                            if let Some(src) = src {
                                out.push_str("<img src=\"");
                                out.push_str(&escape_html(&src));
                                out.push('"');
                                if !alt.is_empty() {
                                    out.push_str(" alt=\"");
                                    out.push_str(&escape_html(&alt));
                                    out.push('"');
                                }
                                if let Some(title) = title {
                                    out.push_str(" title=\"");
                                    out.push_str(&escape_html(&title));
                                    out.push('"');
                                }
                                out.push_str("/>");
                            }
                            // An image with no safe source is dropped: it has
                            // no text content of its own to preserve.
                            let _ = original;
                        }
                        "b" | "i" | "u" => {
                            if !tag.self_closing {
                                out.push('<');
                                out.push_str(name);
                                out.push('>');
                                stack.push(name);
                            }
                        }
                        "a" => {
                            let attrs = parse_attrs(&tag.attrs);
                            let mut href: Option<String> = None;
                            let mut title: Option<String> = None;
                            for (key, value) in attrs {
                                match key.as_str() {
                                    "href" => href = sanitize_url(&value, true),
                                    "title" => title = Some(decode_entities(&value)),
                                    _ => {}
                                }
                            }
                            out.push_str("<a");
                            if let Some(href) = href {
                                out.push_str(" href=\"");
                                out.push_str(&escape_html(&href));
                                out.push('"');
                            }
                            if let Some(title) = title {
                                out.push_str(" title=\"");
                                out.push_str(&escape_html(&title));
                                out.push('"');
                            }
                            out.push('>');
                            if !tag.self_closing {
                                stack.push("a");
                            } else {
                                out.push_str("</a>");
                            }
                        }
                        _ => {}
                    }
                }
                None => {
                    out.push_str("&lt;");
                    i += 1;
                }
            }
            continue;
        }
        let next = input[i..].find('<').map(|p| i + p).unwrap_or(bytes.len());
        sanitize_text(&input[i..next], &mut out);
        i = next;
    }
    while let Some(tag) = stack.pop() {
        out.push_str("</");
        out.push_str(tag);
        out.push('>');
    }
    out.trim().to_string()
}

/// Render either a markup body or a plain body safely. When `is_markup` is
/// true the input is sanitised; otherwise it is escaped and newlines become
/// `<br/>`. This is the single entry point the wire/portal layer should call.
pub fn render_body(input: &str, is_markup: bool) -> String {
    if is_markup {
        sanitize_markup(input)
    } else {
        plain_to_markup(input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_whitelisted_tags_and_strips_attributes() {
        assert_eq!(
            sanitize_markup("<b onclick=\"x()\">bold</b> <i>it</i> <u>u</u>"),
            "<b>bold</b> <i>it</i> <u>u</u>"
        );
        assert_eq!(sanitize_markup("a<br>b<br/>c"), "a<br/>b<br/>c");
    }

    #[test]
    fn drops_script_style_and_unknown_tags_but_keeps_text() {
        assert_eq!(sanitize_markup("<script>alert('x')</script>"), "alert(&#39;x&#39;)");
        let out = sanitize_markup("<html><body><tt>hello</tt></body></html>");
        assert_eq!(out, "hello");
        assert!(!out.contains("<script"));
        assert!(!out.contains("</script>"));
    }

    #[test]
    fn strips_event_handlers_and_unsafe_urls() {
        let out = sanitize_markup("<a href=\"javascript:alert(1)\" onclick=\"x()\">click</a>");
        assert_eq!(out, "<a>click</a>");
        let out = sanitize_markup("<a href=\"https://example.com/?a=1&amp;b=2\" title=\"t\">link</a>");
        assert_eq!(
            out,
            "<a href=\"https://example.com/?a=1&amp;b=2\" title=\"t\">link</a>"
        );
        let out = sanitize_markup("<img src=\"javascript:alert(1)\" onerror=\"x()\">");
        assert_eq!(out, "");
        let out = sanitize_markup("<img src=\"https://example.com/x.png\" onerror=\"x()\" alt=\"a\">");
        assert_eq!(out, "<img src=\"https://example.com/x.png\" alt=\"a\"/>");
    }

    #[test]
    fn blocks_entity_obfuscated_schemes() {
        let out = sanitize_markup("<a href=\"java&#115;cript:alert(1)\">x</a>");
        assert!(!out.contains("javascript"));
        assert_eq!(out, "<a>x</a>");
        let out = sanitize_markup("<a href=\"jav&#x09;ascript:alert(1)\">x</a>");
        assert_eq!(out, "<a>x</a>");
    }

    #[test]
    fn escapes_text_entities_and_angles() {
        assert_eq!(escape_html("a & b < c > d \"q\" 's'"), "a &amp; b &lt; c &gt; d &quot;q&quot; &#39;s&#39;");
        assert_eq!(sanitize_markup("2 < 3 and 5 > 4"), "2 &lt; 3 and 5 &gt; 4");
        assert_eq!(sanitize_markup("a &lt;script&gt; b"), "a &lt;script&gt; b");
        assert_eq!(sanitize_markup("<b>unclosed"), "<b>unclosed</b>");
        assert_eq!(sanitize_markup("</b>stray"), "stray");
        assert_eq!(sanitize_markup("<b><i>x</b>y"), "<b><i>x</i></b>y");
    }

    #[test]
    fn plain_text_escapes_and_preserves_newlines() {
        assert_eq!(plain_to_markup("a & b\nline 2"), "a &amp; b<br/>line 2");
        assert_eq!(plain_to_markup("<b>not markup</b>"), "&lt;b&gt;not markup&lt;/b&gt;");
        assert_eq!(plain_to_markup("one\r\ntwo\rthree"), "one<br/>two<br/>three");
        assert_eq!(sanitize_summary("<b>x</b>"), "&lt;b&gt;x&lt;/b&gt;");
    }

    #[test]
    fn sanitizing_is_idempotent_and_render_body_switches_modes() {
        let once = sanitize_markup("<b>hi</b> &amp; <a href=\"https://x.test/\">l</a>");
        let twice = sanitize_markup(&once);
        assert_eq!(once, twice);
        assert_eq!(render_body("a\nb", false), "a<br/>b");
        assert_eq!(render_body("<b>a</b>", true), "<b>a</b>");
    }

    #[test]
    fn comments_and_unparseable_markup_are_safe() {
        assert_eq!(sanitize_markup("a<!-- hidden -->b"), "ab");
        assert_eq!(sanitize_markup("<b"), "&lt;b");
        assert_eq!(sanitize_markup("<a href='https://x'><b>t</a>"), "<a href=\"https://x\"><b>t</b></a>");
    }
}
