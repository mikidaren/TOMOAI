//! Bind nominal analytical shapes to the reverified actual native archives and placements.
use super::*;
pub(super) fn rect(b: [[i64; 3]; 2]) -> AnalyticShape {
    AnalyticShape::RectPrism {
        origin_mm: b[0],
        size_mm: std::array::from_fn(|i| b[1][i] - b[0][i]),
    }
}
pub(super) fn shape(r: &Value) -> Result<AnalyticShape> {
    serde_json::from_value(r["shape"].clone())
        .map_err(|_| bad("floor analytical material or clear shape"))
}
pub(super) fn native_binding(instance: &Value, obj: &Value) -> Result<String> {
    Ok(digest(
        &serde_json::to_vec(&(instance, obj)).map_err(|_| bad("analytic native row binding"))?,
    ))
}
pub(super) fn verified_materials(
    draft: &Path,
    candidate: &Value,
    result: &Value,
    cp: &Value,
    g: &Value,
    count: u64,
) -> Result<Vec<MaterialBounds>> {
    use crate::analytic_native_runner::verify_analytic_occurrences;
    let source = read_bounded(&draft.join("document/master.checkpoint.json"), MAX_CP)?;
    let seed = read_bounded(&draft.join("geometry/master.checkpoint.json"), MAX_CP)?;
    if serde_json::from_slice::<Value>(&source).map_err(|_| bad("analytic floor checkpoint"))?
        != *cp
    {
        return Err(bad("analytic floor checkpoint changed"));
    }
    let proof = verify_analytic_occurrences(&source, &seed, candidate)?;
    if proof != result["analytic_occurrence_proof"]
        || proof["verified_world_component_count"] != count
    {
        return Err(bad("actual analytic floor occurrence proof differs"));
    }
    bind_verified_world(
        rows(
            &proof["actual_world_components"],
            "actual analytical occurrences",
        )?,
        g,
        count,
    )
}
pub(super) fn bind_verified_world(
    world: &[Value],
    g: &Value,
    count: u64,
) -> Result<Vec<MaterialBounds>> {
    let mut matches = BTreeMap::new();
    for r in world {
        let key = (
            r["instance"]
                .as_str()
                .ok_or_else(|| bad("analytic instance name"))?
                .to_owned(),
            r["definition_body"]
                .as_str()
                .ok_or_else(|| bad("analytic body name"))?
                .to_owned(),
        );
        if matches.insert(key, shape(r)?).is_some() {
            return Err(bad("duplicate analytical occurrence"));
        }
    }
    let defs = rows(&g["definitions"], "actual definitions")?;
    let objs = rows(&g["objects"], "actual objects")?;
    let mut out = Vec::new();
    for instance in rows(&g["instances"], "actual instances")? {
        if instance["owner"]["kind"] != "model" {
            continue;
        }
        let def = defs
            .iter()
            .find(|d| d["id"] == instance["definition"])
            .ok_or_else(|| bad("actual analytic floor definition absent"))?;
        for id in rows(&def["members"], "actual analytic definition members")? {
            let obj = objs
                .iter()
                .find(|o| o["id"] == *id)
                .ok_or_else(|| bad("actual analytic floor member absent"))?;
            let key = (
                instance["name"]
                    .as_str()
                    .ok_or_else(|| bad("analytic instance name"))?
                    .to_owned(),
                obj["name"]
                    .as_str()
                    .ok_or_else(|| bad("analytic member name"))?
                    .to_owned(),
            );
            let s = matches
                .remove(&key)
                .ok_or_else(|| bad("native analytic occurrence not bound"))?;
            out.push(MaterialBounds {
                instance: key.0,
                member: key.1,
                bounds: s.nominal_bounds()?,
                analytic_shape: Some(Box::new(s)),
                native_binding: Some(native_binding(instance, obj)?),
            });
        }
    }
    if !matches.is_empty() || out.len() as u64 != count {
        return Err(bad("incomplete actual analytic floor occurrence coverage"));
    }
    Ok(out)
}
