//! A small XML tree for the documents of this crate: XSD schemas of the DPS and the instance
//! documents (generated or uploaded by the user) that are validated against them.
//!
//! The DPS format (наказ Міндоходів від 29.11.2013 № 729) uses plain XML 1.0 without DTDs,
//! entities other than the five predefined ones, or namespaces on elements. The parser accepts
//! exactly that and reports everything else as a document error, so a malformed file never
//! reaches schema validation.

use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

/// Namespace of `xsi:nil`, `xsi:noNamespaceSchemaLocation`.
pub const XSI_NS: &str = "http://www.w3.org/2001/XMLSchema-instance";
/// Namespace of XSD itself.
pub const XS_NS: &str = "http://www.w3.org/2001/XMLSchema";

/// An attribute of an element as written in the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attr {
    /// Prefix (`xsi` in `xsi:nil`), empty for unprefixed attributes.
    pub prefix: String,
    /// Local name.
    pub name: String,
    /// Namespace bound to the prefix (empty for unprefixed attributes and `xmlns` declarations).
    pub ns: String,
    pub value: String,
}

/// An element with its attributes, child elements and own character data.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Node {
    /// Prefix of the element name (`xs` in `xs:element`), empty when unprefixed.
    pub prefix: String,
    /// Local name.
    pub name: String,
    /// Namespace of the element (empty for no namespace).
    pub ns: String,
    pub attrs: Vec<Attr>,
    pub children: Vec<Node>,
    /// Character data directly inside this element (all text pieces concatenated).
    pub text: String,
    /// The element has non-whitespace text between or around child elements.
    pub mixed: bool,
}

impl Node {
    /// Value of the unprefixed attribute `name`.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.prefix.is_empty() && a.name == name)
            .map(|a| a.value.as_str())
    }

    /// Value of the attribute `name` in the namespace `ns`.
    pub fn attr_ns(&self, ns: &str, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.ns == ns && a.name == name)
            .map(|a| a.value.as_str())
    }

    /// Child elements with the local name `name`.
    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// The first child element with the local name `name`.
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }
}

/// A document that is not well-formed XML (or uses features the DPS format excludes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlError {
    /// Byte offset in the decoded text where the problem was found.
    pub position: u64,
    pub message: String,
}

impl std::fmt::Display for XmlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// A parsed document: the declaration and the root element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    /// `encoding` of the XML declaration, as written (`windows-1251`), if any.
    pub encoding: Option<String>,
    /// The document starts with an XML declaration.
    pub has_declaration: bool,
    pub root: Node,
}

/// The byte order mark of UTF-8 at the start of a file (the DPS files of наказ № 729 are
/// windows-1251 without it).
// not-a-norm: technical: the signature of a file, the BOM of UTF-8
pub const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];

/// Decodes the bytes of a DPS file: windows-1251 by default (наказ № 729), UTF-8 when the
/// declaration says so or the file starts with a UTF-8 BOM. Returns the text and the declared
/// encoding.
pub fn decode(bytes: &[u8]) -> Result<(String, Option<String>), XmlError> {
    let declared = declared_encoding(bytes);
    let utf8 = bytes.starts_with(UTF8_BOM)
        || declared
            .as_deref()
            .is_some_and(|e| e.eq_ignore_ascii_case("utf-8"));
    if utf8 {
        // saturate: the optional BOM: absent means the bytes as they are
        let body = bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes);
        return match std::str::from_utf8(body) {
            Ok(s) => Ok((s.to_string(), declared)),
            Err(e) => {
                #[expect(
                    clippy::as_conversions,
                    reason = "usize is at most 64 bits on every target Rust supports: the offset is kept whole"
                )]
                let position = e.valid_up_to() as u64;
                Err(XmlError {
                    position,
                    message: "Файл не є коректним текстом у кодуванні UTF-8".into(),
                })
            }
        };
    }
    if let Some(enc) = declared.as_deref()
        && !enc.eq_ignore_ascii_case("windows-1251")
        && !enc.eq_ignore_ascii_case("cp1251")
    {
        return Err(XmlError {
            position: 0,
            message: format!(
                "Непідтримуване кодування «{enc}»: файли для ДПС мають кодування windows-1251"
            ),
        });
    }
    let (text, _, _) = encoding_rs::WINDOWS_1251.decode(bytes);
    Ok((text.into_owned(), declared))
}

/// `encoding="…"` of the XML declaration, read from the ASCII prefix of the file.
fn declared_encoding(bytes: &[u8]) -> Option<String> {
    // saturate: the optional BOM: absent means the bytes as they are
    let head = bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes);
    if !head.starts_with(b"<?xml") {
        return None;
    }
    let end = head.windows(2).position(|w| w == b"?>")?;
    let decl = std::str::from_utf8(&head[..end]).ok()?;
    let (_, rest) = decl.split_once("encoding")?;
    let rest = rest.trim_start().strip_prefix('=')?.trim_start();
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let (value, _) = rest.strip_prefix(quote)?.split_once(quote)?;
    Some(value.to_string())
}

/// The maximum nesting depth of elements in a document. The DPS and Держстат forms have at most 5
/// levels, their XSDs at most 12. A tree is walked and dropped by recursion, so a deeper one would
/// exhaust the thread's stack and take down the process that serves every database.
pub const MAX_DEPTH: usize = 64;

/// The maximum number of attributes on one element (the forms and the schemas have fewer than 10).
/// The reader compares each attribute with every one before it.
pub const MAX_ATTRIBUTES: usize = 64;

/// Declarations of namespaces in force at one place of a document (the forms have one).
pub const MAX_NAMESPACES: usize = 64;

/// The maximum number of elements and attributes in a document: an element of a few bytes becomes a
/// [`Node`] of hundreds of bytes. The largest file a request can carry with honest cells (an
/// element with `ROWNUM`, from ≈ 36 bytes) stays below it.
pub const MAX_NODES: usize = 2_000_000;

/// The namespaces in force: each declaration with the number of the open element that made it.
#[derive(Default)]
struct Scopes {
    declared: Vec<(usize, String, String)>,
    /// Open elements.
    depth: usize,
}

impl Scopes {
    fn open(&mut self) {
        self.depth += 1;
    }

    fn close(&mut self) {
        while self
            .declared
            .last()
            .is_some_and(|(d, _, _)| *d == self.depth)
        {
            self.declared.pop();
        }
        self.depth = self.depth.saturating_sub(1);
    }

    fn declare(&mut self, prefix: &str, ns: &str) -> Result<(), String> {
        if self.declared.len() >= MAX_NAMESPACES {
            return Err(format!(
                "Файл має понад {MAX_NAMESPACES} оголошення просторів імен"
            ));
        }
        self.declared
            .push((self.depth, prefix.to_string(), ns.to_string()));
        Ok(())
    }

    fn of(&self, prefix: &str) -> Option<&str> {
        self.declared
            .iter()
            .rev()
            .find(|(_, p, _)| p == prefix)
            .map(|(_, _, ns)| ns.as_str())
    }
}

/// Parses decoded text into a tree, within [`MAX_DEPTH`], [`MAX_ATTRIBUTES`],
/// [`MAX_NAMESPACES`] and [`MAX_NODES`].
pub fn parse(text: &str) -> Result<Document, XmlError> {
    let mut reader = Reader::from_str(text);
    // Keep text verbatim: whitespace matters for `xs:string` values and for the format check.
    reader.config_mut().trim_text(false);
    reader.config_mut().check_end_names = true;
    let mut stack: Vec<Node> = Vec::new();
    let mut scopes = Scopes::default();
    let mut nodes = 0usize;
    let mut root: Option<Node> = None;
    let mut encoding = None;
    let mut has_declaration = false;
    let err = |reader: &Reader<&[u8]>, message: String| XmlError {
        position: reader.buffer_position(),
        message,
    };
    loop {
        let event = reader.read_event().map_err(|e| XmlError {
            position: reader.error_position(),
            message: format!("Файл не є коректним XML: {e}"),
        })?;
        match event {
            Event::Decl(d) => {
                has_declaration = true;
                if let Some(Ok(enc)) = d.encoding() {
                    encoding = Some(enc.into_owned());
                }
            }
            Event::Start(e) => {
                if root.is_some() {
                    return Err(err(
                        &reader,
                        "Після кореневого елемента є ще елементи".into(),
                    ));
                }
                let node = open_node(&e, &mut scopes, &mut nodes).map_err(|m| err(&reader, m))?;
                stack.push(node);
            }
            Event::Empty(e) => {
                if root.is_some() {
                    return Err(err(
                        &reader,
                        "Після кореневого елемента є ще елементи".into(),
                    ));
                }
                let node = open_node(&e, &mut scopes, &mut nodes).map_err(|m| err(&reader, m))?;
                scopes.close();
                close_node(node, &mut stack, &mut root);
            }
            Event::End(_) => {
                let node = stack
                    .pop()
                    .ok_or_else(|| err(&reader, "Зайвий закривальний тег".into()))?;
                scopes.close();
                close_node(node, &mut stack, &mut root);
            }
            Event::Text(t) => {
                push_text(&mut stack, &t, &reader)?;
            }
            Event::CData(c) => {
                if stack.is_empty() {
                    return Err(err(&reader, "Текст поза кореневим елементом".into()));
                }
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&c);
                }
            }
            Event::GeneralRef(r) => {
                let ch = if r.is_char_ref() {
                    match r.resolve_char_ref() {
                        Ok(Some(c)) => c.to_string(),
                        _ => return Err(err(&reader, "Некоректне посилання на символ".into())),
                    }
                } else {
                    match &*r {
                        "amp" => "&".into(),
                        "lt" => "<".into(),
                        "gt" => ">".into(),
                        "quot" => "\"".into(),
                        "apos" => "'".into(),
                        other => {
                            return Err(err(
                                &reader,
                                format!(
                                    "Невідома сутність «&{other};»: дозволено лише &amp; &lt; &gt; &quot; &apos;"
                                ),
                            ));
                        }
                    }
                };
                match stack.last_mut() {
                    Some(top) => top.text.push_str(&ch),
                    None => return Err(err(&reader, "Текст поза кореневим елементом".into())),
                }
            }
            Event::Comment(_) | Event::PI(_) => {}
            Event::DocType(_) => {
                return Err(err(
                    &reader,
                    "Файл містить DOCTYPE: для документів ДПС він не допускається".into(),
                ));
            }
            Event::Eof => break,
        }
    }
    if !stack.is_empty() {
        return Err(XmlError {
            position: reader.buffer_position(),
            message: "Файл обірвано: не закрито елемент".into(),
        });
    }
    let root = root.ok_or(XmlError {
        position: 0,
        message: "Файл не містить жодного елемента".into(),
    })?;
    Ok(Document {
        encoding,
        has_declaration,
        root,
    })
}

fn push_text(stack: &mut [Node], s: &str, reader: &Reader<&[u8]>) -> Result<(), XmlError> {
    match stack.last_mut() {
        Some(top) => {
            top.text.push_str(s);
            Ok(())
        }
        None if s.trim().is_empty() => Ok(()),
        None => Err(XmlError {
            position: reader.buffer_position(),
            message: "Текст поза кореневим елементом".into(),
        }),
    }
}

fn close_node(mut node: Node, stack: &mut [Node], root: &mut Option<Node>) {
    if !node.children.is_empty() && !node.text.trim().is_empty() {
        node.mixed = true;
    }
    match stack.last_mut() {
        Some(parent) => parent.children.push(node),
        None => *root = Some(node),
    }
}

fn split_name(raw: &str) -> (String, String) {
    match raw.split_once(':') {
        Some((p, n)) => (p.to_string(), n.to_string()),
        None => (String::new(), raw.to_string()),
    }
}

fn open_node(e: &BytesStart<'_>, scopes: &mut Scopes, nodes: &mut usize) -> Result<Node, String> {
    scopes.open();
    if scopes.depth > MAX_DEPTH {
        return Err(format!(
            "Елементи файлу вкладено глибше ніж на {MAX_DEPTH} рівні"
        ));
    }
    let raw_name = e.name().into_inner().to_string();
    let mut raw_attrs = Vec::new();
    for a in e.attributes() {
        let a = a.map_err(|err| format!("Некоректний атрибут: {err}"))?;
        if raw_attrs.len() >= MAX_ATTRIBUTES {
            return Err(format!(
                "Елемент {raw_name} має понад {MAX_ATTRIBUTES} атрибути"
            ));
        }
        let key = a.key.into_inner().to_string();
        // References are resolved; the value's whitespace stays as written.
        let value = quick_xml::escape::unescape(&a.value)
            .map_err(|err| format!("Некоректне значення атрибута {key}: {err}"))?
            .into_owned();
        if key == "xmlns" {
            scopes.declare("", &value)?;
        } else if let Some(p) = key.strip_prefix("xmlns:") {
            scopes.declare(p, &value)?;
        }
        raw_attrs.push((key, value));
    }
    *nodes = nodes.saturating_add(raw_attrs.len() + 1);
    if *nodes > MAX_NODES {
        return Err("Файл завеликий: у ньому забагато елементів".into());
    }
    let (prefix, name) = split_name(&raw_name);
    let ns = match scopes.of(&prefix) {
        Some(ns) => ns.to_string(),
        None if prefix.is_empty() => String::new(),
        None => {
            return Err(format!(
                "Префікс «{prefix}» елемента {raw_name} не оголошено"
            ));
        }
    };
    let mut attrs = Vec::with_capacity(raw_attrs.len());
    for (key, value) in raw_attrs {
        let (p, n) = split_name(&key);
        let ans = if key == "xmlns" || p == "xmlns" || p.is_empty() {
            String::new()
        } else if p == "xml" {
            "http://www.w3.org/XML/1998/namespace".to_string()
        } else {
            match scopes.of(&p) {
                Some(ns) => ns.to_string(),
                None => return Err(format!("Префікс «{p}» атрибута {key} не оголошено")),
            }
        };
        attrs.push(Attr {
            prefix: p,
            name: n,
            ns: ans,
            value,
        });
    }
    Ok(Node {
        prefix,
        name,
        ns,
        attrs,
        children: Vec::new(),
        text: String::new(),
        mixed: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_entities_and_attributes() {
        let doc = parse(
            r#"<?xml version="1.0" encoding="windows-1251"?><A xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:nil="true"><B ROWNUM="1">x &amp; &quot;y&quot; &#1028;</B><C/></A>"#,
        )
        .unwrap();
        assert_eq!(doc.encoding.as_deref(), Some("windows-1251"));
        assert_eq!(doc.root.name, "A");
        assert_eq!(doc.root.attr_ns(XSI_NS, "nil"), Some("true"));
        assert_eq!(doc.root.children[0].text, "x & \"y\" Є");
        assert_eq!(doc.root.children[0].attr("ROWNUM"), Some("1"));
        assert_eq!(doc.root.children[1].name, "C");
    }

    #[test]
    fn rejects_doctype_unknown_entities_and_garbage() {
        assert!(parse("<!DOCTYPE a><a/>").is_err());
        assert!(parse("<a>&nbsp;</a>").is_err());
        assert!(parse("<a><b></a>").is_err());
        assert!(parse("<a/><b/>").is_err());
        assert!(parse("").is_err());
    }

    #[test]
    fn the_values_of_attributes_are_read_as_written() {
        let element = |n: usize| {
            let attrs: String = (0..n).map(|i| format!(" a{i}=\"&lt;\t{i}\"")).collect();
            format!("<x{attrs}/>")
        };
        let doc = parse(&element(MAX_ATTRIBUTES)).unwrap();
        // The whitespace of a value stays as written.
        assert_eq!(doc.root.attr("a7"), Some("<\t7"));
        let e = parse(&element(200_000)).unwrap_err();
        assert!(e.message.contains("понад 64 атрибути"), "{e}");
    }

    #[test]
    fn decodes_cp1251_by_default_and_rejects_other_encodings() {
        let (text, enc) =
            decode(b"<?xml version=\"1.0\" encoding=\"windows-1251\"?><a>\xb2</a>").unwrap();
        assert_eq!(enc.as_deref(), Some("windows-1251"));
        assert!(text.ends_with("<a>І</a>"));
        assert!(decode(b"<?xml version=\"1.0\" encoding=\"koi8-u\"?><a/>").is_err());
        let (t, _) =
            decode("<?xml version=\"1.0\" encoding=\"UTF-8\"?><a>Ї</a>".as_bytes()).unwrap();
        assert!(t.ends_with("<a>Ї</a>"));
    }

    #[test]
    fn a_document_deeper_than_the_forms_is_refused() {
        let nested = |levels: usize| format!("{}{}", "<a>".repeat(levels), "</a>".repeat(levels));
        assert!(parse(&nested(MAX_DEPTH)).is_ok());
        for levels in [MAX_DEPTH + 1, 200_000] {
            let e = parse(&nested(levels)).unwrap_err();
            assert!(e.message.contains("вкладено глибше"), "{e}");
        }
    }

    #[test]
    fn an_element_with_more_attributes_than_the_forms_is_refused() {
        let with = |n: usize| {
            let attrs: String = (0..n).map(|i| format!(" a{i}=\"\"")).collect();
            format!("<a{attrs}/>")
        };
        assert!(parse(&with(MAX_ATTRIBUTES)).is_ok());
        for n in [MAX_ATTRIBUTES + 1, 200_000] {
            let e = parse(&with(n)).unwrap_err();
            assert!(e.message.contains("64 атрибути"), "{e}");
        }
    }

    #[test]
    fn a_namespace_is_in_force_inside_its_element_only() {
        let doc = parse(r#"<a xmlns:p="1"><b xmlns:p="2"><p:c/></b><p:d/></a>"#).unwrap();
        assert_eq!(doc.root.children[0].children[0].ns, "2");
        assert_eq!(doc.root.children[1].ns, "1");
        assert!(parse(r#"<a><b xmlns:p="1"/><p:c/></a>"#).is_err());
        // An element with its own namespaces at each level: all the declarations are counted.
        let deep: String = (0..5)
            .map(|l| {
                let ns: String = (0..20).map(|i| format!(" xmlns:n{l}x{i}=\"u\"")).collect();
                format!("<a{ns}>")
            })
            .collect();
        let e = parse(&format!("{deep}{}", "</a>".repeat(5))).unwrap_err();
        assert!(e.message.contains("просторів імен"), "{e}");
    }

    #[test]
    fn a_document_of_too_many_elements_is_refused() {
        let e = parse(&format!("<a>{}</a>", "<b/>".repeat(MAX_NODES))).unwrap_err();
        assert!(e.message.contains("забагато елементів"), "{e}");
    }

    #[test]
    fn marks_mixed_content() {
        let doc = parse("<a>text<b/></a>").unwrap();
        assert!(doc.root.mixed);
        let doc = parse("<a> <b/> </a>").unwrap();
        assert!(!doc.root.mixed);
    }
}
