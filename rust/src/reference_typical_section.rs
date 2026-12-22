//! A source-reported structural module and typical vertical cycle plus a
//! separate schematic interlocking section. Source text arithmetic is exact;
//! diagram proportions/section placement are explicit concepts, not survey.
use crate::{
    architectural_assembly::prepare_assembly,
    public_source_acquisition::{bounded_file, prepare_acquired_ledger, MAX_JPEG},
    reference_image_roi::decoded_jpeg,
    request::strict_json_bounded,
    source_receipt::{parse_source_receipt, verify_supplied_bytes, AcquisitionReceipt},
    types::{ErrorCode, Fault, Result},
};
use regex::{Captures, Regex};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;
pub const MAX_INPUT: usize = 128 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    artifact_ledger: Value,
    source_id: String,
    policy: String,
    topology: Option<Topology>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Topology {
    expected_image_sha256: String,
    structural_axes_px: [i64; 2],
    lower_slab_start_px: i64,
    upper_slab_stop_px: i64,
    corridor_edges_px: [i64; 2],
    corridor_partition_mm: i64,
}
fn measured_mm(s: &str, unit: &str) -> Option<i64> {
    let mut it = s.split([',', '.']);
    let whole = it.next()?.parse::<i64>().ok()?;
    let frac = it.next();
    if it.next().is_some() {
        return None;
    }
    let (n, f) = if let Some(f) = frac {
        if f.is_empty() || f.len() > 6 {
            return None;
        }
        (10_i64.pow(f.len() as u32), f.parse::<i64>().ok()?)
    } else {
        (1, 0)
    };
    let factor = match unit {
        "m" => 1000,
        "cm" => 10,
        "mm" => 1,
        _ => return None,
    };
    let a = whole.checked_mul(n)?.checked_add(f)?.checked_mul(factor)?;
    (a % n == 0 && a / n > 0 && a / n <= 1_000_000).then_some(a / n)
}
fn number(c: &Captures, k: &str, u: &str) -> Result<Value> {
    let m = c.name(k).ok_or_else(|| bad("cycle number missing"))?;
    Ok(
        json!({"raw_number":m.as_str(),"unit":u,"value_mm":measured_mm(m.as_str(),u).ok_or_else(||bad("cycle dimension not exact integer mm"))?,"number_byte_span":[m.start(),m.end()]}),
    )
}
fn span(c: &Captures) -> Value {
    let m = c.get(0).unwrap();
    json!([m.start(), m.end()])
}
fn review_text(t: &str) -> Result<Value> {
    // Bounded source grammar, not a building-specific dimension table.
    // Reject ambiguity/contradiction rather than using a nearby number.
    let horiz=Regex::new(r"(?is)módulo base utilizado en su plano horizontal.{0,160}?es de\s*(?P<p>[0-9]+(?:[.,][0-9]+)?)\s*m\.\s*Esta medida corresponde a los\s*(?P<c>[0-9]+(?:[.,][0-9]+)?)\s*m del espacio interior libre de las viviendas.{0,220}?los\s*(?P<s>[0-9]+(?:[.,][0-9]+)?)\s*cm del espesor\s*utilizado para la separación entre viviendas").map_err(|_|bad("horizontal grammar"))?;
    let counts=Regex::new(r"(?is)entramado horizontal finalmente establece un total de\s*(?P<x>[0-9]{1,3})Mh en sentido longitudinal y\s*(?P<y>[0-9]{1,3})Mh en transversal").map_err(|_|bad("module counts grammar"))?;
    let vert=Regex::new(r"(?is)La medida total,\s*(?P<total>[0-9]+(?:[.,][0-9]+)?)\s*m,\s*surge de la suma de las tres alturas libres interiores de las\s*viviendas de\s*(?P<clear>[0-9]+(?:[.,][0-9]+)?)\s*m.{0,100}?más los dos espesores de forjados interiores de\s*(?P<interior>[0-9]+(?:[.,][0-9]+)?)\s*cm.{0,100}?el espesor correspondiente al forjado cortafuego de\s*(?P<fire>[0-9]+(?:[.,][0-9]+)?)\s*cm.{0,100}?colocado cada 3 plantas").map_err(|_|bad("vertical grammar"))?;
    let a: Vec<_> = horiz.captures_iter(t).collect();
    let b: Vec<_> = counts.captures_iter(t).collect();
    let c: Vec<_> = vert.captures_iter(t).collect();
    if a.len() != 1 || b.len() != 1 || c.len() != 1 {
        return Err(bad(
            "unique explicit horizontal module, counts and typical cycle statement required",
        ));
    }
    // All claims should belong to a bounded same-source technical discussion.
    let min = a[0].get(0).unwrap().start();
    let max = c[0].get(0).unwrap().end();
    if max < min || max - min > 4096 {
        return Err(bad("module and cycle claims too distant"));
    }
    let p = number(&a[0], "p", "m")?;
    let clear_w = number(&a[0], "c", "m")?;
    let sep = number(&a[0], "s", "cm")?;
    let cycle = number(&c[0], "total", "m")?;
    let clear = number(&c[0], "clear", "m")?;
    let interior = number(&c[0], "interior", "cm")?;
    let fire = number(&c[0], "fire", "cm")?;
    let mm = |o: &Value| o["value_mm"].as_i64().unwrap();
    if mm(&p) != mm(&clear_w) + mm(&sep)
        || mm(&cycle) != 3 * mm(&clear) + 2 * mm(&interior) + mm(&fire)
    {
        return Err(bad("source-reported module/cycle arithmetic inconsistent"));
    }
    let count = |key: &str| -> Result<Value> {
        let v = b[0].name(key).ok_or_else(|| bad("module count missing"))?;
        let n = v.as_str().parse::<i64>().map_err(|_| bad("module count"))?;
        if !(2..=128).contains(&n) {
            return Err(bad("module count bounds"));
        }
        Ok(json!({"value":n,"byte_span":[v.start(),v.end()]}))
    };
    let (nx, ny) = (count("x")?, count("y")?);
    Ok(
        json!({"horizontal":{"module":p,"clear_interior_width":clear_w,"separation_construction":sep,"mention_span":span(&a[0]),
        "longitudinal_count":nx,"transverse_count":ny,"count_mention_span":span(&b[0]),
        "ideal_lattice_envelope_mm":[mm(&p)*nx["value"].as_i64().unwrap(),mm(&p)*ny["value"].as_i64().unwrap()]},
        "vertical":{"typical_three_level_period":cycle,"clear_height":clear,"interior_floor_construction":interior,"fire_floor_construction":fire,"mention_span":span(&c[0]),
        "clear_height_count":3,"internal_floor_count":2,"fire_floor_count":1},
        "arithmetic_exact":true,"not_as_built_or_all_level_elevations":true,
        "floor_construction_thickness_not_single_material_thickness":true}),
    )
}
fn part(id: &str, role: &str, o: [i64; 3], s: [i64; 3]) -> Value {
    json!({"key":id,"role":role,"origin_mm":o,"shape":{"kind":"box","size_mm":s},"claims":["source-module","section-concept"],"repeats":[],"appearance_hint":"concrete"})
}
fn compile(design: &Value, t: &Topology) -> Result<(Value, Value)> {
    let horizontal = &design["horizontal"];
    let vert = &design["vertical"];
    let get = |v: &Value, k: &str| -> Result<i64> {
        v[k]["value_mm"]
            .as_i64()
            .ok_or_else(|| bad("source dimension"))
    };
    let (w, clear_w, sep) = (
        get(horizontal, "module")?,
        get(horizontal, "clear_interior_width")?,
        get(horizontal, "separation_construction")?,
    );
    let dep = horizontal["ideal_lattice_envelope_mm"][1]
        .as_i64()
        .ok_or_else(|| bad("ideal section depth"))?;
    let (cl, it, fire, cycle) = (
        get(vert, "clear_height")?,
        get(vert, "interior_floor_construction")?,
        get(vert, "fire_floor_construction")?,
        get(vert, "typical_three_level_period")?,
    );
    let [a, b] = t.structural_axes_px;
    let [c, d] = t.corridor_edges_px;
    let (lower, upper) = (t.lower_slab_start_px, t.upper_slab_stop_px);
    if !(a < lower && lower < c && c < d && d < upper && upper < b)
        || b - a < 100
        || !(20..=500).contains(&t.corridor_partition_mm)
    {
        return Err(bad(
            "ordered diagram topology locators and explicit partition concept required",
        ));
    }
    let m = |p: i64| ((p - a) * dep + (b - a) / 2) / (b - a);
    let (lower, upper, c, d) = (m(lower), m(upper), m(c), m(d));
    let k = t.corridor_partition_mm;
    if c - lower <= k || upper - d <= k || d - c < 500 {
        return Err(bad("diagram concept corridor/void bounds"));
    }
    let side = sep / 2;
    let z1 = fire + cl;
    let z2 = z1 + it + cl;
    let top = z2 + it + cl;
    if top != cycle {
        return Err(bad("typical cycle arithmetic mismatch"));
    }
    let families = vec![
        part(
            "base-fire-floor-envelope",
            "floor",
            [0, 0, 0],
            [w, dep, fire],
        ),
        part(
            "left-separation-envelope",
            "wall",
            [0, 0, fire],
            [side, dep, cycle - fire],
        ),
        part(
            "right-separation-envelope",
            "wall",
            [side + clear_w, 0, fire],
            [sep - side, dep, cycle - fire],
        ),
        part(
            "lower-partial-floor",
            "floor",
            [side, lower, z1],
            [clear_w, dep - lower, it],
        ),
        part(
            "upper-partial-floor",
            "floor",
            [side, 0, z2],
            [clear_w, upper, it],
        ),
        part(
            "corridor-left-partition-envelope",
            "wall",
            [side, c - k, z1 + it],
            [clear_w, k, cl],
        ),
        part(
            "corridor-right-partition-envelope",
            "wall",
            [side, d, z1 + it],
            [clear_w, k, cl],
        ),
    ];
    let q = json!({"schema":"tomoai.arch-assembly/2","coordinate_policy":"integer_mm_to_binary64_m","destination":"new_isolated_checkpoint",
      "claims":[{"id":"source-module","basis":"reported","reference":"byte-verified source typical design analysis","statement":"Reported design module/clear width/separation and typical 3-level floor-construction cycle; no survey or actual building dimensions."},
        {"id":"section-concept","basis":"explicit_concept_assumption","reference":"host-estimated original drawing stripe positions and explicit partition depth","statement":"Opposite interlocking voids and middle corridor based on supplied conceptual diagram ratios; envelopes are not individual material build-ups, top is next-cycle boundary, no actual instance."}],"families":families});
    let assembly = prepare_assembly(q.to_string().as_bytes())?;
    let voids = json!([
       {"id":"left-double-level-clear-zone","lo_mm":[side,0,fire],"hi_mm":[side+clear_w,lower,z2]},
       {"id":"right-double-level-clear-zone","lo_mm":[side,upper,z1+it],"hi_mm":[side+clear_w,dep,cycle]},
       {"id":"middle-street-clear-zone","lo_mm":[side,c,z1+it],"hi_mm":[side+clear_w,d,z2]}]);
    Ok((assembly, voids))
}
pub fn prepare_typical_section(bytes: &[u8], root: &Path, diagram: &Path) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_INPUT).map_err(|_| bad("typical section request"))?;
    if !v.is_object() {
        return Err(bad("named section request"));
    }
    let r: Request =
        serde_json::from_value(v).map_err(|_| bad("invalid typical section request"))?;
    if r.schema != "tomoai.typical-section-concept/1"
        || r.policy != "representative_interlocking_three_level_section_only"
        || !root.is_absolute()
        || !diagram.is_absolute()
    {
        return Err(bad("section scope and local roots required"));
    }
    let l = prepare_acquired_ledger(r.artifact_ledger.to_string().as_bytes(), root)?;
    let raw = l["ledger_input_json"]
        .as_str()
        .ok_or_else(|| bad("raw ledger absent"))?;
    let v: Value = serde_json::from_str(raw).map_err(|_| bad("ledger decode"))?;
    let mut matched = None;
    for s in v["sources"].as_array().ok_or_else(|| bad("sources"))? {
        let rcp = parse_source_receipt(s["receipt_json"].as_str().ok_or_else(|| bad("receipt"))?)?;
        if rcp.source_id == r.source_id {
            matched = Some((s, rcp));
        }
    }
    let (s, rcp) = matched.ok_or_else(|| bad("selected section source absent"))?;
    let design = review_text(s["text"].as_str().ok_or_else(|| bad("source text"))?)?;
    let mut report = json!({"schema":"tomoai.typical-section-concept-review/1","state":"source_design_cycle_verified_lexically",
        "source_id":rcp.source_id,"source_receipt":rcp.acquisition,"source_epoch":s["epoch"],"source_datum":s["datum"],"source_design":design,
        "root_original_and_derived_verified":true,"actual_building_level_positions_verified":false,
        "actual_geometry_generated":false,"execution_authorized":false,"actual_model_calls":0,"actual_network_calls":0});
    let Some(t) = r.topology else {
        return Ok(report);
    };
    let p = String::from_utf8(bounded_file(
        &diagram.join("source-receipt.json"),
        256 * 1024,
    )?)
    .map_err(|_| bad("diagram receipt"))?;
    let dr = parse_source_receipt(&p)?;
    let raw = bounded_file(&diagram.join("source.bin"), MAX_JPEG)?;
    verify_supplied_bytes(&dr, Some(&raw))?;
    if !matches!(&dr.acquisition,AcquisitionReceipt::Bytes{media_type,sha256,..} if media_type=="image/jpeg"&&sha256==&t.expected_image_sha256)
    {
        return Err(bad("diagram image SHA mismatch"));
    }
    let (w, h, _) = decoded_jpeg(&raw)?;
    if t.structural_axes_px[0] < 0 || t.structural_axes_px[1] >= w as i64 {
        return Err(bad("diagram axes outside image"));
    }
    let (assembly, voids) = compile(&design, &t)?;
    report["state"] = json!("representative_section_concept_prepared");
    report["topology_diagram"] = json!({"source_id":dr.source_id,"source_sha256":t.expected_image_sha256,"dimensions_px":[w,h],
        "assumed_structural_axes_px":t.structural_axes_px,"estimated_lower_slab_start_px":t.lower_slab_start_px,
        "estimated_upper_slab_stop_px":t.upper_slab_stop_px,"estimated_corridor_edges_px":t.corridor_edges_px,
        "diagram_ratio_not_metric_calibration":true,"topology_host_interpreted_not_machine_authenticated":true});
    report["assembly"] = assembly;
    report["protected_voids"] = voids;
    Ok(report)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_cycle_and_horizontal_module_arithmetic_no_building_constants() {
        let t="El módulo base utilizado en su plano horizontal es de 3,60 m. Esta medida corresponde a los 3,20 m del espacio interior libre de las viviendas, al que se añade también los 40 cm del espesor utilizado para la separación entre viviendas. El entramado horizontal finalmente establece un total de 20Mh en sentido longitudinal y 4Mh en transversal. La medida total, 7,40 m, surge de la suma de las tres alturas libres interiores de las viviendas de 2,10 m más los dos espesores de forjados interiores de 30 cm y el espesor correspondiente al forjado cortafuego de 50 cm colocado cada 3 plantas.";
        let d = review_text(t).unwrap();
        assert_eq!(
            d["vertical"]["typical_three_level_period"]["value_mm"],
            7400
        );
        assert_eq!(
            d["horizontal"]["ideal_lattice_envelope_mm"],
            json!([72000, 14400])
        );
        assert!(review_text(&t.replace("7,40", "7,50")).is_err());
        let t = Topology {
            expected_image_sha256: "x".into(),
            structural_axes_px: [100, 500],
            lower_slab_start_px: 160,
            upper_slab_stop_px: 450,
            corridor_edges_px: [260, 340],
            corridor_partition_mm: 100,
        };
        let (a, v) = compile(&d, &t).unwrap();
        assert_eq!(a["component_count"], 7);
        assert_eq!(v.as_array().unwrap().len(), 3);
    }
}
