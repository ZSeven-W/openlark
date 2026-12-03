//! Bounded, XXE-safe XML parser and serializer for OOXML parts.
//!
//! Deliberately strict about well-formedness:
//! - Rejects `<!DOCTYPE>` and any `<!` declaration other than comments and CDATA
//! - Enforces max nesting depth (`512`) and max element node limit
//! - Preserves namespace prefixes verbatim (`w:p`, `a:t`, `r:id`)
//! - Validates character references and rejects unknown named entities

use std::collections::{BTreeMap, HashMap};

use crate::{CodecError, Result};

/// Maximum XML element nesting depth allowed.
pub const XML_MAX_DEPTH: usize = 512;

/// Default maximum number of XML elements allowed per document.
pub const XML_DEFAULT_MAX_NODES: usize = 500_000;

/// An XML element node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlElement {
    pub name: String,
    pub attrs: BTreeMap<String, String>,
    pub children: Vec<XmlNode>,
}

/// Child node inside an [`XmlElement`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XmlNode {
    Element(XmlElement),
    Text(String),
}

impl XmlElement {
    /// Find the first direct child element with exact `name`.
    pub fn child(&self, name: &str) -> Option<&XmlElement> {
        self.children.iter().find_map(|c| match c {
            XmlNode::Element(el) if el.name == name => Some(el),
            _ => None,
        })
    }

    /// Return all direct child elements with exact `name`.
    pub fn children_named(&self, name: &str) -> Vec<&XmlElement> {
        self.children
            .iter()
            .filter_map(|c| match c {
                XmlNode::Element(el) if el.name == name => Some(el),
                _ => None,
            })
            .collect()
    }

    /// Return all direct child elements regardless of name.
    pub fn child_elements(&self) -> Vec<&XmlElement> {
        self.children
            .iter()
            .filter_map(|c| match c {
                XmlNode::Element(el) => Some(el),
                _ => None,
            })
            .collect()
    }

    /// Look up an attribute value by exact name.
    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.get(key).map(String::as_str)
    }

    /// Recursively collect all text content within this element.
    pub fn text_content(&self) -> String {
        let mut out = String::new();
        collect_text(self, &mut out);
        out
    }
}

fn collect_text(el: &XmlElement, out: &mut String) {
    for c in &el.children {
        match c {
            XmlNode::Text(t) => out.push_str(t),
            XmlNode::Element(sub) => collect_text(sub, out),
        }
    }
}

/// Find the first direct child element with exact `name`.
pub fn child<'a>(element: Option<&'a XmlElement>, name: &str) -> Option<&'a XmlElement> {
    element.and_then(|el| el.child(name))
}

/// Return direct child elements, optionally filtered by exact `name`.
pub fn children<'a>(element: Option<&'a XmlElement>, name: Option<&str>) -> Vec<&'a XmlElement> {
    match (element, name) {
        (None, _) => Vec::new(),
        (Some(el), Some(n)) => el.children_named(n),
        (Some(el), None) => el.child_elements(),
    }
}

/// Look up an attribute value by exact name.
pub fn attr<'a>(element: Option<&'a XmlElement>, key: &str) -> Option<&'a str> {
    element.and_then(|el| el.attr(key))
}

/// Recursively concatenate all text nodes under `element`.
pub fn text_content(element: &XmlElement) -> String {
    element.text_content()
}

/// Strip XML 1.0 forbidden control characters and escape `&`, `<`, `>`, `"`.
pub fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        let code = ch as u32;
        if (code < 0x20 && code != 0x09 && code != 0x0a && code != 0x0d)
            || code == 0xfffe
            || code == 0xffff
        {
            continue;
        }
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Options for [`parse_xml_with_options`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XmlParseOptions {
    pub max_nodes: usize,
    pub max_depth: usize,
}

impl Default for XmlParseOptions {
    fn default() -> Self {
        Self {
            max_nodes: XML_DEFAULT_MAX_NODES,
            max_depth: XML_MAX_DEPTH,
        }
    }
}

#[inline]
fn is_name_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b':'
}

#[inline]
fn is_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':')
}

fn scan_name(bytes: &[u8], start: usize) -> Option<usize> {
    let first = *bytes.get(start)?;
    if !is_name_start(first) {
        return None;
    }
    let mut end = start + 1;
    while end < bytes.len() && is_name_char(bytes[end]) {
        end += 1;
    }
    Some(end)
}

#[inline]
fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\n' | b'\r') {
        i += 1;
    }
    i
}

fn decode_entities(text: &str) -> Result<String> {
    if !text.contains('&') {
        return Ok(text.to_string());
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after_amp = &rest[amp + 1..];
        let semi = after_amp
            .find(';')
            .ok_or_else(|| CodecError::Xml("malformed entity".to_string()))?;
        let body = &after_amp[..semi];
        if body.is_empty() || body.contains('&') {
            return Err(CodecError::Xml("malformed entity".to_string()));
        }
        if let Some(num) = body.strip_prefix('#') {
            let code = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
                if hex.is_empty() {
                    return Err(CodecError::Xml("invalid character reference".to_string()));
                }
                u32::from_str_radix(hex, 16)
                    .map_err(|_| CodecError::Xml("invalid character reference".to_string()))?
            } else {
                if num.is_empty() {
                    return Err(CodecError::Xml("invalid character reference".to_string()));
                }
                num.parse::<u32>()
                    .map_err(|_| CodecError::Xml("invalid character reference".to_string()))?
            };
            let valid_xml_char = code <= 0x10_ffff
                && !(code < 0x20 && code != 9 && code != 10 && code != 13)
                && code != 0xfffe
                && code != 0xffff
                && !(0xd800..=0xdfff).contains(&code);
            if !valid_xml_char {
                return Err(CodecError::Xml("invalid character reference".to_string()));
            }
            let ch = char::from_u32(code)
                .ok_or_else(|| CodecError::Xml("invalid character reference".to_string()))?;
            out.push(ch);
        } else {
            let decoded = match body {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    return Err(CodecError::Xml(format!("unknown entity &{body};")));
                }
            };
            out.push(decoded);
        }
        rest = &after_amp[semi + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

fn normalize_crlf(source: &str) -> std::borrow::Cow<'_, str> {
    if !source.contains('\r') {
        return std::borrow::Cow::Borrowed(source);
    }
    let mut out = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    std::borrow::Cow::Owned(out)
}

/// Parse an XML string with default safety bounds (`max_nodes = 500_000`, `max_depth = 512`).
pub fn parse_xml(source: &str) -> Result<XmlElement> {
    parse_xml_with_options(source, XmlParseOptions::default())
}

/// Parse an XML string with explicit node and nesting depth bounds.
pub fn parse_xml_with_options(source: &str, options: XmlParseOptions) -> Result<XmlElement> {
    if options.max_nodes == 0 || options.max_depth == 0 {
        return Err(CodecError::Xml("invalid XML limits".to_string()));
    }
    let normalized = normalize_crlf(source);
    let src = normalized.strip_prefix('\u{feff}').unwrap_or(&normalized);
    let bytes = src.as_bytes();
    let n = bytes.len();

    let mut stack: Vec<XmlElement> = vec![XmlElement {
        name: "#document".to_string(),
        attrs: BTreeMap::new(),
        children: Vec::new(),
    }];
    let mut nodes: usize = 0;
    let mut i: usize = 0;

    while i < n {
        let Some(rel_lt) = src[i..].find('<') else {
            let tail = &src[i..];
            if stack.len() > 1 {
                return Err(CodecError::Xml("unexpected end of document".to_string()));
            }
            if !tail.trim().is_empty() {
                return Err(CodecError::Xml("text outside root element".to_string()));
            }
            break;
        };
        let lt = i + rel_lt;
        if lt > i {
            let text = &src[i..lt];
            if stack.len() > 1 {
                let decoded = decode_entities(text)?;
                stack
                    .last_mut()
                    .expect("stack non-empty")
                    .children
                    .push(XmlNode::Text(decoded));
            } else if !text.trim().is_empty() {
                return Err(CodecError::Xml("text outside root element".to_string()));
            }
        }

        if src[lt..].starts_with("<?") {
            let end_rel = src[lt + 2..]
                .find("?>")
                .ok_or_else(|| CodecError::Xml("unterminated processing instruction".to_string()))?;
            i = lt + 2 + end_rel + 2;
        } else if src[lt..].starts_with("<!--") {
            let end_rel = src[lt + 4..]
                .find("-->")
                .ok_or_else(|| CodecError::Xml("unterminated comment".to_string()))?;
            i = lt + 4 + end_rel + 3;
        } else if src[lt..].starts_with("<![CDATA[") {
            if stack.len() < 2 {
                return Err(CodecError::Xml("invalid CDATA section".to_string()));
            }
            let end_rel = src[lt + 9..]
                .find("]]>")
                .ok_or_else(|| CodecError::Xml("invalid CDATA section".to_string()))?;
            let cdata = src[lt + 9..lt + 9 + end_rel].to_string();
            stack
                .last_mut()
                .expect("stack non-empty")
                .children
                .push(XmlNode::Text(cdata));
            i = lt + 9 + end_rel + 3;
        } else if src[lt..].starts_with("<!") {
            return Err(CodecError::Xml("DOCTYPE is not allowed".to_string()));
        } else if bytes.get(lt + 1) == Some(&b'/') {
            let name_start = lt + 2;
            let name_end = scan_name(bytes, name_start)
                .ok_or_else(|| CodecError::Xml("invalid closing tag".to_string()))?;
            let close_name = &src[name_start..name_end];
            let p = skip_ws(bytes, name_end);
            if bytes.get(p) != Some(&b'>') {
                return Err(CodecError::Xml("invalid closing tag".to_string()));
            }
            if stack.len() <= 1 {
                return Err(CodecError::Xml(format!(
                    "mismatched closing tag {close_name}"
                )));
            }
            let open = stack.pop().expect("checked len > 1");
            if open.name != close_name {
                return Err(CodecError::Xml(format!(
                    "mismatched closing tag {close_name}"
                )));
            }
            stack
                .last_mut()
                .expect("root remains")
                .children
                .push(XmlNode::Element(open));
            i = p + 1;
        } else {
            let name_start = lt + 1;
            let name_end = scan_name(bytes, name_start)
                .ok_or_else(|| CodecError::Xml("invalid tag".to_string()))?;
            nodes += 1;
            if nodes > options.max_nodes {
                return Err(CodecError::Xml("too many XML elements".to_string()));
            }
            let tag_name = src[name_start..name_end].to_string();
            let mut attrs = BTreeMap::new();
            let mut p = name_end;

            loop {
                let ws_start = p;
                p = skip_ws(bytes, p);
                if p == ws_start {
                    break;
                }
                let Some(attr_end) = scan_name(bytes, p) else {
                    break;
                };
                let attr_name = &src[p..attr_end];
                p = skip_ws(bytes, attr_end);
                if bytes.get(p) != Some(&b'=') {
                    return Err(CodecError::Xml("malformed attribute".to_string()));
                }
                p = skip_ws(bytes, p + 1);
                let quote = *bytes
                    .get(p)
                    .ok_or_else(|| CodecError::Xml("malformed attribute".to_string()))?;
                if quote != b'"' && quote != b'\'' {
                    return Err(CodecError::Xml("malformed attribute".to_string()));
                }
                let val_start = p + 1;
                let mut q = val_start;
                while q < n && bytes[q] != quote {
                    if bytes[q] == b'<' {
                        return Err(CodecError::Xml("unescaped '<' in attribute".to_string()));
                    }
                    q += 1;
                }
                if q >= n {
                    return Err(CodecError::Xml("unterminated attribute".to_string()));
                }
                if attrs.contains_key(attr_name) {
                    return Err(CodecError::Xml("duplicate attribute".to_string()));
                }
                let val = decode_entities(&src[val_start..q])?;
                attrs.insert(attr_name.to_string(), val);
                p = q + 1;
            }

            p = skip_ws(bytes, p);
            if stack.len() == 1
                && stack[0]
                    .children
                    .iter()
                    .any(|c| matches!(c, XmlNode::Element(_)))
            {
                return Err(CodecError::Xml("multiple root elements".to_string()));
            }

            let element = XmlElement {
                name: tag_name,
                attrs,
                children: Vec::new(),
            };

            if stack.len() > options.max_depth {
                return Err(CodecError::Xml("nesting too deep".to_string()));
            }
            if bytes.get(p) == Some(&b'/') && bytes.get(p + 1) == Some(&b'>') {
                stack
                    .last_mut()
                    .expect("stack non-empty")
                    .children
                    .push(XmlNode::Element(element));
                i = p + 2;
            } else if bytes.get(p) == Some(&b'>') {
                stack.push(element);
                i = p + 1;
            } else {
                return Err(CodecError::Xml("malformed tag".to_string()));
            }
        }
    }

    if stack.len() != 1 {
        return Err(CodecError::Xml("unclosed element".to_string()));
    }
    let root = stack.pop().expect("root present");
    root.children
        .into_iter()
        .find_map(|c| match c {
            XmlNode::Element(el) => Some(el),
            XmlNode::Text(_) => None,
        })
        .ok_or_else(|| CodecError::Xml("empty document".to_string()))
}

const XML_NS_URI: &str = "http://www.w3.org/XML/1998/namespace";
const XMLNS_NS_URI: &str = "http://www.w3.org/2000/xmlns/";

/// Canonicalize OOXML namespace prefixes according to a fixed URI -> prefix map.
/// Prevents unknown namespace URIs from impersonating `w:`, `r:`, `a:`, etc.
pub fn canonicalize_namespaces(
    root: &XmlElement,
    ns_map: &[(&str, &str)],
) -> Result<XmlElement> {
    let mut initial_scope = HashMap::new();
    initial_scope.insert("xml".to_string(), XML_NS_URI.to_string());
    let uri_to_prefix: HashMap<&str, &str> = ns_map.iter().copied().collect();
    canonicalize_node(root, &initial_scope, &uri_to_prefix)
}

fn canonicalize_node(
    node: &XmlElement,
    parent_scope: &HashMap<String, String>,
    uri_to_prefix: &HashMap<&str, &str>,
) -> Result<XmlElement> {
    let mut scope = parent_scope.clone();
    for (k, v) in &node.attrs {
        if k == "xmlns" {
            if v == XML_NS_URI || v == XMLNS_NS_URI {
                return Err(CodecError::Xml("invalid default namespace".to_string()));
            }
            scope.insert(String::new(), v.clone());
        } else if let Some(prefix) = k.strip_prefix("xmlns:") {
            if prefix.is_empty()
                || prefix.contains(':')
                || prefix == "xmlns"
                || v.is_empty()
                || v == XMLNS_NS_URI
                || (prefix == "xml") != (v == XML_NS_URI)
            {
                return Err(CodecError::Xml("invalid namespace declaration".to_string()));
            }
            scope.insert(prefix.to_string(), v.clone());
        }
    }

    let expand = |raw: &str, is_attr: bool| -> Result<String> {
        let mut parts = raw.split(':');
        let first = parts.next().unwrap_or("");
        let second = parts.next();
        if first.is_empty() || parts.next().is_some() {
            return Err(CodecError::Xml("invalid qualified name".to_string()));
        }
        if let Some(local) = second {
            if local.is_empty() {
                return Err(CodecError::Xml("invalid qualified name".to_string()));
            }
            let ns = scope
                .get(first)
                .ok_or_else(|| CodecError::Xml(format!("undeclared namespace prefix {first}")))?;
            if let Some(&canonical_prefix) = uri_to_prefix.get(ns.as_str()) {
                if canonical_prefix.is_empty() {
                    Ok(local.to_string())
                } else {
                    Ok(format!("{canonical_prefix}:{local}"))
                }
            } else {
                Ok(format!("{{{ns}}}{local}"))
            }
        } else if is_attr {
            Ok(first.to_string())
        } else {
            let ns = scope.get("").map(String::as_str).unwrap_or("");
            if ns.is_empty() {
                Ok(first.to_string())
            } else if let Some(&canonical_prefix) = uri_to_prefix.get(ns) {
                if canonical_prefix.is_empty() {
                    Ok(first.to_string())
                } else {
                    Ok(format!("{canonical_prefix}:{first}"))
                }
            } else {
                Ok(format!("{{{ns}}}{first}"))
            }
        }
    };

    let mut attrs = BTreeMap::new();
    for (k, v) in &node.attrs {
        if k == "xmlns" || k.starts_with("xmlns:") {
            continue;
        }
        let expanded = expand(k, true)?;
        if attrs.contains_key(&expanded) {
            return Err(CodecError::Xml("duplicate expanded attribute".to_string()));
        }
        attrs.insert(expanded, v.clone());
    }

    let mut children = Vec::with_capacity(node.children.len());
    for c in &node.children {
        match c {
            XmlNode::Text(t) => children.push(XmlNode::Text(t.clone())),
            XmlNode::Element(el) => {
                children.push(XmlNode::Element(canonicalize_node(el, &scope, uri_to_prefix)?));
            }
        }
    }

    Ok(XmlElement {
        name: expand(&node.name, false)?,
        attrs,
        children,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_namespaces_entities_and_cdata() {
        let src = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<!-- comment --><w:p w:rsid=\"001\"><w:r><w:t xml:space=\"preserve\">Hello &amp; &lt;World&gt; &#x4E2D;&#25991;<![CDATA[ <raw> ]]></w:t></w:r></w:p>";
        let root = parse_xml(src).unwrap();
        assert_eq!(root.name, "w:p");
        assert_eq!(attr(Some(&root), "w:rsid"), Some("001"));
        let r = child(Some(&root), "w:r").unwrap();
        let t = child(Some(r), "w:t").unwrap();
        assert_eq!(text_content(t), "Hello & <World> 中文 <raw> ");
        assert_eq!(children(Some(&root), Some("w:r")).len(), 1);
    }

    #[test]
    fn rejects_xxe_doctype_and_billion_laughs() {
        let xxe = r#"<?xml version="1.0"?><!DOCTYPE foo [<!ENTITY xxe SYSTEM "file:///etc/passwd">]><root>&xxe;</root>"#;
        let err = parse_xml(xxe).unwrap_err();
        assert!(err.to_string().contains("DOCTYPE"));

        let entity_bomb = r#"<root>&custom;</root>"#;
        let err = parse_xml(entity_bomb).unwrap_err();
        assert!(err.to_string().contains("unknown entity"));
    }

    #[test]
    fn enforces_max_depth_and_max_nodes() {
        let mut deep = String::new();
        for _ in 0..513 {
            deep.push_str("<a>");
        }
        deep.push_str("x");
        for _ in 0..513 {
            deep.push_str("</a>");
        }
        let err = parse_xml(&deep).unwrap_err();
        assert!(err.to_string().contains("nesting too deep"));

        let xml = "<root><a/><b/><c/></root>";
        let err = parse_xml_with_options(
            xml,
            XmlParseOptions {
                max_nodes: 3,
                max_depth: 512,
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("too many XML elements"));
    }

    #[test]
    fn escape_xml_strips_forbidden_control_chars() {
        assert_eq!(
            escape_xml("a\x00b\x08c\td\ne\"<>&"),
            "abc\td\ne&quot;&lt;&gt;&amp;"
        );
    }
}
