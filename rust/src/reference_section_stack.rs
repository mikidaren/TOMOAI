//! Explicit temporal/ordinal conceptual mapping of reported typical sections
//! into an isolated frame with an unknown service band. Do not infer actual
//! floor Z or install unverified apartment instances.
use crate::types::{ErrorCode, Fault, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SectionStack {
    pub policy: String,
    pub period_mm: i64,
    pub clear_mm: i64,
    pub internal_mm: i64,
    pub fire_mm: i64,
    pub ideal_length_mm: i64,
    pub ideal_depth_mm: i64,
    pub lower_slab_start_mm: i64,
    pub upper_slab_stop_mm: i64,
    pub corridor_edges_mm: [i64; 2],
    pub corridor_partition_mm: i64,
    pub lower_cycles: u32,
    pub upper_cycles: u32,
}
fn family(key: String, role: &str, o: [i64; 3], s: [i64; 3], refs: &[String]) -> Value {
    json!({"key":key,"role":role,"origin_mm":o,"shape":{"kind":"box","size_mm":s},"claims":refs,"repeats":[],"appearance_hint":"concrete"})
}
pub(crate) fn compile(
    g: &SectionStack,
    origin: [i64; 3],
    length: i64,
    depth: i64,
    front_inset: i64,
    end_inset: i64,
    platform_top: i64,
    roof_underside: i64,
    refs: &[String],
) -> Result<(Vec<Value>, Vec<Value>, Value)> {
    let [x, y, _] = origin;
    if g.policy != "typical_three_level_axis_spine_concept_unknown_service_band"
        || [
            g.period_mm,
            g.clear_mm,
            g.internal_mm,
            g.fire_mm,
            g.ideal_length_mm,
            g.ideal_depth_mm,
            g.corridor_partition_mm,
        ]
        .iter()
        .any(|n| !(1..=1_000_000).contains(n))
        || g.period_mm != 3 * g.clear_mm + 2 * g.internal_mm + g.fire_mm
        || g.lower_cycles == 0
        || g.upper_cycles == 0
        || g.lower_cycles + g.upper_cycles > 12
        || g.ideal_length_mm > length - end_inset
        || g.ideal_depth_mm > depth - front_inset
        || !(0 < g.lower_slab_start_mm
            && g.lower_slab_start_mm < g.corridor_edges_mm[0] - g.corridor_partition_mm
            && g.corridor_edges_mm[0] < g.corridor_edges_mm[1]
            && g.corridor_edges_mm[1] + g.corridor_partition_mm < g.upper_slab_stop_mm
            && g.upper_slab_stop_mm < g.ideal_depth_mm)
    {
        return Err(bad("invalid explicitly conceptual section stack bounds"));
    }
    let lo_end = platform_top + i64::from(g.lower_cycles) * g.period_mm;
    let hi_start = roof_underside - i64::from(g.upper_cycles) * g.period_mm;
    if lo_end >= hi_start {
        return Err(bad(
            "typical cycles cannot fit leaving unknown service band",
        ));
    }
    // Explicit centered concept spine within clear interior envelope: not
    // a survey or a portal-axis alignment, not scaled to outer dimensions.
    let x0 = x + (length - end_inset - g.ideal_length_mm) / 2;
    let y0 = y + front_inset + (depth - front_inset - g.ideal_depth_mm) / 2;
    let c = g.corridor_edges_mm;
    let mut shapes = Vec::new();
    let mut voids = Vec::new();
    let mut bands = Vec::new();
    let origins = (0..g.lower_cycles)
        .map(|i| platform_top + i64::from(i) * g.period_mm)
        .chain((0..g.upper_cycles).map(|i| hi_start + i64::from(i) * g.period_mm))
        .collect::<Vec<_>>();
    for (i, z) in origins.into_iter().enumerate() {
        let u = z + g.fire_mm + g.clear_mm;
        let v = u + g.internal_mm + g.clear_mm;
        let top = z + g.period_mm;
        for (suffix, role, org, siz) in [
            (
                "fire-envelope",
                "floor",
                [x0, y0, z],
                [g.ideal_length_mm, g.ideal_depth_mm, g.fire_mm],
            ),
            (
                "lower-partial",
                "floor",
                [x0, y0 + g.lower_slab_start_mm, u],
                [
                    g.ideal_length_mm,
                    g.ideal_depth_mm - g.lower_slab_start_mm,
                    g.internal_mm,
                ],
            ),
            (
                "upper-partial",
                "floor",
                [x0, y0, v],
                [g.ideal_length_mm, g.upper_slab_stop_mm, g.internal_mm],
            ),
            (
                "street-left",
                "wall",
                [x0, y0 + c[0] - g.corridor_partition_mm, u + g.internal_mm],
                [g.ideal_length_mm, g.corridor_partition_mm, g.clear_mm],
            ),
            (
                "street-right",
                "wall",
                [x0, y0 + c[1], u + g.internal_mm],
                [g.ideal_length_mm, g.corridor_partition_mm, g.clear_mm],
            ),
        ] {
            shapes.push(family(
                format!("section-cycle-{i:02}-{suffix}"),
                role,
                org,
                siz,
                refs,
            ));
        }
        let to_m = |p: [i64; 3]| p.map(|n| n as f64 / 1000.);
        for (suffix, lo, hi) in [
            (
                "left-double-height",
                [x0, y0, z + g.fire_mm],
                [x0 + g.ideal_length_mm, y0 + g.lower_slab_start_mm, v],
            ),
            (
                "right-double-height",
                [x0, y0 + g.upper_slab_stop_mm, u + g.internal_mm],
                [x0 + g.ideal_length_mm, y0 + g.ideal_depth_mm, top],
            ),
            (
                "continuous-street",
                [x0, y0 + c[0], u + g.internal_mm],
                [x0 + g.ideal_length_mm, y0 + c[1], v],
            ),
        ] {
            voids.push(json!({"id":format!("section-cycle-{i:02}-{suffix}"),"min_m":to_m(lo),"max_m":to_m(hi)}));
        }
        bands.push(json!({"cycle":i,"start_mm":z,"end_mm":top,"concept_street_clear_z_mm":[u+g.internal_mm,v]}));
    }
    Ok((
        shapes,
        voids,
        json!({"policy":g.policy,"typical_cycle_bands":bands,"unknown_service_range_mm":[lo_end,hi_start],
       "unknown_service_geometry_not_inferred":true,"spine_origin_xy_mm":[x0,y0],"spine_length_depth_mm":[g.ideal_length_mm,g.ideal_depth_mm],
       "no_transverse_unit_walls_or_stair_identity_inferred":true,"actual_floor_number_mapping_unverified":true,
       "no_portal_axis_phase_certified":true,"full_building_structure_not_reconstructed":true}),
    ))
}
