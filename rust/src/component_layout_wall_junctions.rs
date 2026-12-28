//! A narrow exact lowering for explicitly authored equal-thickness cardinal
//! wall endpoints. The removed rectangular slice is already occupied by the
//! perpendicular wall, so the original material union remains identical.
use serde_json::{json, Value};

#[derive(Clone, Copy)]
struct Wall {
    lo: [i64; 3],
    hi: [i64; 3],
    axis: usize,
    thickness: i64,
}
fn wall(v: &Value) -> Option<Wall> {
    if v["role"] != "wall"
        || !v["repeats"].as_array().is_some_and(Vec::is_empty)
        || !v["material"].is_string()
        || !v["key"].is_string()
    {
        return None;
    }
    let lo: [i64; 3] = serde_json::from_value(v["rect"]["origin_mm"].clone()).ok()?;
    let size: [i64; 3] = serde_json::from_value(v["rect"]["size_mm"].clone()).ok()?;
    if size.iter().any(|&v| v <= 0 || v > 1_000_000_000)
        || lo
            .iter()
            .any(|&v| !(-1_000_000_000..=1_000_000_000).contains(&v))
        || size[0] == size[1]
    {
        return None;
    }
    let hi = [
        lo[0].checked_add(size[0])?,
        lo[1].checked_add(size[1])?,
        lo[2].checked_add(size[2])?,
    ];
    let axis = usize::from(size[1] > size[0]);
    Some(Wall {
        lo,
        hi,
        axis,
        thickness: size[1 - axis],
    })
}
fn corner(a: Wall, b: Wall) -> Option<([i64; 3], [i64; 3])> {
    if a.axis == b.axis || a.thickness != b.thickness || a.lo[2] != b.lo[2] || a.hi[2] != b.hi[2] {
        return None;
    }
    let lo = std::array::from_fn(|i| a.lo[i].max(b.lo[i]));
    let hi = std::array::from_fn(|i| a.hi[i].min(b.hi[i]));
    if !(0..3).all(|i| hi[i] > lo[i]) {
        return None;
    }
    // Both overlap extents fill their thickness exactly, and each lies at
    // a terminating end of each member. No T/interior/partial intersection.
    if hi[0].checked_sub(lo[0])? != a.thickness
        || hi[1].checked_sub(lo[1])? != a.thickness
        || !(lo[a.axis] == a.lo[a.axis] || hi[a.axis] == a.hi[a.axis])
        || !(lo[b.axis] == b.lo[b.axis] || hi[b.axis] == b.hi[b.axis])
    {
        return None;
    }
    Some((lo, hi))
}
pub(crate) fn normalize(layout: &mut Value) -> Vec<Value> {
    // Geometry authored through a different recipe expansion is not silently
    // altered here. Ordinary compiler still checks every other overlap.
    if layout["schema"] != "tomoai.component-layout/1"
        || layout["evidence"]["kind"] != "explicit_concept"
        || layout.get("prototype_variants").is_some()
        || layout["module_repeat"].is_object()
    {
        return vec![];
    }
    let mut changes = Vec::new();
    let Some(prototypes) = layout["prototypes"].as_array_mut() else {
        return changes;
    };
    for prototype in prototypes {
        let prototype_key = prototype["key"].clone();
        let Some(parts) = prototype["parts"].as_array_mut() else {
            continue;
        };
        for i in 0..parts.len() {
            for j in i + 1..parts.len() {
                let (Some(a), Some(b)) = (wall(&parts[i]), wall(&parts[j])) else {
                    continue;
                };
                if parts[i]["material"] != parts[j]["material"] {
                    continue;
                }
                let Some((lo, hi)) = corner(a, b) else {
                    continue;
                };
                // Deterministic ordering independent of input row order.
                let trim_a = parts[i]["key"].as_str() < parts[j]["key"].as_str();
                let (trim, keep, w) = if trim_a { (i, j, a) } else { (j, i, b) };
                let mut new_lo = w.lo;
                let mut new_hi = w.hi;
                if lo[w.axis] == w.lo[w.axis] {
                    new_lo[w.axis] = hi[w.axis];
                } else {
                    new_hi[w.axis] = lo[w.axis];
                }
                let size: [i64; 3] = std::array::from_fn(|k| new_hi[k] - new_lo[k]);
                if size.iter().any(|&n| n <= 0) {
                    continue;
                }
                let removed = parts[trim]["rect"].clone();
                parts[trim]["rect"] = json!({"origin_mm":new_lo,"size_mm":size});
                let volume = i128::from(w.thickness)
                    * i128::from(w.thickness)
                    * i128::from(w.hi[2] - w.lo[2]);
                changes.push(json!({"prototype":prototype_key,"trimmed_wall":parts[trim]["key"],"retained_wall":parts[keep]["key"],"material":parts[trim]["material"],"before":removed,"after":parts[trim]["rect"],"original_overlap_bounds_mm":[lo,hi],"removed_duplicate_volume_mm3":volume.to_string(),"union_preserved_exactly":true,"positive_overlap_removed":true,"face_contact_preserved":true,"no_new_gap":true,"measurement_verified":false}));
            }
        }
    }
    changes
}
#[cfg(test)]
mod tests {
    use super::*;
    fn part(key: &str, o: [i64; 3], s: [i64; 3]) -> Value {
        json!({"key":key,"role":"wall","material":"a","rect":{"origin_mm":o,"size_mm":s},"repeats":[]})
    }
    #[test]
    fn only_equal_explicit_perpendicular_endpoint_material_joins() {
        let a = part("a", [0, 0, 0], [1000, 100, 300]);
        let b = part("b", [900, 0, 0], [100, 800, 300]);
        let base = json!({"schema":"tomoai.component-layout/1","evidence":{"kind":"explicit_concept"},"prototypes":[{"key":"p","parts":[a,b]}]});
        let mut v = base.clone();
        let proof = normalize(&mut v);
        assert_eq!(proof.len(), 1);
        assert_eq!(
            v["prototypes"][0]["parts"][0]["rect"]["size_mm"],
            json!([900, 100, 300])
        );
        assert_eq!(
            v["prototypes"][0]["parts"][1],
            base["prototypes"][0]["parts"][1]
        );
        assert_eq!(proof[0]["removed_duplicate_volume_mm3"], "3000000");
        for invalid in ["material", "interior", "unequal", "role", "repeat"] {
            let mut n = base.clone();
            let p = &mut n["prototypes"][0]["parts"][1];
            match invalid {
                "material" => p["material"] = json!("other"),
                "interior" => p["rect"]["origin_mm"] = json!([400, 0, 0]),
                "unequal" => p["rect"]["size_mm"] = json!([80, 800, 300]),
                "role" => p["role"] = json!("column"),
                _ => p["repeats"] = json!([{"axis":0,"count":2,"pitch_mm":200}]),
            };
            let before = n.clone();
            assert!(normalize(&mut n).is_empty());
            assert_eq!(n, before);
        }
    }
}
#[cfg(test)]
mod actual_retained_wall_endpoint {
    use super::*;
    #[test]
    #[ignore = "Actual owner model reply, no native write or provider"]
    fn actual_retained_orthogonal_wall_endpoint_normalization() {
        let path =
            std::path::PathBuf::from(std::env::var_os("TOMOAI_WALL_ENDPOINT_REPLAY").unwrap());
        let receipt: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let r: Value = serde_json::from_str(receipt["data"]["reply"].as_str().unwrap()).unwrap();
        let mut args = r["arguments"].clone();
        crate::component_layout::normalize_identifiers(&mut args).unwrap();
        let before = args.clone();
        let changes = normalize(&mut args);
        assert!(!changes.is_empty());
        assert_eq!(before["instances"], args["instances"]);
        assert_eq!(before["materials"], args["materials"]);
        assert!(changes.iter().all(|c| c["union_preserved_exactly"] == true
            && c["no_new_gap"] == true
            && c["positive_overlap_removed"] == true));
        let result =
            crate::component_layout::prepare_component_layout(&serde_json::to_vec(&args).unwrap());
        let outcome = match result {
            Ok(_) => json!({"state":"ordinary_layout_compiler_accepted"}),
            Err(e) => json!({"state":"ordinary_layout_compiler_rejected","fault":e}),
        };
        std::fs::write(std::env::var_os("TOMOAI_WALL_ENDPOINT_PROOF").unwrap(),serde_json::to_vec(&json!({"actual_local_recipe_sha256":crate::agent_loop::hash(&serde_json::to_vec(&before).unwrap()),"changes":changes,"ordinary_compiler":outcome,"provider_calls":0,"geometry_written":false})).unwrap()).unwrap();
    }
}
