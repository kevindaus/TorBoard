//! Canonical JSON (RFC 8785), limited to what TorBoard records contain:
//! no fractions, and no integer beyond 2^53 - 1.

use crate::{Error, Result};
use serde::Serialize;
use serde_json::Value;

pub const MAX_INTEGER: u64 = (1 << 53) - 1;

pub fn to_string<T: Serialize>(value: &T) -> Result<String> {
    let value = serde_json::to_value(value).map_err(|e| Error::Json(e.to_string()))?;
    let mut out = String::new();
    write(&value, &mut out)?;
    Ok(out)
}

fn write(value: &Value, out: &mut String) -> Result<()> {
    match value {
        Value::Number(n) => match n.as_u64() {
            Some(n) if n <= MAX_INTEGER => out.push_str(&n.to_string()),
            _ => return Err(Error::Invalid("numbers must be whole and at most 2^53 - 1")),
        },
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(item, out)?;
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
            out.push('{');
            for (i, (key, item)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::from(key.as_str()).to_string());
                out.push(':');
                write(item, out)?;
            }
            out.push('}');
        }
        // serde_json escapes strings exactly as RFC 8785 asks.
        Value::String(_) | Value::Bool(_) | Value::Null => out.push_str(&value.to_string()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canonical(json: &str) -> Result<String> {
        to_string(&serde_json::from_str::<Value>(json).unwrap())
    }

    #[test]
    fn strings_match_the_rfc_example() {
        // The string from section 3.2.2 of RFC 8785.
        let input = r#"{"string":"\u20ac$\u000F\u000aA'\u0042\u0022\u005c\\\"\/"}"#;
        let expected = "{\"string\":\"€$\\u000f\\nA'B\\\"\\\\\\\\\\\"/\"}";
        assert_eq!(canonical(input).unwrap(), expected);
    }

    #[test]
    fn keys_sort_by_utf16_as_in_the_rfc() {
        // Section 3.2.3: the emoji sorts before U+FB33 because of its surrogates.
        let input = r#"{"\u20ac":1,"\r":2,"\ufb33":3,"1":4,"\ud83d\ude00":5,"\u0080":6,"\u00f6":7}"#;
        let expected = "{\"\\r\":2,\"1\":4,\"\u{80}\":6,\"ö\":7,\"€\":1,\"😀\":5,\"\u{fb33}\":3}";
        assert_eq!(canonical(input).unwrap(), expected);
    }

    #[test]
    fn rejects_numbers_that_other_languages_would_round() {
        for bad in ["1.5", "-1", "9007199254740992", "1e30"] {
            assert!(canonical(bad).is_err(), "{bad}");
        }
        assert_eq!(canonical("9007199254740991").unwrap(), "9007199254740991");
    }
}
