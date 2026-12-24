use byfiles_core::{ConvertError, Result};
use serde::Deserialize;
use serde::de::{DeserializeSeed, EnumAccess, Error, MapAccess, SeqAccess, VariantAccess, Visitor};
use serde_json::{Map, Number, Value};
use std::cell::Cell;
use std::fmt;

/// Aliases can make a tiny file describe gigabytes, so the result is measured while it is built.
const MIN_BUDGET: usize = 64 << 20;
const MAX_GROWTH: usize = 20;
/// Rough memory cost of a value apart from its text.
const NODE_COST: usize = 64;

pub fn parse(text: &str) -> Result<Value> {
    let budget = Cell::new(MIN_BUDGET.max(text.len().saturating_mul(MAX_GROWTH)));
    let mut documents = Vec::new();
    for document in serde_yaml_ng::Deserializer::from_str(text) {
        let node = Node(&budget).deserialize(document).map_err(|e| ConvertError::InvalidInput(e.to_string()))?;
        documents.push(node);
    }
    Ok(match documents.len() {
        0 => Value::Null,
        1 => documents.remove(0),
        _ => Value::Array(documents),
    })
}

/// YAML allows more than JSON: any type as a key, tags, NaN and "<<" merges.
#[derive(Clone, Copy)]
struct Node<'a>(&'a Cell<usize>);

impl Node<'_> {
    fn spend<E: Error>(&self, bytes: usize) -> std::result::Result<(), E> {
        let left = self.0.get().checked_sub(bytes + NODE_COST);
        self.0.set(left.ok_or_else(|| E::custom("the aliases expand to too much data"))?);
        Ok(())
    }
}

impl<'de> DeserializeSeed<'de> for Node<'_> {
    type Value = Value;

    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> std::result::Result<Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Node<'_> {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a YAML value")
    }

    fn visit_bool<E: Error>(self, v: bool) -> std::result::Result<Value, E> {
        self.spend(0)?;
        Ok(Value::Bool(v))
    }

    fn visit_i64<E: Error>(self, v: i64) -> std::result::Result<Value, E> {
        self.spend(0)?;
        Ok(v.into())
    }

    fn visit_u64<E: Error>(self, v: u64) -> std::result::Result<Value, E> {
        self.spend(0)?;
        Ok(v.into())
    }

    fn visit_i128<E: Error>(self, v: i128) -> std::result::Result<Value, E> {
        self.visit_string(v.to_string())
    }

    fn visit_u128<E: Error>(self, v: u128) -> std::result::Result<Value, E> {
        self.visit_string(v.to_string())
    }

    fn visit_f64<E: Error>(self, v: f64) -> std::result::Result<Value, E> {
        self.spend(0)?;
        Ok(Number::from_f64(v).map_or_else(|| Value::String(v.to_string()), Value::Number))
    }

    fn visit_str<E: Error>(self, v: &str) -> std::result::Result<Value, E> {
        self.spend(v.len())?;
        Ok(Value::String(v.into()))
    }

    fn visit_unit<E: Error>(self) -> std::result::Result<Value, E> {
        self.spend(0)?;
        Ok(Value::Null)
    }

    fn visit_none<E: Error>(self) -> std::result::Result<Value, E> {
        self.visit_unit()
    }

    fn visit_some<D: serde::Deserializer<'de>>(self, d: D) -> std::result::Result<Value, D::Error> {
        d.deserialize_any(self)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<Value, A::Error> {
        self.spend(0)?;
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(self)? {
            items.push(item);
        }
        Ok(Value::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> std::result::Result<Value, A::Error> {
        self.spend(0)?;
        let mut map = Map::new();
        let mut merged = Vec::new();
        while let Some(key) = access.next_key_seed(self)? {
            let value = access.next_value_seed(self)?;
            match (key, value) {
                (Value::String(k), Value::Object(base)) if k == "<<" => merged.push(base),
                (Value::String(k), Value::Array(bases)) if k == "<<" => {
                    merged.extend(
                        bases.into_iter().filter_map(|b| if let Value::Object(m) = b { Some(m) } else { None }),
                    );
                }
                (key, value) => {
                    let key = match key {
                        Value::String(k) => k,
                        other => other.to_string(),
                    };
                    if map.contains_key(&key) {
                        return Err(A::Error::custom(format!("duplicate key {key:?}")));
                    }
                    map.insert(key, value);
                }
            }
        }
        // Keys written in the map itself win over the merged ones.
        for (key, value) in merged.into_iter().flatten() {
            map.entry(key).or_insert(value);
        }
        Ok(Value::Object(map))
    }

    /// "!tag value": the tag has no equivalent elsewhere.
    fn visit_enum<A: EnumAccess<'de>>(self, access: A) -> std::result::Result<Value, A::Error> {
        let (_, content) = access.variant_seed(Tag)?;
        content.newtype_variant_seed(self)
    }
}

struct Tag;

impl<'de> DeserializeSeed<'de> for Tag {
    type Value = String;

    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> std::result::Result<String, D::Error> {
        String::deserialize(d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keeps_order_types_and_codes() {
        let text = "z: 1\na: [true, null, 1.5, '007', 007, 2024-01-05]\n1: x\nt: !punto {x: 1}\nn: .nan\n";
        let expected =
            json!({"z": 1, "a": [true, null, 1.5, "007", "007", "2024-01-05"], "1": "x", "t": {"x": 1}, "n": "NaN"});
        let value = parse(text).unwrap();
        assert_eq!(value, expected);
        assert_eq!(value.to_string(), expected.to_string());
    }

    #[test]
    fn merges_and_documents() {
        let text = "base: &b {a: 1, c: 2}\nd:\n  <<: *b\n  a: 9\n";
        assert_eq!(parse(text).unwrap()["d"], json!({"a": 9, "c": 2}));
        assert_eq!(parse("a: 1\n---\nb: 2\n").unwrap(), json!([{"a": 1}, {"b": 2}]));
        assert_eq!(parse("").unwrap(), Value::Null);
    }

    #[test]
    fn alias_bombs_are_refused() {
        let mut nested = "a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n".to_string();
        for i in 1..12 {
            nested += &format!("a{i}: &a{i} [{}]\n", vec![format!("*a{}", i - 1); 10].join(", "));
        }
        assert!(parse(&nested).is_err());
        let wide = format!("s: &s \"{}\"\nl: [{}]\n", "x".repeat(1 << 20), vec!["*s"; 5000].join(", "));
        assert!(parse(&wide).is_err());
    }

    #[test]
    fn strings_that_look_like_numbers_survive_a_round_trip() {
        let value = json!({"a": ["007", "1-2", "1e5", "true", "null", "1.0", "", "~", "2024-01-05", "año: \"x\"", "0x1F", "no"]});
        assert_eq!(parse(&serde_yaml_ng::to_string(&value).unwrap()).unwrap(), value);
    }
}
