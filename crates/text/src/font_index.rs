//! The JSON document model `LoadFonts` reads `fonts/index.json` with.
//!
//! The original parses with json-parser, which keeps object members in
//! document order, duplicates included, and looks keys up by first match;
//! [`Json`] keeps that model (serde_json's own `Value` would keep only the
//! last duplicate). Strings are used as C strings (up to the first NUL).

use std::fmt;

use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Json {
    Null,
    Bool,
    Number,
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

/// `json_value_none`.
static NONE: Json = Json::Null;

impl Json {
    /// `JsonParseEx`: parses, rejecting invalid UTF-8 in strings.
    pub(crate) fn parse(data: &[u8]) -> Result<Json, serde_json::Error> {
        serde_json::from_slice(data)
    }

    /// `operator[](const char *)`: the first member named `key`.
    pub(crate) fn get(&self, key: &str) -> &Json {
        match self {
            Json::Object(members) => members
                .iter()
                .find(|(name, _)| c_string(name) == key)
                .map(|(_, value)| value)
                .unwrap_or(&NONE),
            _ => &NONE,
        }
    }

    /// `u.string.ptr` as the C string the original uses.
    pub(crate) fn as_c_str(&self) -> Option<&str> {
        match self {
            Json::String(s) => Some(c_string(s)),
            _ => None,
        }
    }
}

/// The part of `s` before the first NUL.
pub(crate) fn c_string(s: &str) -> &str {
    s.split('\0').next().unwrap_or("")
}

struct JsonVisitor;

impl<'de> Visitor<'de> for JsonVisitor {
    type Value = Json;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_unit<E: de::Error>(self) -> Result<Json, E> {
        Ok(Json::Null)
    }
    fn visit_bool<E: de::Error>(self, _: bool) -> Result<Json, E> {
        Ok(Json::Bool)
    }
    fn visit_i64<E: de::Error>(self, _: i64) -> Result<Json, E> {
        Ok(Json::Number)
    }
    fn visit_u64<E: de::Error>(self, _: u64) -> Result<Json, E> {
        Ok(Json::Number)
    }
    fn visit_f64<E: de::Error>(self, _: f64) -> Result<Json, E> {
        Ok(Json::Number)
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<Json, E> {
        Ok(Json::String(v.to_owned()))
    }
    fn visit_string<E: de::Error>(self, v: String) -> Result<Json, E> {
        Ok(Json::String(v))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Json, A::Error> {
        let mut values = Vec::new();
        while let Some(value) = seq.next_element()? {
            values.push(value);
        }
        Ok(Json::Array(values))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Json, A::Error> {
        let mut members = Vec::new();
        while let Some(member) = map.next_entry::<String, Json>()? {
            members.push(member);
        }
        Ok(Json::Object(members))
    }
}

impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Json, D::Error> {
        deserializer.deserialize_any(JsonVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_order_and_duplicates() {
        let j = Json::parse(br#"{"a": 1, "b": "x", "a": "y", "c": [true, null]}"#).unwrap();
        assert_eq!(j.get("a"), &Json::Number);
        assert_eq!(j.get("b").as_c_str(), Some("x"));
        assert_eq!(j.get("zz"), &Json::Null);
        let Json::Object(m) = &j else { panic!() };
        assert_eq!(m.len(), 4);
        assert!(Json::parse(b"{\"a\": \"\xff\"}").is_err());
        assert!(Json::parse(b"{} x").is_err());
    }
}
