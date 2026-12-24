//! Fixed-datum same-document bay width edit.
use super::*;
pub(crate) fn prepare_bay_width_seed_delta(
    raw_old: &[u8],
    old_plan: &Value,
    expected: i64,
    target: i64,
    frame_station_policy: &str,
) -> Result<WallSeedDelta> {
    let datums = datums_from_plan(old_plan)?;
    let old = prepare_connected_at_datums(raw_old, Some(&datums))?;
    if frame_station_policy != "fixed_world_positions" {
        return Err(bad("explicit fixed structure station policy required"));
    }
    if &old != old_plan || old["execution_authorized"] != false || expected == target {
        return Err(bad("stale or no-op bay width"));
    }
    let mut recipe = old["recipe"].clone();
    let width = recipe["unit_centerline_mm"][0]
        .as_i64()
        .ok_or_else(|| bad("old bay width"))?;
    if width != expected {
        return Err(bad("stale bay width"));
    }
    let change = target
        .checked_sub(expected)
        .ok_or_else(|| bad("bay width overflow"))?;
    if change % 125 != 0 {
        return Err(bad("exact bay increment requires 125mm multiple"));
    }
    let stations = delta_rows(&recipe["unit_stations_mm"])?.len();
    let xs = (0..stations)
        .map(|i| {
            target
                .checked_mul(i as i64)
                .ok_or_else(|| bad("bay station overflow"))
        })
        .collect::<Result<Vec<_>>>()?;
    recipe["unit_centerline_mm"][0] = json!(target);
    recipe["unit_stations_mm"] = json!(xs);
    let next = prepare_connected_at_datums(&delta_encode(&recipe)?, Some(&datums))?;
    if datums_from_plan(&next)? != datums {
        return Err(bad("fixed native datum changed"));
    }
    let a = &old["component_layout_plan"];
    let b = &next["component_layout_plan"];
    let mut ma = a["document_manifest_template"].clone();
    let mb = &b["document_manifest_template"];
    let bp = delta_rows(&mb["prototypes"])?;
    let ap = ma["prototypes"]
        .as_array_mut()
        .ok_or_else(|| bad("prototype table"))?;
    if ap.len() != bp.len() {
        return Err(bad("prototype coverage"));
    }
    let mut moves = BTreeMap::new();
    let mut names = BTreeSet::new();
    for (p, q) in ap.iter_mut().zip(bp) {
        let qi = delta_rows(&q["instances"])?;
        let pi = p["instances"]
            .as_array_mut()
            .ok_or_else(|| bad("instance table"))?;
        if pi.len() != qi.len() {
            return Err(bad("root coverage"));
        }
        for (i, j) in pi.iter_mut().zip(qi) {
            let k = delta_text(&i["key"])?.to_owned();
            if !names.insert(k.clone()) || i["key"] != j["key"] {
                return Err(bad("root key"));
            }
            let x: [i64; 3] = serde_json::from_value(i["translation_mm"].clone())
                .map_err(|_| bad("root translation"))?;
            let y: [i64; 3] = serde_json::from_value(j["translation_mm"].clone())
                .map_err(|_| bad("root translation"))?;
            let idx = if k.starts_with("party-") || k.starts_with("unit-") {
                let mut fields = k.split('-');
                let role = fields.next().unwrap_or("");
                let floor = fields
                    .next()
                    .and_then(|v| v.parse::<usize>().ok())
                    .ok_or_else(|| bad("bay floor key"))?;
                if floor >= delta_rows(&recipe["floors"])?.len() {
                    return Err(bad("bay floor key"));
                }
                let j = fields
                    .next()
                    .and_then(|v| v.parse::<usize>().ok())
                    .filter(|j| *j < stations || role == "party" && *j == stations)
                    .ok_or_else(|| bad("bay station key"))?;
                if fields.next().is_some() {
                    return Err(bad("bay station key"));
                }
                j
            } else {
                0
            };
            if x[1..] != y[1..]
                || x[0].checked_add(
                    change
                        .checked_mul(idx as i64)
                        .ok_or_else(|| bad("bay move overflow"))?,
                ) != Some(y[0])
            {
                return Err(bad("inconsistent fixed-datum bay station"));
            }
            if x != y {
                moves.insert(k, (x, y));
            }
            i["translation_mm"] = j["translation_mm"].clone();
        }
    }
    if &ma != mb || moves.is_empty() {
        return Err(bad("manifest identity or empty bay move"));
    }
    let ca = by_id(delta_rows(&a["assembly_plan"]["components"])?)?;
    let cb = by_id(delta_rows(&b["assembly_plan"]["components"])?)?;
    let pa = delta_commands(&a["assembly_plan"])?;
    let pb = delta_commands(&b["assembly_plan"])?;
    if ca.keys().ne(cb.keys()) || ca.keys().ne(pa.keys()) || pa.keys().ne(pb.keys()) {
        return Err(bad("seed coverage"));
    }
    let selected = pa
        .keys()
        .filter(|id| pa.get(*id) != pb.get(*id))
        .cloned()
        .collect::<BTreeSet<_>>();
    if !(1..=64).contains(&selected.len()) {
        return Err(bad("bay geometry seed budget"));
    }
    for (id, c) in &pa {
        if selected.contains(id) {
            let mut x = c.clone();
            x["width"] = pb[id]["width"].clone();
            if x != pb[id]
                || !matches!(ca[id]["role"].as_str(), Some("wall" | "floor" | "roof"))
                || ca[id]["role"] != cb[id]["role"]
            {
                return Err(bad("bay edit changed nonwidth seed"));
            }
        } else if ca[id] != cb[id] {
            return Err(bad("unselected seed changed"));
        }
    }
    let wa = world_map(a)?;
    let wb = world_map(b)?;
    if wa.keys().ne(wb.keys()) {
        return Err(bad("world coverage"));
    }
    for (k, x) in &wa {
        let y = &wb[k];
        if x["group"] != y["group"]
            || (!selected.contains(&k.1) && !moves.contains_key(&k.0) && x != y)
        {
            return Err(bad("unrelated occurrence changed"));
        }
    }
    let va = delta_rows(&a["world_protected_voids"])?;
    let vb = delta_rows(&b["world_protected_voids"])?;
    if va.len() != vb.len()
        || va
            .iter()
            .zip(vb)
            .any(|(x, y)| x["instance"] != y["instance"])
    {
        return Err(bad("void coverage"));
    }
    let components = delta_rows(&b["assembly_plan"]["components"])?
        .iter()
        .filter(|r| r["id"].as_str().is_some_and(|k| selected.contains(k)))
        .cloned()
        .collect::<Vec<_>>();
    let commands = pb
        .iter()
        .filter(|(k, _)| selected.contains(*k))
        .map(|(_, v)| v.clone())
        .collect::<Vec<_>>();
    let mut claims = BTreeSet::new();
    for row in &components {
        for claim in delta_rows(&row["claims"])? {
            claims.insert(delta_text(claim)?.to_owned());
        }
    }
    let mut stage = b["assembly_plan"].clone();
    let filtered = delta_rows(&stage["claims"])?
        .iter()
        .filter(|r| r["id"].as_str().is_some_and(|k| claims.contains(k)))
        .cloned()
        .collect::<Vec<_>>();
    stage["component_count"] = json!(selected.len());
    stage["components"] = json!(components);
    stage["claims"] = json!(filtered);
    stage["batches"] =
        json!([{"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":commands}]);
    stage["protected_voids"] = json!([]);
    stage["scope"] = json!("selected_bay_width_seed_delta_not_a_document");
    Ok(WallSeedDelta {
        next,
        selected,
        stage,
        moves,
    })
}
