//! Model-friendly identifiers are lowered to the existing short native recipe
//! vocabulary. Legacy keys remain byte-identical, including persistent IDs.
use super::{bad, key};
use crate::types::Result;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

fn field(name: &str) -> bool {
    matches!(
        name,
        "key"
            | "building_key"
            | "prototype"
            | "part"
            | "instance"
            | "material"
            | "group"
            | "group_key"
            | "key_prefix"
            | "root_key_prefix"
            | "base"
            | "wall_material"
            | "frame_material"
            | "glass_material"
            | "leaf_material"
            | "spandrel_material"
            | "post_material"
            | "handrail_material"
            | "structure_material"
            | "finish_material"
    )
}
fn visit_names(v: &Value, names: &mut BTreeSet<String>) {
    match v {
        Value::Object(o) => {
            for (k, v) in o {
                if field(k) {
                    if let Some(s) = v.as_str() {
                        names.insert(s.into());
                    }
                } else if k == "slot_patterns" {
                    if let Some(a) = v.as_array() {
                        names.extend(a.iter().filter_map(Value::as_str).map(str::to_owned));
                    }
                }
                visit_names(v, names);
            }
        }
        Value::Array(a) => {
            for v in a {
                visit_names(v, names);
            }
        }
        _ => {}
    }
}
fn rewrite(v: &mut Value, names: &BTreeMap<String, String>) {
    match v {
        Value::Object(o) => {
            for (k, v) in o {
                if field(k) {
                    if let Some(s) = v.as_str().and_then(|s| names.get(s)) {
                        *v = Value::String(s.clone());
                    }
                } else if k == "slot_patterns" {
                    if let Some(a) = v.as_array_mut() {
                        for s in a {
                            if let Some(t) = s.as_str().and_then(|s| names.get(s)) {
                                *s = Value::String(t.clone());
                            }
                        }
                    }
                }
                rewrite(v, names);
            }
        }
        Value::Array(a) => {
            for v in a {
                rewrite(v, names);
            }
        }
        _ => {}
    }
}
fn alias(s: &str) -> String {
    let hex = Sha256::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    format!("k{}", &hex[..9])
}
fn generated(map: &mut BTreeMap<String, String>, prefix: &str, suffix: &str) -> Result<()> {
    let name = format!("{prefix}{suffix}");
    let mapped = format!(
        "{}{suffix}",
        map.get(prefix).map(String::as_str).unwrap_or(prefix)
    );
    if mapped != name {
        // A derived occurrence reference must agree with the effective prefix,
        // not the independent hash of the expanded raw identifier.
        map.insert(name, mapped);
    }
    Ok(())
}
pub(crate) fn normalize_identifiers(v: &mut Value) -> Result<BTreeMap<String, String>> {
    let mut raw = BTreeSet::new();
    visit_names(v, &mut raw);
    let mut map = BTreeMap::new();
    for s in raw {
        if key(&s) {
            map.insert(s.clone(), s);
        } else if !s.is_empty()
            && s.len() <= 64
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            map.insert(s.clone(), alias(&s));
        }
        // Invalid characters remain invalid for the existing typed compiler.
    }
    if let Some(patterns) = v["instance_patterns"].as_array() {
        for p in patterns {
            for field in ["key_prefix", "group_key"] {
                if field == "group_key" && p["group_mode"] != "indexed" {
                    continue;
                }
                if let Some(key) = p[field].as_str() {
                    for index in 0..p["count"].as_u64().unwrap_or(0).min(32) {
                        generated(&mut map, key, &index.to_string())?;
                    }
                }
            }
        }
    }
    if let Some(prefix) = v["module_repeat"]["root_key_prefix"].as_str() {
        let count = v["instance_patterns"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|p| p["count"].as_u64())
            .unwrap_or(0)
            .min(32);
        for index in 0..count {
            generated(&mut map, prefix, &index.to_string())?;
        }
    }
    for (field, suffix2) in [
        ("hosted_window_families", "-win"),
        ("hosted_door_families", "-door"),
    ] {
        if let Some(families) = v[field].as_array() {
            for f in families {
                for row in
                    std::iter::once(f).chain(f["occurrences"].as_array().into_iter().flatten())
                {
                    if let Some(k) = row["key"].as_str() {
                        for suffix in ["-host", suffix2] {
                            generated(&mut map, k, suffix)?;
                        }
                    }
                }
            }
        }
    }
    let mut reverse = BTreeMap::new();
    for (old, new) in &map {
        if let Some(other) = reverse.insert(new, old) {
            if other != old {
                return Err(bad(
                    "component identifier alias collision; use distinct logical keys",
                ));
            }
        }
    }
    rewrite(v, &map);
    map.retain(|old, new| old != new);
    Ok(map)
}

#[cfg(test)]
mod stair_material_alias_tests {
    use super::*;
    #[test]
    fn stair_material_alias_matches_declaration_and_preserves_short_key() {
        let mut recipe = serde_json::json!({"materials":[{"key":"long-structural-material"},{"key":"finish"}],"switchback_stair_families":[{"structure_material":"long-structural-material","finish_material":"finish"}],"stair_plate_families":[{"structure_material":"long-structural-material","finish_material":"finish"}]});
        let aliases = normalize_identifiers(&mut recipe).unwrap();
        let actual = aliases.get("long-structural-material").unwrap();
        assert!(actual.len() <= 16);
        assert_eq!(recipe["materials"][0]["key"], actual.as_str());
        for key in ["switchback_stair_families", "stair_plate_families"] {
            assert_eq!(recipe[key][0]["structure_material"], actual.as_str());
            assert_eq!(recipe[key][0]["finish_material"], "finish");
        }
    }
}
