//! A source-reported rectangular glazing type, then a distinct reversible
//! conceptual loggia specimen. Source dimensions apply only to the glazing,
//! never to an entire facade or its unverified opening or construction.
use crate::{
    architectural_assembly::prepare_assembly,
    public_source_acquisition::prepare_acquired_ledger,
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};
pub const MAX_INPUT: usize = 256 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Assumptions {
    frame_width_mm: i64,
    frame_depth_mm: i64,
    pane_thickness_mm: i64,
    balcony_depth_mm: i64,
    slab_thickness_mm: i64,
    side_partition_thickness_mm: i64,
    front_parapet_depth_mm: i64,
    front_parapet_height_mm: i64,
    #[serde(default)]
    detailed_grid: Option<Detail>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Detail {
    glazing_columns: u8,
    glazing_rows: u8,
    mullion_width_mm: i64,
    parapet_columns: u8,
    parapet_rows: u8,
    parapet_web_mm: i64,
    side_appearance_hint: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    artifact_ledger: Value,
    glazing_source_id: String,
    policy: String,
    assumptions: Option<Assumptions>,
}
fn span(v: &Value, k: &str) -> Option<[u64; 2]> {
    serde_json::from_value(v[k].clone()).ok()
}
fn pair_key(w: &Value, h: &Value) -> Option<(i64, i64)> {
    if w["source_id"] != h["source_id"]
        || w["source_sha256"] != h["source_sha256"]
        || w["subject"] != h["subject"]
        || w["epoch"] != h["epoch"]
        || w["datum"] != h["datum"]
        || w["role"] != "glazing_width"
        || h["role"] != "glazing_height"
        || w["normalized_unit"] != "mm"
        || h["normalized_unit"] != "mm"
    {
        return None;
    }
    let a = span(w, "mention_byte_span")?;
    let b = span(h, "mention_byte_span")?;
    let n = span(w, "number_byte_span")?;
    let m = span(h, "number_byte_span")?;
    if a[0] != b[0]
        || a[0] > n[0]
        || n[1] > a[1]
        || n[1] > m[0]
        || m[1] > b[1]
        || b[1] < a[1]
        || b[1] - b[0] > 256
    {
        return None;
    }
    let w = w["normalized_value"].as_i64()?;
    let h = h["normalized_value"].as_i64()?;
    ((200..=20_000).contains(&w) && (200..=20_000).contains(&h)).then_some((w, h))
}
pub(crate) fn review_pairs(ledger: &Value, source: &str) -> Result<Value> {
    let rows = ledger["observations"]
        .as_array()
        .ok_or_else(|| bad("numeric ledger observations"))?;
    let widths: Vec<_> = rows
        .iter()
        .filter(|o| o["source_id"] == source && o["role"] == "glazing_width")
        .collect();
    let heights: Vec<_> = rows
        .iter()
        .filter(|o| o["source_id"] == source && o["role"] == "glazing_height")
        .collect();
    let mut groups: BTreeMap<(i64, i64), Vec<Value>> = BTreeMap::new();
    let mut paired_width = std::collections::BTreeSet::new();
    let mut paired_height = std::collections::BTreeSet::new();
    for w in &widths {
        for h in &heights {
            if let Some(key) = pair_key(w, h) {
                groups
                    .entry(key)
                    .or_default()
                    .push(json!({"width":w,"height":h}));
                paired_width.insert(span(w, "number_byte_span").unwrap());
                paired_height.insert(span(h, "number_byte_span").unwrap());
            }
        }
    }
    let incomplete = widths.len() != paired_width.len() || heights.len() != paired_height.len();
    let options=groups.into_iter().map(|((w,h),claims)|json!({"width_mm":w,"height_mm":h,"source_occurrences":claims,"semantic_role":"reported_glazing_extent","independent_source_count":1})).collect::<Vec<_>>();
    let state = if options.is_empty() {
        "needs_paired_evidence"
    } else if incomplete || options.len() != 1 {
        "needs_source_pair_choice"
    } else {
        "unique_reported_type_size"
    };
    Ok(
        json!({"state":state,"source_id":source,"options":options,"incomplete_mention_pairs":incomplete,
        "not_instance_or_aperture_identity":true,"not_independent_measurements":true,"survey_verified":false}),
    )
}
fn part(id: &str, role: &str, o: [i64; 3], size: [i64; 3], palette: &str) -> Value {
    json!({"key":id,"role":role,"origin_mm":o,"shape":{"kind":"box","size_mm":size},
          "claims":["reported-glazing","concept-detail"],"repeats":[],"appearance_hint":palette})
}
/// The sole source-controlled physical extents here are W/H of the pane.
/// Every other dimension is a declared concept, not a default hidden by AI.
fn specimen(w: i64, h: i64, a: &Assumptions) -> Result<(Value, Value)> {
    let (f, d, t, l, s, b, p, ph) = (
        a.frame_width_mm,
        a.frame_depth_mm,
        a.pane_thickness_mm,
        a.balcony_depth_mm,
        a.slab_thickness_mm,
        a.side_partition_thickness_mm,
        a.front_parapet_depth_mm,
        a.front_parapet_height_mm,
    );
    if !(10..=500).contains(&f)
        || !(10..=1000).contains(&d)
        || !(1..=d).contains(&t)
        || !(400..=10_000).contains(&l)
        || !(20..=1000).contains(&s)
        || !(20..=1000).contains(&b)
        || !(10..=1000).contains(&p)
        || p >= l - 200
        || !(100..=h).contains(&ph)
        || ph >= h
        || f >= w / 2
        || f >= h / 2
    {
        return Err(bad(
            "explicit concept size outside supported loggia family bounds",
        ));
    }
    let x = b + f;
    let z = s + f;
    let outer_w = w + 2 * f + 2 * b;
    let frame_h = h + 2 * f;
    let outer_depth = l + d;
    let mut families = vec![
        part(
            "balcony-floor",
            "floor",
            [0, 0, 0],
            [outer_w, outer_depth, s],
            "concrete",
        ),
        part(
            "balcony-ceiling",
            "floor",
            [0, 0, s + frame_h],
            [outer_w, outer_depth, s],
            "concrete",
        ),
        part(
            "side-left",
            "wall",
            [0, 0, s],
            [b, outer_depth, frame_h],
            "concrete",
        ),
        part(
            "side-right",
            "wall",
            [outer_w - b, 0, s],
            [b, outer_depth, frame_h],
            "concrete",
        ),
        part(
            "front-parapet",
            "balcony_rail",
            [b, 0, s],
            [w + 2 * f, p, ph],
            "concrete",
        ),
        part(
            "frame-left",
            "facade_frame",
            [b, l, s],
            [f, d, frame_h],
            "neutral",
        ),
        part(
            "frame-right",
            "facade_frame",
            [x + w, l, s],
            [f, d, frame_h],
            "neutral",
        ),
        part(
            "frame-sill",
            "facade_frame",
            [x, l, s],
            [w, d, f],
            "neutral",
        ),
        part(
            "frame-head",
            "facade_frame",
            [x, l, z + h],
            [w, d, f],
            "neutral",
        ),
        part(
            "glazing-pane",
            "glazing",
            [x, l + (d - t) / 2, z],
            [w, t, h],
            "recessed_glazing",
        ),
    ];
    if let Some(g) = &a.detailed_grid {
        if !(2..=4).contains(&g.glazing_columns)
            || !(2..=4).contains(&g.glazing_rows)
            || !(10..=250).contains(&g.mullion_width_mm)
            || !(2..=10).contains(&g.parapet_columns)
            || !(1..=4).contains(&g.parapet_rows)
            || !(10..=150).contains(&g.parapet_web_mm)
            || !matches!(
                g.side_appearance_hint.as_str(),
                "red" | "blue" | "green" | "yellow" | "neutral" | "concrete"
            )
        {
            return Err(bad("explicit concept detail grid bounds"));
        }
        families.retain(|f| f["key"] != "front-parapet" && f["key"] != "glazing-pane");
        // The colour is only an explicit proposed appearance, not recovered
        // material or a photographic texture.
        for f in &mut families {
            if f["key"] == "side-left" {
                f["appearance_hint"] = json!(g.side_appearance_hint);
            }
        }
        let axes = |length: i64,
                    n: u8,
                    bar: i64,
                    border: bool|
         -> Result<(Vec<(i64, i64)>, Vec<(i64, i64)>)> {
            let n = i64::from(n);
            let bars = if border { n + 1 } else { n - 1 };
            let clear = length - bars * bar;
            if clear < n * 20 {
                return Err(bad("concept grid leaves insufficient clear span"));
            }
            let mut cells = Vec::new();
            let mut webs = Vec::new();
            let mut pos = 0;
            if border {
                webs.push((pos, bar));
                pos += bar;
            }
            for i in 0..n {
                let cell = clear / n + if i < clear % n { 1 } else { 0 };
                cells.push((pos, cell));
                pos += cell;
                if i < n - 1 || border {
                    webs.push((pos, bar));
                    pos += bar;
                }
            }
            if pos != length {
                return Err(bad("concept grid partition not exact"));
            }
            Ok((cells, webs))
        };
        let (xs, xweb) = axes(w, g.glazing_columns, g.mullion_width_mm, false)?;
        let (zs, zweb) = axes(h, g.glazing_rows, g.mullion_width_mm, false)?;
        for (i, (ox, ww)) in xweb.iter().enumerate() {
            families.push(part(
                &format!("glass-vmullion-{i:02}"),
                "facade_frame",
                [x + ox, l, z],
                [*ww, d, h],
                "neutral",
            ));
        }
        for (i, (ox, ww)) in xs.iter().enumerate() {
            for (j, (oz, hh)) in zweb.iter().enumerate() {
                families.push(part(
                    &format!("glass-hmullion-{i:02}-{j:02}"),
                    "facade_frame",
                    [x + ox, l, z + oz],
                    [*ww, d, *hh],
                    "neutral",
                ));
            }
            for (j, (oz, hh)) in zs.iter().enumerate() {
                families.push(part(
                    &format!("glass-pane-{i:02}-{j:02}"),
                    "glazing",
                    [x + ox, l + (d - t) / 2, z + oz],
                    [*ww, t, *hh],
                    "recessed_glazing",
                ));
            }
        }
        let (_pxs, pxweb) = axes(w + 2 * f, g.parapet_columns, g.parapet_web_mm, true)?;
        let (pzs, pzweb) = axes(ph, g.parapet_rows, g.parapet_web_mm, true)?;
        for (j, (oz, hh)) in pzweb.iter().enumerate() {
            families.push(part(
                &format!("parapet-hweb-{j:02}"),
                "balcony_rail",
                [b, 0, s + oz],
                [w + 2 * f, p, *hh],
                "concrete",
            ));
        }
        for (i, (ox, ww)) in pxweb.iter().enumerate() {
            for (j, (oz, hh)) in pzs.iter().enumerate() {
                families.push(part(
                    &format!("parapet-vweb-{i:02}-{j:02}"),
                    "balcony_rail",
                    [b + ox, 0, s + oz],
                    [*ww, p, *hh],
                    "concrete",
                ));
            }
        }
    }
    let request = json!({"schema":"tomoai.arch-assembly/2","coordinate_policy":"integer_mm_to_binary64_m","destination":"new_isolated_checkpoint",
       "claims":[{"id":"reported-glazing","basis":"reported","reference":"rechecked paired numeric glazing role source","statement":"Source describes glazing extent, not its actual construction, location, opening or other parts."},
       {"id":"concept-detail","basis":"explicit_concept_assumption","reference":"explicit caller concept detail dimensions","statement":"All thickness, loggia depth, wall/frame/parapet type and placement are conceptual. No building, historical instance, safety or visual match certified."}],"families":families});
    let assembly = prepare_assembly(request.to_string().as_bytes())?;
    let cavity = json!({"lo_mm":[b,p,s],"hi_mm":[outer_w-b,l,s+frame_h]});
    Ok((assembly, cavity))
}
pub fn prepare_glazing_loggia_family(bytes: &[u8], source_root: &Path) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_INPUT).map_err(|_| bad("strict loggia request"))?;
    if !v.is_object() {
        return Err(bad("named loggia request"));
    }
    let r: Request =
        serde_json::from_value(v).map_err(|_| bad("invalid glazing loggia request"))?;
    if r.schema != "tomoai.source-glazing-loggia-family/1"
        || r.policy != "representative_loggia_concept_only"
        || !source_root.is_absolute()
        || r.glazing_source_id.is_empty()
    {
        return Err(bad(
            "explicit representative concept policy and source required",
        ));
    }
    let ledger = prepare_acquired_ledger(r.artifact_ledger.to_string().as_bytes(), source_root)?;
    let pair = review_pairs(&ledger["ledger_report"], &r.glazing_source_id)?;
    let mut report = json!({"schema":"tomoai.source-glazing-loggia-review/1","ledger_sha256":ledger["ledger_input_sha256"],
        "report_size_candidates":pair,"state":pair["state"],"source_original_and_derived_byte_identity_verified":true,
        "actual_geometry_generated":false,"execution_authorized":false,"no_instance_binding":true,
        "not_building_reconstruction":true,"actual_model_calls":0,"actual_network_calls":0});
    if pair["state"] != "unique_reported_type_size" {
        return Ok(report);
    }
    let Some(a) = r.assumptions else {
        report["state"] = json!("needs_explicit_construction_assumptions");
        return Ok(report);
    };
    let w = pair["options"][0]["width_mm"]
        .as_i64()
        .ok_or_else(|| bad("glazing width"))?;
    let h = pair["options"][0]["height_mm"]
        .as_i64()
        .ok_or_else(|| bad("glazing height"))?;
    let (assembly, cavity) = specimen(w, h, &a)?;
    report["state"] = json!("representative_concept_family_prepared");
    report["reported_glazing_extent_mm"] = json!([w, h]);
    report["explicit_concept_assumptions"] = json!(a);
    report["protected_loggia_cavity"] = cavity;
    report["assembly"] = assembly;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference_numeric_ledger::review_numeric_ledger;
    use sha2::{Digest, Sha256};
    fn ledger(text: &str) -> Value {
        let sha = Sha256::digest(text.as_bytes())
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect::<String>();
        let p = json!({"schema":"tomoai.source-receipt/1","sourceId":"other-building","publisher":"Fixture","title":"Fixture geometry description","source":{"kind":"host_local_ref","reference":"other-building"},"acquisition":{"kind":"bytes","acquiredUtc":"2026-12-22","mediaType":"text/plain","bytes":text.len(),"sha256":sha,"retention":"available_for_local_recheck"},"rights":{"kind":"unknown"},"claims":[]});
        json!({"schema":"tomoai.reference-numeric-ledger/1","subject":"Other building","sources":[{"receipt_json":p.to_string(),"text":text,"subject":"Other building","epoch":"reported","datum":"nominal","decimal_style":"dot"}]})
    }
    #[test]
    fn source_pair_no_height_substitution_or_conflict() {
        for (t, w, h) in [
            ("The glazing is 2.4 m wide and 3.6 m high.", 2400, 3600),
            ("玻璃宽2.1米、高3.2米。", 2100, 3200),
            (
                "Un vitrage de 2.8 m. de largeur et 3.4 m. de hauteur.",
                2800,
                3400,
            ),
        ] {
            let l = review_numeric_ledger(ledger(t).to_string().as_bytes()).unwrap();
            let p = review_pairs(&l, "other-building").unwrap();
            assert_eq!(p["state"], "unique_reported_type_size", "{t}: {p}");
            assert_eq!(p["options"][0]["width_mm"], w);
            assert_eq!(p["options"][0]["height_mm"], h);
        }
        let l = review_numeric_ledger(
            ledger("The glazing is 2.4 m wide. Another room is 3.6 m high.")
                .to_string()
                .as_bytes(),
        )
        .unwrap();
        assert_eq!(
            review_pairs(&l, "other-building").unwrap()["state"],
            "needs_paired_evidence"
        );
        let l=review_numeric_ledger(ledger("The glazing is 2.4 m wide and 3.6 m high. The glazing is 3.0 m wide and 4.0 m high.").to_string().as_bytes()).unwrap();
        assert_eq!(
            review_pairs(&l, "other-building").unwrap()["state"],
            "needs_source_pair_choice"
        );
    }
    #[test]
    fn representative_concept_has_ten_distinct_parts_and_explicit_recess() {
        let a = Assumptions {
            frame_width_mm: 70,
            frame_depth_mm: 100,
            pane_thickness_mm: 25,
            balcony_depth_mm: 1200,
            slab_thickness_mm: 150,
            side_partition_thickness_mm: 200,
            front_parapet_depth_mm: 150,
            front_parapet_height_mm: 850,
            detailed_grid: None,
        };
        let (plan, cavity) = specimen(2400, 3600, &a).unwrap();
        assert_eq!(plan["component_count"], 10);
        assert_eq!(plan["execution_authorized"], false);
        assert_eq!(cavity["lo_mm"], json!([200, 150, 150]));
        assert_eq!(cavity["hi_mm"], json!([2740, 1200, 3890]));
        let mut extended = a.clone();
        extended.detailed_grid = Some(Detail {
            glazing_columns: 2,
            glazing_rows: 2,
            mullion_width_mm: 50,
            parapet_columns: 8,
            parapet_rows: 3,
            parapet_web_mm: 30,
            side_appearance_hint: "green".into(),
        });
        let (d, c) = specimen(2400, 3600, &extended).unwrap();
        assert_eq!(d["component_count"], 46);
        assert_eq!(c, cavity);

        let mut invalid = a;
        invalid.front_parapet_depth_mm = 1200;
        assert!(specimen(2400, 3600, &invalid).is_err());
    }
}
