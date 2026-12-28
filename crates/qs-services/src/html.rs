//! Lightweight pure-Rust HTML scanner/extractor and URL percent-encoder.

use std::fmt::Write;

/// Percent-encodes `input` per RFC 3986 (space encoded as `%20`).
pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// Decodes `%XX` sequences (and optionally `+` -> space when `plus_as_space` is true).
pub fn url_decode(input: &str, plus_as_space: bool) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        if plus_as_space && bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Encodes `(key, value)` pairs into `k1=v1&k2=v2`.
pub fn build_query_string(params: &[(&str, &str)]) -> String {
    let mut out = String::new();
    for (idx, (k, v)) in params.iter().enumerate() {
        if idx > 0 {
            out.push('&');
        }
        out.push_str(&url_encode(k));
        out.push('=');
        out.push_str(&url_encode(v));
    }
    out
}

/// Resolves a possibly relative `href` against `base` URL.
pub fn resolve_url(base: &str, href: &str) -> String {
    let href = href.trim();
    if href.is_empty() {
        return base.to_string();
    }
    if href.starts_with("http://") || href.starts_with("https://") || href.starts_with("data:") {
        return href.to_string();
    }
    let scheme_end = base.find("://").map(|i| i + 3);
    let (scheme, rest) = match scheme_end {
        Some(idx) => (&base[..idx], &base[idx..]),
        None => ("https://", base),
    };
    if let Some(stripped) = href.strip_prefix("//") {
        let proto = scheme.strip_suffix("://").unwrap_or("https");
        return format!("{proto}://{stripped}");
    }
    let authority_end = rest.find('/').unwrap_or(rest.len());
    let origin = format!("{scheme}{}", &rest[..authority_end]);
    if href.starts_with('/') {
        return format!("{origin}{href}");
    }
    let base_no_query = base.split(['?', '#']).next().unwrap_or(base);
    let dir = match base_no_query.rfind('/') {
        Some(pos) if scheme_end.is_none_or(|se| pos >= se) => &base_no_query[..=pos],
        _ => return format!("{origin}/{href}"),
    };
    format!("{dir}{href}")
}

/// Decodes common named and numeric (`&#123;`, `&#x1F;`) HTML entities.
pub fn decode_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let bytes = input.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(semi_rel) = input[i + 1..].find(';') {
                if semi_rel > 0 && semi_rel <= 12 {
                    let entity = &input[i + 1..i + 1 + semi_rel];
                    if let Some(decoded) = decode_entity_body(entity) {
                        out.push_str(&decoded);
                        i += semi_rel + 2;
                        continue;
                    }
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn decode_entity_body(entity: &str) -> Option<String> {
    if let Some(num) = entity.strip_prefix('#') {
        let cp = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
            u32::from_str_radix(hex, 16).ok()?
        } else {
            num.parse::<u32>().ok()?
        };
        if cp == 0 {
            return None;
        }
        return char::from_u32(cp).map(|c| c.to_string());
    }
    let s = match entity {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{00A0}",
        "ndash" => "\u{2013}",
        "mdash" => "\u{2014}",
        "lsquo" => "\u{2018}",
        "rsquo" => "\u{2019}",
        "sbquo" => "\u{201A}",
        "ldquo" => "\u{201C}",
        "rdquo" => "\u{201D}",
        "bdquo" => "\u{201E}",
        "hellip" => "\u{2026}",
        "laquo" => "\u{00AB}",
        "raquo" => "\u{00BB}",
        "bull" => "\u{2022}",
        "middot" => "\u{00B7}",
        "copy" => "\u{00A9}",
        "reg" => "\u{00AE}",
        "trade" => "\u{2122}",
        "times" => "\u{00D7}",
        "divide" => "\u{00F7}",
        "plusmn" => "\u{00B1}",
        "deg" => "\u{00B0}",
        "sect" => "\u{00A7}",
        "para" => "\u{00B6}",
        "euro" => "\u{20AC}",
        "pound" => "\u{00A3}",
        "yen" => "\u{00A5}",
        "cent" => "\u{00A2}",
        "frac12" => "\u{00BD}",
        "frac14" => "\u{00BC}",
        "frac34" => "\u{00BE}",
        "eacute" => "\u{00E9}",
        "Eacute" => "\u{00C9}",
        "egrave" => "\u{00E8}",
        "agrave" => "\u{00E0}",
        "aacute" => "\u{00E1}",
        "oacute" => "\u{00F3}",
        "uacute" => "\u{00FA}",
        "uuml" => "\u{00FC}",
        "ouml" => "\u{00F6}",
        "auml" => "\u{00E4}",
        "ntilde" => "\u{00F1}",
        "iexcl" => "\u{00A1}",
        "iquest" => "\u{00BF}",
        _ => return None,
    };
    Some(s.to_string())
}

/// Strips scripts, styles, comments, and HTML tags, decodes entities, and normalizes whitespace into one clean string.
pub fn clean_text(html: &str) -> String {
    let raw = extract_text_internal(html, false);
    let mut out = String::with_capacity(raw.len());
    let mut prev_ws = true;
    for ch in raw.chars() {
        let is_ws = ch.is_whitespace() || ch == '\u{00A0}';
        if is_ws {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out.trim().to_string()
}

/// Converts HTML fragment (e.g. a novel chapter) into clean paragraph-separated prose.
pub fn clean_prose(html: &str) -> String {
    let raw = extract_text_internal(html, true);
    let mut paragraphs = Vec::new();
    for line in raw.lines() {
        let mut collapsed = String::with_capacity(line.len());
        let mut prev_space = true;
        for ch in line.chars() {
            let is_ws = ch.is_whitespace() || ch == '\u{00A0}';
            if is_ws {
                if !prev_space {
                    collapsed.push(' ');
                    prev_space = true;
                }
            } else {
                collapsed.push(ch);
                prev_space = false;
            }
        }
        let trimmed = collapsed.trim();
        if !trimmed.is_empty() {
            paragraphs.push(trimmed.to_string());
        }
    }
    paragraphs.join("\n\n")
}

fn extract_text_internal(html: &str, preserve_breaks: bool) -> String {
    let mut out = String::with_capacity(html.len());
    let mut pos = 0usize;
    let bytes = html.as_bytes();
    let mut skip_until_tag: Option<&'static str> = None;

    while pos < bytes.len() {
        let Some(rel_lt) = html[pos..].find('<') else {
            if skip_until_tag.is_none() {
                out.push_str(&decode_entities(&html[pos..]));
            }
            break;
        };
        let start = pos + rel_lt;
        if skip_until_tag.is_none() && start > pos {
            out.push_str(&decode_entities(&html[pos..start]));
        }

        if html[start..].starts_with("<!--") {
            pos = match html[start + 4..].find("-->") {
                Some(end_rel) => start + 4 + end_rel + 3,
                None => bytes.len(),
            };
            continue;
        }
        if html[start..].starts_with("<!") || html[start..].starts_with("<?") {
            pos = find_tag_close(html, start + 2).unwrap_or(bytes.len());
            continue;
        }

        let Some(end) = find_tag_close(html, start + 1) else {
            if skip_until_tag.is_none() {
                out.push_str(&decode_entities(&html[start..]));
            }
            break;
        };
        pos = end;

        let inner = html[start + 1..end - 1].trim();
        let (is_closing, body) = if let Some(rest) = inner.strip_prefix('/') {
            (true, rest.trim_start())
        } else {
            (false, inner)
        };
        let (self_closing, body) = if !is_closing {
            if let Some(stripped) = body.strip_suffix('/') {
                (true, stripped.trim_end())
            } else {
                (false, body)
            }
        } else {
            (false, body)
        };
        let name_end = body
            .find(|c: char| c.is_ascii_whitespace() || c == '/')
            .unwrap_or(body.len());
        let name = body[..name_end].to_ascii_lowercase();
        if name.is_empty() || !name.as_bytes()[0].is_ascii_alphabetic() {
            continue;
        }

        if let Some(skip_tag) = skip_until_tag {
            if is_closing && name == skip_tag {
                skip_until_tag = None;
            }
            continue;
        }

        if !is_closing
            && !self_closing
            && matches!(name.as_str(), "script" | "style" | "noscript" | "svg")
        {
            skip_until_tag = Some(match name.as_str() {
                "script" => "script",
                "style" => "style",
                "noscript" => "noscript",
                _ => "svg",
            });
        } else if is_block_break_tag(&name, is_closing) {
            out.push(if preserve_breaks { '\n' } else { ' ' });
        }
    }

    out
}

fn is_block_break_tag(name: &str, is_closing: bool) -> bool {
    match name {
        "br" | "hr" => true,
        "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote"
        | "article" | "section" => is_closing || name == "p" || name == "div" || name == "li",
        _ => false,
    }
}

/// Parsed HTML tag token yielded by [`TagIter`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagToken<'a> {
    pub name: String,
    pub is_closing: bool,
    pub self_closing: bool,
    pub raw_attrs: &'a str,
    pub start: usize,
    pub end: usize,
}

/// Zero-allocation scanner iterating over HTML tags while skipping comments and respecting quoted attributes.
pub struct TagIter<'a> {
    html: &'a str,
    pos: usize,
}

impl<'a> TagIter<'a> {
    pub fn new(html: &'a str) -> Self {
        Self { html, pos: 0 }
    }
}

impl<'a> Iterator for TagIter<'a> {
    type Item = TagToken<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let bytes = self.html.as_bytes();
        while self.pos < bytes.len() {
            let rel_lt = self.html[self.pos..].find('<')?;
            let start = self.pos + rel_lt;

            if self.html[start..].starts_with("<!--") {
                if let Some(end_rel) = self.html[start + 4..].find("-->") {
                    self.pos = start + 4 + end_rel + 3;
                    continue;
                } else {
                    self.pos = bytes.len();
                    return None;
                }
            }

            if self.html[start..].starts_with("<!") || self.html[start..].starts_with("<?") {
                let end = find_tag_close(self.html, start + 2).unwrap_or(bytes.len());
                self.pos = end;
                continue;
            }

            let Some(end) = find_tag_close(self.html, start + 1) else {
                self.pos = bytes.len();
                return None;
            };
            self.pos = end;

            let inner = self.html[start + 1..end - 1].trim();
            if inner.is_empty() {
                continue;
            }
            let (is_closing, body) = if let Some(rest) = inner.strip_prefix('/') {
                (true, rest.trim_start())
            } else {
                (false, inner)
            };
            let (self_closing, body) = if !is_closing {
                if let Some(stripped) = body.strip_suffix('/') {
                    (true, stripped.trim_end())
                } else {
                    (false, body)
                }
            } else {
                (false, body)
            };

            let name_end = body
                .find(|c: char| c.is_ascii_whitespace() || c == '/')
                .unwrap_or(body.len());
            let name = &body[..name_end];
            if name.is_empty()
                || !name
                    .as_bytes()
                    .first()
                    .is_some_and(|b| b.is_ascii_alphabetic())
            {
                continue;
            }
            let raw_attrs = body[name_end..].trim();
            return Some(TagToken {
                name: name.to_ascii_lowercase(),
                is_closing,
                self_closing: self_closing || is_void_tag(&name.to_ascii_lowercase()),
                raw_attrs,
                start,
                end,
            });
        }
        None
    }
}

fn find_tag_close(html: &str, mut i: usize) -> Option<usize> {
    let bytes = html.as_bytes();
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i + 1),
            _ => {}
        }
        i += 1;
    }
    None
}

fn is_void_tag(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

/// Extracts and entity-decodes an attribute value by case-insensitive exact attribute name.
pub fn extract_attr(raw_attrs: &str, attr_name: &str) -> Option<String> {
    let bytes = raw_attrs.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let name = &raw_attrs[name_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let val = if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() {
                ""
            } else if bytes[i] == b'"' || bytes[i] == b'\'' {
                let q = bytes[i];
                i += 1;
                let v_start = i;
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                let v = &raw_attrs[v_start..i];
                if i < bytes.len() {
                    i += 1;
                }
                v
            } else {
                let v_start = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                &raw_attrs[v_start..i]
            }
        } else {
            ""
        };
        if name.eq_ignore_ascii_case(attr_name) {
            return Some(decode_entities(val));
        }
    }
    None
}

/// Returns true if the attribute `class` contains `class_name` as a whitespace-separated token.
pub fn has_class(raw_attrs: &str, class_name: &str) -> bool {
    extract_attr(raw_attrs, "class")
        .is_some_and(|c| c.split_whitespace().any(|tok| tok == class_name))
}

/// An extracted HTML element block (`<tag ...>inner</tag>`).
#[derive(Debug, Clone)]
pub struct HtmlBlock<'a> {
    pub tag: String,
    pub raw_attrs: &'a str,
    pub inner_html: &'a str,
    pub outer_html: &'a str,
}

/// Extracts balanced element blocks matching `tag_name` (or any tag if `tag_name == "*"`) and `predicate`.
/// Only non-overlapping top-level matches are returned unless `include_nested` is true.
pub fn extract_blocks<'a, F>(
    html: &'a str,
    tag_name: &str,
    include_nested: bool,
    mut predicate: F,
) -> Vec<HtmlBlock<'a>>
where
    F: FnMut(&TagToken<'a>) -> bool,
{
    let mut blocks = Vec::new();
    let mut skip_until = 0usize;

    for tok in TagIter::new(html) {
        if !include_nested && tok.start < skip_until {
            continue;
        }
        if tok.is_closing {
            continue;
        }
        if tag_name != "*" && tok.name != tag_name {
            continue;
        }
        if !predicate(&tok) {
            continue;
        }
        if tok.self_closing {
            blocks.push(HtmlBlock {
                tag: tok.name.clone(),
                raw_attrs: tok.raw_attrs,
                inner_html: "",
                outer_html: &html[tok.start..tok.end],
            });
            skip_until = tok.end;
            continue;
        }

        let (inner_end, outer_end) = find_matching_close(html, tok.end, &tok.name);
        blocks.push(HtmlBlock {
            tag: tok.name.clone(),
            raw_attrs: tok.raw_attrs,
            inner_html: &html[tok.end..inner_end],
            outer_html: &html[tok.start..outer_end],
        });
        skip_until = outer_end;
    }

    blocks
}

fn find_matching_close(html: &str, after_open: usize, tag_name: &str) -> (usize, usize) {
    let mut depth = 1usize;
    for tok in TagIter::new(&html[after_open..]) {
        if tok.name == tag_name {
            if tok.is_closing {
                depth -= 1;
                if depth == 0 {
                    return (after_open + tok.start, after_open + tok.end);
                }
            } else if !tok.self_closing {
                depth += 1;
            }
        }
    }
    (html.len(), html.len())
}

/// Convenience helper extracting the first element with `id == target_id`.
pub fn find_by_id<'a>(html: &'a str, target_id: &str) -> Option<HtmlBlock<'a>> {
    extract_blocks(html, "*", false, |t| {
        extract_attr(t.raw_attrs, "id").as_deref() == Some(target_id)
    })
    .into_iter()
    .next()
}

/// Convenience helper extracting elements matching `tag` and CSS class `class_name`.
pub fn find_by_class<'a>(html: &'a str, tag: &str, class_name: &str) -> Vec<HtmlBlock<'a>> {
    extract_blocks(html, tag, false, |t| has_class(t.raw_attrs, class_name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_encode_decode_roundtrip() {
        let raw = "hello world/anime?a=1&b=東京";
        let enc = url_encode(raw);
        assert_eq!(enc, "hello%20world%2Fanime%3Fa%3D1%26b%3D%E6%9D%B1%E4%BA%AC");
        assert_eq!(url_decode(&enc, false), raw);
        assert_eq!(url_decode("a+b%2Bc", true), "a b+c");
    }

    #[test]
    fn entity_decoding_handles_named_decimal_and_hex() {
        assert_eq!(
            decode_entities("Tom &amp; Jerry &#39;2026&#x27; &mdash; &ldquo;hi&rdquo;"),
            "Tom & Jerry '2026' \u{2014} \u{201C}hi\u{201D}"
        );
    }

    #[test]
    fn clean_text_strips_scripts_styles_comments_and_tags() {
        let html = r#"
            <div class="card">
                <!-- hidden comment -->
                <style>.card { color: red; }</style>
                <h1>Solo   Leveling</h1>
                <script>alert("x > y");</script>
                <p>Chapter &amp; 12 <br/> Next line</p>
            </div>
        "#;
        assert_eq!(clean_text(html), "Solo Leveling Chapter & 12 Next line");
        assert_eq!(
            clean_prose(html),
            "Solo Leveling\n\nChapter & 12\n\nNext line"
        );
    }

    #[test]
    fn attribute_and_balanced_block_extraction() {
        let html = r#"
            <div id="wrap" data-src="/ignore.png" src="https://cdn.example.com/a.jpg?x=1&amp;y=2">
                <div class="inner"><a href='/ch/1' class="btn primary">Read <b>Now</b></a></div>
            </div>
        "#;
        let wrap = find_by_id(html, "wrap").expect("wrap block");
        assert_eq!(
            extract_attr(wrap.raw_attrs, "src").as_deref(),
            Some("https://cdn.example.com/a.jpg?x=1&y=2")
        );
        assert_eq!(
            extract_attr(wrap.raw_attrs, "data-src").as_deref(),
            Some("/ignore.png")
        );
        let links = find_by_class(wrap.inner_html, "a", "primary");
        assert_eq!(links.len(), 1);
        assert_eq!(extract_attr(links[0].raw_attrs, "href").as_deref(), Some("/ch/1"));
        assert_eq!(clean_text(links[0].inner_html), "Read Now");
    }

    #[test]
    fn resolve_url_handles_relative_root_and_protocol_relative() {
        assert_eq!(
            resolve_url("https://weebcentral.com/series/01ABC/title", "/chapters/99"),
            "https://weebcentral.com/chapters/99"
        );
        assert_eq!(
            resolve_url("https://example.com/a/b/index.m3u8", "seg1.ts"),
            "https://example.com/a/b/seg1.ts"
        );
        assert_eq!(
            resolve_url("https://example.com/a", "//cdn.example.com/x.png"),
            "https://cdn.example.com/x.png"
        );
    }
}
