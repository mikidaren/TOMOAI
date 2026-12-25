//! Compact explicitly parameterized rectangular prototype variants. Expansion
//! is a pure syntax lowering: the ordinary exact compiler still owns geometry,
//! stable member IDs, materials, voids, budgets and proof.
use super::{bad, key, Rect, Repeat, MAX_INPUT, V3};
use crate::types::Result;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PartOverride {
    key: String,
    origin_mm: Option<V3>,
    size_mm: Option<V3>,
    repeats: Option<Vec<Repeat>>,
    material: Option<String>,
    photo_region_note: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Variant {
    key: String,
    base: String,
    extent_mm: V3,
    local_min_mm: Option<V3>,
    part_overrides: Vec<PartOverride>,
    protected_voids: Option<Vec<Rect>>,
}
fn no_null(v: &Value) -> bool {
    v.as_object()
        .is_some_and(|o| o.values().all(|x| !x.is_null()))
}
/// Expand one level of variants of original complete prototypes. A selected
/// base is itself an ordinary placed Block; a variant always has its own
/// independent Block key, never an implicit scale or live dependency.
pub(super) fn expand(v: &mut Value) -> Result<()> {
    let Some(raw) = v.get("prototype_variants") else {
        return Ok(());
    };
    if v["evidence"] != json!({"kind":"explicit_concept"}) {
        return Err(bad(
            "prototype variants require explicit concept assumptions",
        ));
    }
    let rows = raw
        .as_array()
        .filter(|a| (1..=15).contains(&a.len()))
        .ok_or_else(|| bad("named prototype_variants (1..15) required"))?;
    if rows.iter().any(|row| {
        !no_null(row)
            || row.get("protected_voids").is_some_and(|v| {
                !v.as_array()
                    .is_some_and(|a| a.len() <= 32 && a.iter().all(no_null))
            })
            || !row["part_overrides"].as_array().is_some_and(|parts| {
                parts.len() <= 256
                    && parts.iter().all(|p| {
                        no_null(p)
                            && !p.get("repeats").is_some_and(|v| {
                                !v.as_array()
                                    .is_some_and(|a| a.len() <= 2 && a.iter().all(no_null))
                            })
                    })
            })
    }) {
        return Err(bad(
            "prototype variant and part overrides require named records without null",
        ));
    }
    let variants: Vec<Variant> =
        serde_json::from_value(raw.clone()).map_err(|_| bad("invalid prototype variant fields"))?;
    let base = v["prototypes"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() + variants.len() <= 16)
        .ok_or_else(|| bad("combined base and variant prototype count out of bounds"))?;
    let mut keys = BTreeSet::new();
    for p in base {
        let name = p["key"]
            .as_str()
            .ok_or_else(|| bad("base prototype key required"))?;
        if !key(name) || !keys.insert(name.to_owned()) {
            return Err(bad("duplicate or invalid base prototype key"));
        }
    }
    let mut expanded = Vec::new();
    for variant in variants {
        if !key(&variant.key) || !keys.insert(variant.key.clone()) {
            return Err(bad("duplicate or invalid variant key"));
        }
        let mut proto = base
            .iter()
            .find(|p| p["key"] == variant.base)
            .cloned()
            .ok_or_else(|| {
                bad("variant base must be an original complete prototype, not a derived variant")
            })?;
        proto["key"] = json!(variant.key);
        proto["extent_mm"] = json!(variant.extent_mm);
        if let Some(min) = variant.local_min_mm {
            proto["local_min_mm"] = json!(min);
        }
        if let Some(voids) = variant.protected_voids {
            proto["protected_voids"] = json!(voids);
        }
        let parts = proto["parts"]
            .as_array_mut()
            .ok_or_else(|| bad("variant base parts missing"))?;
        let mut seen = BTreeSet::new();
        for patch in variant.part_overrides {
            if !seen.insert(patch.key.clone()) {
                return Err(bad("duplicate variant part override"));
            }
            let part = parts
                .iter_mut()
                .find(|p| p["key"] == patch.key)
                .ok_or_else(|| bad("variant part override key not in base prototype"))?;
            if patch.origin_mm.is_none()
                && patch.size_mm.is_none()
                && patch.repeats.is_none()
                && patch.material.is_none()
                && patch.photo_region_note.is_none()
            {
                return Err(bad(
                    "variant part override has no explicitly changed fields",
                ));
            }
            if !part["rect"].is_object() {
                return Err(bad("variant base part requires named rectangle"));
            }
            if let Some(o) = patch.origin_mm {
                part["rect"]["origin_mm"] = json!(o);
            }
            if let Some(s) = patch.size_mm {
                part["rect"]["size_mm"] = json!(s);
            }
            if let Some(repeats) = patch.repeats {
                part["repeats"] = json!(repeats);
            }
            if let Some(m) = patch.material {
                part["material"] = json!(m);
            }
            if let Some(note) = patch.photo_region_note {
                part["photo_region_note"] = json!(note);
            }
        }
        expanded.push(proto);
    }
    v.as_object_mut()
        .expect("named variant request")
        .remove("prototype_variants");
    v["prototypes"]
        .as_array_mut()
        .expect("validated original list")
        .extend(expanded);
    // Persisted edits materialize exactly this independent recipe, so keep it
    // inside the existing accepted recipe capacity rather than inflate it.
    if serde_json::to_vec(v)
        .map_err(|_| bad("variant recipe encoding"))?
        .len()
        > MAX_INPUT
    {
        return Err(bad(
            "expanded variant recipe exceeds existing layout input size",
        ));
    }
    Ok(())
}
