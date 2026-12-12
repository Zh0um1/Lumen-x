//! Small namespace-aware XML pull parser implementing the subset of
//! `quick-xml` used by Lumen's OOXML preview extractor.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XmlVersion {
    Implicit1_0,
}

pub mod escape {
    pub fn resolve_xml_entity(name: &[u8]) -> Option<&'static str> {
        match name {
            b"amp" => Some("&"),
            b"lt" => Some("<"),
            b"gt" => Some(">"),
            b"quot" => Some("\""),
            b"apos" => Some("'"),
            _ => None,
        }
    }
}

pub mod name {
    use std::borrow::Cow;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct QName<'a>(pub Cow<'a, str>);

    impl<'a> QName<'a> {
        pub fn local_name(&self) -> QName<'_> {
            let local = self
                .0
                .rsplit_once(':')
                .map(|(_, local)| local)
                .unwrap_or(&self.0);
            QName(Cow::Borrowed(local))
        }
    }

    impl AsRef<str> for QName<'_> {
        fn as_ref(&self) -> &str {
            self.0.as_ref()
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Namespace<'a>(pub Cow<'a, str>);

    impl PartialEq<&str> for Namespace<'_> {
        fn eq(&self, other: &&str) -> bool {
            self.0.as_ref() == *other
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum ResolveResult<'a> {
        Unbound,
        Bound(Namespace<'a>),
    }
}

pub mod events {
    use super::XmlVersion;
    use crate::decode_attribute;
    use crate::name::QName;
    use std::borrow::Cow;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Attribute {
        pub key: QName<'static>,
        value: String,
    }

    impl Attribute {
        pub(crate) fn new(key: String, value: String) -> Self {
            Self {
                key: QName(Cow::Owned(key)),
                value,
            }
        }

        pub fn normalized_value(&self, _version: XmlVersion) -> crate::Result<Cow<'static, str>> {
            decode_attribute(&self.value).map(Cow::Owned)
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct BytesStart<'a> {
        pub(crate) name: String,
        pub(crate) attrs: Vec<Attribute>,
        pub(crate) namespace: String,
        pub(crate) _marker: std::marker::PhantomData<&'a ()>,
    }

    impl<'a> BytesStart<'a> {
        pub(crate) fn new(name: String, attrs: Vec<Attribute>, namespace: String) -> Self {
            Self {
                name,
                attrs,
                namespace,
                _marker: std::marker::PhantomData,
            }
        }

        pub fn local_name(&self) -> QName<'_> {
            let local = self
                .name
                .rsplit_once(':')
                .map(|(_, local)| local)
                .unwrap_or(&self.name);
            QName(Cow::Borrowed(local))
        }

        pub fn try_get_attribute(&self, key: &str) -> crate::Result<Option<Attribute>> {
            Ok(self
                .attrs
                .iter()
                .find(|attr| attr.key.local_name().as_ref() == key)
                .cloned())
        }

        pub fn attributes(&self) -> Attributes<'_> {
            Attributes {
                inner: self.attrs.iter(),
            }
        }

    }

    pub struct Attributes<'a> {
        inner: std::slice::Iter<'a, Attribute>,
    }

    impl Iterator for Attributes<'_> {
        type Item = crate::Result<Attribute>;

        fn next(&mut self) -> Option<Self::Item> {
            self.inner.next().cloned().map(Ok)
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct BytesEnd<'a> {
        pub(crate) name: String,
        pub(crate) namespace: String,
        pub(crate) _marker: std::marker::PhantomData<&'a ()>,
    }

    impl<'a> BytesEnd<'a> {
        pub(crate) fn new(name: String, namespace: String) -> Self {
            Self {
                name,
                namespace,
                _marker: std::marker::PhantomData,
            }
        }

        pub fn local_name(&self) -> QName<'_> {
            let local = self
                .name
                .rsplit_once(':')
                .map(|(_, local)| local)
                .unwrap_or(&self.name);
            QName(Cow::Borrowed(local))
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct BytesText<'a> {
        text: String,
        _marker: std::marker::PhantomData<&'a ()>,
    }

    impl<'a> BytesText<'a> {
        pub(crate) fn new(text: String) -> Self {
            Self {
                text,
                _marker: std::marker::PhantomData,
            }
        }

        pub fn xml10_content(&self) -> Cow<'_, str> {
            Cow::Borrowed(&self.text)
        }
    }

    pub type BytesCData<'a> = BytesText<'a>;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct BytesRef<'a> {
        raw: String,
        _marker: std::marker::PhantomData<&'a ()>,
    }

    impl<'a> BytesRef<'a> {
        pub(crate) fn new(raw: String) -> Self {
            Self {
                raw,
                _marker: std::marker::PhantomData,
            }
        }

        pub fn resolve_char_ref(&self) -> crate::Result<Option<char>> {
            let Some(number) = self.raw.strip_prefix('#') else {
                return Ok(None);
            };
            let value = if let Some(hex) = number.strip_prefix('x').or_else(|| number.strip_prefix('X')) {
                u32::from_str_radix(hex, 16)
            } else {
                number.parse::<u32>()
            }
            .map_err(|_| crate::Error::new("invalid numeric character reference"))?;
            char::from_u32(value)
                .map(Some)
                .ok_or_else(|| crate::Error::new("invalid XML character reference"))
        }

        pub fn into_inner(self) -> Vec<u8> {
            self.raw.into_bytes()
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Event<'a> {
        Start(BytesStart<'a>),
        End(BytesEnd<'a>),
        Text(BytesText<'a>),
        CData(BytesCData<'a>),
        GeneralRef(BytesRef<'a>),
        DocType(BytesText<'a>),
        Eof,
    }
}

pub mod reader {
    use super::events::{Attribute, BytesCData, BytesEnd, BytesRef, BytesStart, BytesText, Event};
    use super::name::{Namespace, ResolveResult};
    use super::{Error, Result};
    use std::borrow::Cow;
    use std::collections::HashMap;

    #[derive(Clone, Copy, Debug, Default)]
    pub struct Config {
        pub expand_empty_elements: bool,
    }

    pub struct NsReader<R> {
        input: String,
        position: usize,
        namespaces: Vec<HashMap<String, String>>,
        pub config: Config,
        pending_end: Option<(String, String)>,
        _reader: std::marker::PhantomData<R>,
    }

    impl NsReader<&[u8]> {
        pub fn from_str(xml: &str) -> NsReader<&[u8]> {
            NsReader {
                input: xml.to_owned(),
                position: 0,
                namespaces: vec![HashMap::new()],
                config: Config::default(),
                pending_end: None,
                _reader: std::marker::PhantomData,
            }
        }
    }

    impl<R> NsReader<R> {
        pub fn config_mut(&mut self) -> &mut Config {
            &mut self.config
        }

        pub fn read_resolved_event(&mut self) -> Result<(ResolveResult<'static>, Event<'static>)> {
            if let Some((name, namespace)) = self.pending_end.take() {
                self.namespaces.pop();
                return Ok((
                    bound(namespace),
                    Event::End(BytesEnd::new(name, String::new())),
                ));
            }
            if self.position >= self.input.len() {
                return Ok((ResolveResult::Unbound, Event::Eof));
            }
            let bytes = self.input.as_bytes();
            if bytes[self.position] != b'<' {
                return self.read_text();
            }
            if self.input[self.position..].starts_with("<?") {
                self.skip("?>")?;
                return self.read_resolved_event();
            }
            if self.input[self.position..].starts_with("<!--") {
                self.skip("-->")?;
                return self.read_resolved_event();
            }
            if self.input[self.position..].starts_with("<![CDATA[") {
                let start = self.position + 9;
                let Some(end) = self.input[start..].find("]]>") else {
                    return Err(Error::new("unterminated CDATA section"));
                };
                let text = self.input[start..start + end].to_owned();
                self.position = start + end + 3;
                return Ok((
                    ResolveResult::Unbound,
                    Event::CData(BytesCData::new(text)),
                ));
            }
            if self.input[self.position..].starts_with("<!DOCTYPE") {
                let end = doctype_end(&self.input[self.position..])?;
                let raw = self.input[self.position..self.position + end].to_owned();
                self.position += end;
                return Ok((
                    ResolveResult::Unbound,
                    Event::DocType(BytesText::new(raw)),
                ));
            }
            if self.input[self.position..].starts_with("</") {
                return self.read_end();
            }
            if self.input[self.position..].starts_with("<!") {
                return Err(Error::new("unsupported XML declaration"));
            }
            self.read_start()
        }

        fn read_text(&mut self) -> Result<(ResolveResult<'static>, Event<'static>)> {
            let rest = &self.input[self.position..];
            let end = rest
                .char_indices()
                .find(|(_, ch)| matches!(ch, '<' | '&'))
                .map(|(index, _)| index)
                .unwrap_or(rest.len());
            if end > 0 {
                let text = rest[..end].to_owned();
                self.position += end;
                return Ok((
                    ResolveResult::Unbound,
                    Event::Text(BytesText::new(text)),
                ));
            }
            let Some(after) = rest.strip_prefix('&') else {
                return Err(Error::new("invalid XML text state"));
            };
            let Some(end) = after.find(';') else {
                return Err(Error::new("unterminated XML entity reference"));
            };
            let raw = after[..end].to_owned();
            self.position += end + 2;
            Ok((
                ResolveResult::Unbound,
                Event::GeneralRef(BytesRef::new(raw)),
            ))
        }

        fn read_start(&mut self) -> Result<(ResolveResult<'static>, Event<'static>)> {
            let start = self.position + 1;
            let end = tag_end(&self.input[start..])?;
            let mut body = &self.input[start..start + end];
            let empty = body.ends_with('/');
            if empty {
                body = body[..body.len() - 1].trim_end();
            }
            let (name, raw_attrs) = split_name_and_attrs(body)?;
            let mut attrs = Vec::new();
            for (key, value) in raw_attrs {
                attrs.push(Attribute::new(key, value));
            }

            let mut map = self
                .namespaces
                .last()
                .cloned()
                .unwrap_or_default();
            for attr in &attrs {
                let raw = attr.key.0.as_ref();
                if raw == "xmlns" {
                    let value = attr
                        .normalized_value(super::XmlVersion::Implicit1_0)?
                        .into_owned();
                    if value.is_empty() {
                        map.remove("");
                    } else {
                        map.insert(String::new(), value);
                    }
                } else if let Some(prefix) = raw.strip_prefix("xmlns:") {
                    map.insert(
                        prefix.to_owned(),
                        attr.normalized_value(super::XmlVersion::Implicit1_0)?
                            .into_owned(),
                    );
                }
            }
            self.namespaces.push(map);
            let namespace = self.resolve(&name);
            self.position = start + end + 1;
            if empty && self.config.expand_empty_elements {
                self.pending_end = Some((name.clone(), namespace.clone()));
            }
            Ok((
                bound(namespace.clone()),
                Event::Start(BytesStart::new(name, attrs, namespace)),
            ))
        }

        fn read_end(&mut self) -> Result<(ResolveResult<'static>, Event<'static>)> {
            let start = self.position + 2;
            let Some(end) = self.input[start..].find('>') else {
                return Err(Error::new("unterminated closing tag"));
            };
            let name = self.input[start..start + end].trim().to_owned();
            let namespace = self.resolve(&name);
            self.position = start + end + 1;
            self.namespaces.pop();
            Ok((
                bound(namespace.clone()),
                Event::End(BytesEnd::new(name, namespace)),
            ))
        }

        fn resolve(&self, name: &str) -> String {
            let map = self.namespaces.last();
            if let Some((prefix, _)) = name.split_once(':') {
                map.and_then(|map| map.get(prefix))
                    .cloned()
                    .unwrap_or_default()
            } else {
                map.and_then(|map| map.get(""))
                    .cloned()
                    .unwrap_or_default()
            }
        }

        fn skip(&mut self, terminator: &str) -> Result<()> {
            let Some(end) = self.input[self.position..].find(terminator) else {
                return Err(Error::new("unterminated XML declaration or comment"));
            };
            self.position += end + terminator.len();
            Ok(())
        }
    }

    fn bound(namespace: String) -> ResolveResult<'static> {
        if namespace.is_empty() {
            ResolveResult::Unbound
        } else {
            ResolveResult::Bound(Namespace(Cow::Owned(namespace)))
        }
    }

    fn tag_end(input: &str) -> Result<usize> {
        let mut quote = None;
        for (index, ch) in input.char_indices() {
            match (quote, ch) {
                (Some(open), ch) if ch == open => quote = None,
                (None, '"' | '\'') => quote = Some(ch),
                (None, '>') => return Ok(index),
                _ => {}
            }
        }
        Err(Error::new("unterminated start tag"))
    }

    fn doctype_end(input: &str) -> Result<usize> {
        let mut brackets = 0usize;
        let mut quote = None;
        for (index, ch) in input.char_indices() {
            match (quote, ch) {
                (Some(open), ch) if ch == open => quote = None,
                (None, '"' | '\'') => quote = Some(ch),
                (None, '[') => brackets += 1,
                (None, ']') => brackets = brackets.saturating_sub(1),
                (None, '>') if brackets == 0 => return Ok(index + 1),
                _ => {}
            }
        }
        Err(Error::new("unterminated DOCTYPE"))
    }

    fn split_name_and_attrs(body: &str) -> Result<(String, Vec<(String, String)>)> {
        let mut chars = body.char_indices();
        let Some((_, first)) = chars.next() else {
            return Err(Error::new("empty start tag"));
        };
        if first.is_whitespace() || first == '/' {
            return Err(Error::new("invalid start tag name"));
        }
        let mut name_end = body.len();
        for (index, ch) in body.char_indices() {
            if ch.is_whitespace() {
                name_end = index;
                break;
            }
        }
        let name = body[..name_end].to_owned();
        let mut attrs = Vec::new();
        let mut rest = &body[name_end..];
        loop {
            rest = rest.trim_start();
            if rest.is_empty() {
                break;
            }
            let Some(eq) = rest.find('=') else {
                return Err(Error::new("attribute has no value"));
            };
            let key = rest[..eq].trim().to_owned();
            if key.is_empty() {
                return Err(Error::new("attribute has no name"));
            }
            rest = rest[eq + 1..].trim_start();
            let mut chars = rest.chars();
            let Some(quote @ ('"' | '\'')) = chars.next() else {
                return Err(Error::new("attribute value is not quoted"));
            };
            let value_start = 1;
            let Some(value_end) = rest[value_start..].find(quote) else {
                return Err(Error::new("unterminated attribute value"));
            };
            attrs.push((
                key,
                rest[value_start..value_start + value_end].to_owned(),
            ));
            rest = &rest[value_start + value_end + 1..];
        }
        Ok((name, attrs))
    }
}

fn decode_attribute(raw: &str) -> Result<String> {
    let mut output = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(index) = rest.find('&') {
        output.push_str(&rest[..index]);
        rest = &rest[index + 1..];
        let Some(end) = rest.find(';') else {
            return Err(Error::new("unterminated XML entity in attribute"));
        };
        let entity = &rest[..end];
        if let Some(character) = decode_char_ref(entity)? {
            output.push(character);
        } else if let Some(value) = escape::resolve_xml_entity(entity.as_bytes()) {
            output.push_str(value);
        } else {
            return Err(Error::new("custom XML entities are forbidden"));
        }
        rest = &rest[end + 1..];
    }
    output.push_str(rest);
    Ok(output)
}

fn decode_char_ref(raw: &str) -> Result<Option<char>> {
    let Some(number) = raw.strip_prefix('#') else {
        return Ok(None);
    };
    let value = if let Some(hex) = number
        .strip_prefix('x')
        .or_else(|| number.strip_prefix('X'))
    {
        u32::from_str_radix(hex, 16)
    } else {
        number.parse::<u32>()
    }
    .map_err(|_| Error::new("invalid numeric character reference"))?;
    char::from_u32(value)
        .map(Some)
        .ok_or_else(|| Error::new("invalid XML character reference"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    message: String,
}

impl Error {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::events::Event;
    use super::name::ResolveResult;
    use super::reader::NsReader;

    #[test]
    fn resolves_default_and_prefixed_namespaces() {
        let mut reader = NsReader::from_str(
            r#"<r:root xmlns:r="urn:r" xmlns="urn:d"><child x="1"/></r:root>"#,
        );
        reader.config_mut().expand_empty_elements = true;
        let (ns, event) = reader.read_resolved_event().unwrap();
        assert!(matches!(event, Event::Start(_)));
        assert!(matches!(ns, ResolveResult::Bound(ns) if ns.0 == "urn:r"));
        let (ns, _) = reader.read_resolved_event().unwrap();
        assert!(matches!(ns, ResolveResult::Bound(ns) if ns.0 == "urn:d"));
        let (_, event) = reader.read_resolved_event().unwrap();
        assert!(matches!(event, Event::End(_)));
        let (_, event) = reader.read_resolved_event().unwrap();
        assert!(matches!(event, Event::End(_)));
    }

    #[test]
    fn splits_general_entities_and_rejects_doctypes_at_callers() {
        let mut reader = NsReader::from_str("a&amp;b");
        let (_, first) = reader.read_resolved_event().unwrap();
        assert!(matches!(first, Event::Text(text) if text.xml10_content() == "a"));
        let (_, second) = reader.read_resolved_event().unwrap();
        assert!(matches!(second, Event::GeneralRef(_)));
        let (_, third) = reader.read_resolved_event().unwrap();
        assert!(matches!(third, Event::Text(text) if text.xml10_content() == "b"));

        let mut reader = NsReader::from_str("<!DOCTYPE foo [<!ENTITY x 'y'>]><a/>");
        let (_, event) = reader.read_resolved_event().unwrap();
        assert!(matches!(event, Event::DocType(_)));
    }

    #[test]
    fn quoted_attribute_values_may_contain_angle_brackets() {
        let mut reader = NsReader::from_str(r#"<a b="x>y" c='1'/>"#);
        let (_, event) = reader.read_resolved_event().unwrap();
        let Event::Start(start) = event else {
            panic!("expected start");
        };
        assert_eq!(
            start
                .try_get_attribute("b")
                .unwrap()
                .unwrap()
                .normalized_value(super::XmlVersion::Implicit1_0)
                .unwrap(),
            "x>y"
        );
    }
}
