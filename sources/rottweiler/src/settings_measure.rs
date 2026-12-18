//! Builds the bytes that both PCR 8 extensions measure from a settings tree.
//!
//! The tree is measured as OLPC canonical JSON followed by a newline, after `settings.aws.region`
//! is removed, the registry is removed from container image sources (see [`crate::image_source`]),
//! and floats are replaced by their JSON text as strings.

use crate::image_source;
use crate::zeroized_json::ZeroizedValue;
use serde::Serialize;
use snafu::prelude::*;
use zeroize::{Zeroize, Zeroizing};

type Result<T> = std::result::Result<T, snafu::Whatever>;

/// Settings that describe where a host is deployed rather than how it is configured.
pub const LOCATION_SETTINGS: &[&str] = &["settings.aws.region"];

/// Remove the location settings and the image registries from a settings tree, replace floats
/// with strings, and return its canonical measurement bytes.
///
/// The tree is consumed and its strings are zeroized when this returns; the result is zeroized
/// on drop as well.
pub fn measurement_bytes(mut settings: ZeroizedValue) -> Result<Zeroizing<Vec<u8>>> {
    remove_excluded(&mut settings, LOCATION_SETTINGS);
    image_source::strip_registries(&mut settings);
    floats_to_strings(&mut settings);
    canonicalize(&settings)
}

/// Remove every setting whose dotted path starts with one of `prefixes`, pruning objects left
/// empty, with the same prefix semantics as `apiclient get --exclude`.
fn remove_excluded(settings: &mut serde_json::Value, prefixes: &[&str]) {
    remove_excluded_recursive(settings, "", prefixes);
}

fn remove_excluded_recursive(
    value: &mut serde_json::Value,
    parent: &str,
    prefixes: &[&str],
) -> bool {
    let serde_json::Value::Object(map) = value else {
        return false;
    };
    let mut remove = Vec::new();
    let mut recurse = Vec::new();
    for key in map.keys() {
        let path = if parent.is_empty() {
            key.clone()
        } else {
            format!("{parent}.{key}")
        };
        if prefixes.iter().any(|prefix| path.starts_with(prefix)) {
            remove.push(key.clone());
        } else {
            recurse.push((key.clone(), path));
        }
    }
    for key in remove {
        if let Some(mut removed) = map.remove(&key) {
            zeroize_strings(&mut removed);
        }
    }
    for (key, path) in recurse {
        if let Some(nested) = map.get_mut(&key)
            && remove_excluded_recursive(nested, &path, prefixes)
        {
            map.remove(&key);
        }
    }
    map.is_empty()
}

/// Zeroize the strings of a value that is being discarded before the tree is dropped.
fn zeroize_strings(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::String(s) => s.zeroize(),
        serde_json::Value::Array(items) => items.iter_mut().for_each(zeroize_strings),
        serde_json::Value::Object(map) => map.values_mut().for_each(zeroize_strings),
        _ => {}
    }
}

/// Replace every float with a string of its JSON text (`0.8` becomes `"0.8"`, `1.0` becomes
/// `"1.0"`), since OLPC canonical JSON has no float encoding. Integers are unchanged.
fn floats_to_strings(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Number(n) if n.is_f64() => {
            *value = serde_json::Value::String(n.to_string());
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(floats_to_strings),
        serde_json::Value::Object(map) => map.values_mut().for_each(floats_to_strings),
        _ => {}
    }
}

/// Serialize settings as OLPC canonical JSON plus a trailing newline.
fn canonicalize(settings: &serde_json::Value) -> Result<Zeroizing<Vec<u8>>> {
    let mut buf = Zeroizing::new(Vec::new());
    let mut ser =
        serde_json::Serializer::with_formatter(&mut *buf, olpc_cjson::CanonicalFormatter::new());
    settings
        .serialize(&mut ser)
        .with_whatever_context(|_| "failed to canonicalize settings")?;
    buf.push(b'\n');
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use test_case::test_case;

    fn measured(v: serde_json::Value) -> String {
        String::from_utf8(measurement_bytes(ZeroizedValue::new(v)).unwrap().to_vec()).unwrap()
    }

    #[test]
    fn remove_excluded_drops_the_region_and_prunes_the_empty_aws_table() {
        let mut v = json!({"settings": {
            "updates": {"seed": 12, "ignore-waves": false},
            "network": {"hostname": "h"},
            "aws": {"region": "us-west-2"},
            "motd": "hi"
        }});
        remove_excluded(&mut v, LOCATION_SETTINGS);
        assert_eq!(
            v,
            json!({"settings": {
                "updates": {"seed": 12, "ignore-waves": false},
                "network": {"hostname": "h"},
                "motd": "hi"
            }})
        );
    }

    #[test]
    fn remove_excluded_keeps_other_aws_settings() {
        let mut v = json!({"settings": {"aws": {"region": "us-west-2", "profile": "default"}}});
        remove_excluded(&mut v, LOCATION_SETTINGS);
        assert_eq!(v, json!({"settings": {"aws": {"profile": "default"}}}));
    }

    #[test_case("settings.network", json!({}); "prefix matches sibling keys")]
    #[test_case("settings.network.", json!({"settings": {"network-connections": {"x": 1}}}); "trailing dot matches only the table")]
    fn remove_excluded_uses_apiclient_prefix_semantics(prefix: &str, expected: serde_json::Value) {
        let mut v =
            json!({"settings": {"network": {"hostname": "h"}, "network-connections": {"x": 1}}});
        remove_excluded(&mut v, &[prefix]);
        assert_eq!(v, expected);
    }

    #[test]
    fn measurement_bytes_excludes_region_and_strips_registries() {
        let v = json!({"settings": {
            "aws": {"region": "us-east-1"},
            "host-containers": {"admin": {"source": "328549459982.dkr.ecr.us-east-1.amazonaws.com/bottlerocket-admin:v0.21.6"}}
        }});
        assert_eq!(
            measured(v),
            "{\"settings\":{\"host-containers\":{\"admin\":{\"source\":\"bottlerocket-admin:v0.21.6\"}}}}\n"
        );
    }

    #[test]
    fn canonical_output_is_sorted_compact_and_newline_terminated() {
        let v = json!({"settings": {"motd": "hi", "aws": {"region": "us-west-2"}, "ntp": {"time-servers": ["a", "b"]}, "updates": {"ignore-waves": false, "seed": 1234}}});
        let expected = concat!(
            r#"{"settings":{"aws":{"region":"us-west-2"},"motd":"hi","ntp":{"time-servers":["a","b"]},"updates":{"ignore-waves":false,"seed":1234}}}"#,
            "\n"
        );
        assert_eq!(canonicalize(&v).unwrap().as_slice(), expected.as_bytes());
    }

    #[test_case(json!(0.8), "\"0.8\""; "fraction")]
    #[test_case(json!(1.0), "\"1.0\""; "whole float")]
    #[test_case(json!(1e-7), "\"1e-7\""; "exponent")]
    #[test_case(json!(1), "1"; "integer unchanged")]
    #[test_case(json!([0.5, {"x": 0.25}]), "[\"0.5\",{\"x\":\"0.25\"}]"; "nested")]
    fn floats_are_measured_as_strings(factor: serde_json::Value, expected: &str) {
        let v = json!({"settings": {"kubernetes": {"memory-throttling-factor": factor}}});
        assert_eq!(
            measured(v),
            format!(
                "{{\"settings\":{{\"kubernetes\":{{\"memory-throttling-factor\":{expected}}}}}}}\n"
            )
        );
    }

    #[test]
    fn canonicalize_rejects_floats() {
        assert!(canonicalize(&json!({"settings": {"x": 1.5}})).is_err());
    }
}
