//! A local, source-pinned review of one cardinal wall band interrupted by a
//! jamb gap. This is a 2D witness, never wall or opening authoring.
use crate::{
    cad_reviewed_evidence::{BoundAttributedReview, ReviewedSourceLink},
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap as LinkMap, BTreeSet};
#[path = "cad_wall_search.rs"]
mod search;
pub(crate) use search::search;
pub(crate) use search::windows;
pub use search::{WallSearchReport, WindowSearchReport};

pub type WallFragmentKey = [usize; 2]; // [source ordinal, segment]
type Point = [i64; 2];
type Range = [i64; 2];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallBandPick {
    pub bundle_sha256: String,
    /// Two sides of each band, on either side of the gap. Both orders are allowed.
    pub bands: [[WallFragmentKey; 2]; 2],
    pub jambs: [WallFragmentKey; 2],
    pub door_arc: WallFragmentKey,
}
#[derive(Debug, Serialize)]
pub struct WallBandWitness {
    schema: &'static str,
    pub(crate) source_sha256: String,
    pub(crate) bundle_sha256: String,
    along_axis: &'static str,
    chart_elevation_mm: i64,
    support_offsets_mm: Range,
    pub(crate) centerline_segments_mm: [[Point; 2]; 2],
    pub(crate) thickness_mm: i64,
    pub(crate) jamb_stations_mm: Range,
    pub(crate) gap_width_mm: i64,
    hinge_mm: Point,
    swing_closed_end_mm: Point,
    swing_open_end_mm: Point,
    source_curves: Vec<ReviewedSourceLink>,
    omitted_source_records: usize,
    omitted_session_segments: usize,
    wall_height_mm: Option<i64>,
    opening_head_mm: Option<i64>,
    project_write_authorized: bool,
    review_candidate_only: bool,
    three_dimensional_model: bool,
}

fn bad(s: &'static str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn refuse(s: &'static str) -> Fault {
    Fault::new(ErrorCode::Unsupported, s)
}
fn mm(v: &Value) -> Result<i64> {
    let m = v
        .as_f64()
        .ok_or_else(|| bad("invalid reviewed native coordinate"))?;
    let n = (m * 1000.).round();
    if !m.is_finite() || n.abs() > 1_000_000. || n * 0.001 != m {
        return Err(refuse(
            "review requires an exactly reversible whole-mm chart coordinate",
        ));
    }
    Ok(n as i64)
}
fn xyz(v: &Value) -> Result<[i64; 3]> {
    let q = v
        .as_array()
        .filter(|a| a.len() == 3)
        .ok_or_else(|| bad("invalid reviewed vector"))?;
    Ok([mm(&q[0])?, mm(&q[1])?, mm(&q[2])?])
}
fn line(v: &Value) -> Result<[[i64; 3]; 2]> {
    if v["kind"] != "line" {
        return Err(refuse("select exact straight side and jamb curves"));
    }
    Ok([xyz(&v["start"])?, xyz(&v["end"])?])
}
fn sorted(a: i64, b: i64) -> Range {
    [a.min(b), a.max(b)]
}

type LinkIndex<'a> = LinkMap<WallFragmentKey, (&'a ReviewedSourceLink, &'a Value)>;
fn read_cold(review: &BoundAttributedReview) -> Result<Value> {
    crate::request::strict_json_bounded(review.checkpoint.as_bytes(), 8 * 1024 * 1024)
        .map_err(|_| bad("reviewed cold checkpoint unavailable"))
}
fn index_links<'a>(review: &'a BoundAttributedReview, cold: &'a Value) -> Result<LinkIndex<'a>> {
    let snapshots = cold["snapshots"]
        .as_array()
        .ok_or_else(|| bad("review has no cold snapshots"))?;
    let mut by_entity = LinkMap::new();
    for s in snapshots {
        let id = s["id"]
            .as_str()
            .ok_or_else(|| bad("reviewed cold entity identity missing"))?;
        if by_entity.insert(id, s).is_some() {
            return Err(bad("duplicate cold entity identity"));
        }
    }
    let mut out = LinkMap::new();
    for link in &review.binding.admitted {
        let snapshot = *by_entity
            .get(link.entity_id.as_str())
            .ok_or_else(|| bad("admitted fragment missing from cold archive"))?;
        if out
            .insert([link.source_record, link.segment], (link, snapshot))
            .is_some()
        {
            return Err(bad("duplicate admitted wall fragment identity"));
        }
    }
    Ok(out)
}
pub(crate) fn derive(
    review: &BoundAttributedReview,
    pick: &WallBandPick,
) -> Result<WallBandWitness> {
    let cold = read_cold(review)?;
    let index = index_links(review, &cold)?;
    derive_indexed(review, pick, &index)
}
fn derive_indexed(
    review: &BoundAttributedReview,
    pick: &WallBandPick,
    links: &LinkIndex<'_>,
) -> Result<WallBandWitness> {
    let b = &review.binding;
    if pick.bundle_sha256 != b.bundle_sha256 {
        return Err(Fault::new(
            ErrorCode::Stale,
            "picked curves belong to a different reviewed CAD bundle",
        ));
    }
    if review.source_insunits != Some(4) || review.metres_per_source_unit != 0.001 {
        return Err(refuse(
            "first wall review profile requires a declared mm drawing",
        ));
    }
    let keys = pick
        .bands
        .into_iter()
        .flatten()
        .chain(pick.jambs)
        .chain([pick.door_arc]);
    let mut seen = BTreeSet::new();
    let mut sources = Vec::with_capacity(7);
    let mut selected = Vec::with_capacity(7);
    for k in keys {
        if k[0] == 0 || !seen.insert(k) {
            return Err(bad("wall fragment selectors must be distinct and admitted"));
        }
        let &(link, snapshot) = links
            .get(&k)
            .ok_or_else(|| bad("wall fragment selector was not admitted by this review"))?;
        sources.push(link.clone());
        selected.push(snapshot);
    }
    let a = line(selected[0])?;
    let (u, v) = match (a[0][0] != a[1][0], a[0][1] != a[1][1]) {
        (true, false) => (0, 1),
        (false, true) => (1, 0),
        _ => return Err(refuse("nondegenerate cardinal wall sides required")),
    };
    let z = a[0][2];
    let off = |ends: [[i64; 3]; 2]| -> Result<(Range, i64)> {
        let [p, q] = ends;
        if p[2] != z || q[2] != z || p[v] != q[v] || p[u] == q[u] {
            return Err(refuse("wall side is not coplanar, cardinal and parallel"));
        }
        Ok((sorted(p[u], q[u]), p[v]))
    };
    let [l0, l1, l2, l3] = [
        off(a)?,
        off(line(selected[1])?)?,
        off(line(selected[2])?)?,
        off(line(selected[3])?)?,
    ];
    let offsets = sorted(l0.1, l1.1);
    let thickness = offsets[1] - offsets[0];
    let center_twice = offsets[0] + offsets[1];
    if l0.0 != l1.0
        || l2.0 != l3.0
        || sorted(l2.1, l3.1) != offsets
        || !(20..=1000).contains(&thickness)
        || center_twice % 2 != 0
    {
        return Err(refuse(
            "opposite wall faces do not certify equal contiguous bands and a whole-mm centerline",
        ));
    }
    let mut stations = [l0.0, l2.0];
    stations.sort_unstable();
    let gap = [stations[0][1], stations[1][0]];
    if gap[1] <= gap[0] {
        return Err(refuse("selected wall bands overlap or have no jamb gap"));
    }
    let jamb = |s: &Value| -> Result<i64> {
        let [p, q] = line(s)?;
        if p[2] != z || q[2] != z || p[u] != q[u] || sorted(p[v], q[v]) != offsets {
            return Err(refuse(
                "jamb does not exactly span the two supports in the wall plane",
            ));
        }
        Ok(p[u])
    };
    if sorted(jamb(selected[4])?, jamb(selected[5])?) != gap {
        return Err(refuse(
            "jamb endpoints do not certify the selected gap stations",
        ));
    }
    let arc = selected[6];
    if arc["kind"] != "arc"
        || sources[6].occurrence_path.is_empty()
        || arc["angles"] != serde_json::json!([0., std::f64::consts::FRAC_PI_2])
    {
        return Err(refuse(
            "select one admitted block-occurrence cardinal quarter-turn arc",
        ));
    }
    let radius = mm(&arc["radius"])?;
    if radius != gap[1] - gap[0] {
        return Err(refuse(
            "door arc radius does not equal independently verified jamb gap",
        ));
    }
    let f = arc["frame"]
        .as_array()
        .filter(|a| a.len() == 4)
        .ok_or_else(|| bad("missing native arc frame"))?;
    let [o, x, y, n] = [xyz(&f[0])?, xyz(&f[1])?, xyz(&f[2])?, xyz(&f[3])?];
    if o[2] != z
        || x[2] != 0
        || y[2] != 0
        || n[0] != 0
        || n[1] != 0
        || x[u].abs() + x[v].abs() != 1000
        || y[u].abs() + y[v].abs() != 1000
        || (x[u] != 0 && x[v] != 0)
        || (y[u] != 0 && y[v] != 0)
        || x[0] * y[1] - x[1] * y[0] != n[2] * 1000
        || n[2].abs() != 1000
    {
        return Err(refuse(
            "door arc requires an oriented cardinal frame in the source wall plane",
        ));
    }
    let (closed, open) = if x[u] != 0 { (x, y) } else { (y, x) };
    let [c0, c1] = [o[u], o[u] + closed[u] / 1000 * radius];
    if sorted(c0, c1) != gap || !offsets.contains(&o[v]) {
        return Err(refuse(
            "door arc hinge and closed radial endpoint do not coincide with jambs",
        ));
    }
    let open_end = [
        o[0] + open[0] / 1000 * radius,
        o[1] + open[1] / 1000 * radius,
    ];
    let at = |station| {
        if u == 0 {
            [station, center_twice / 2]
        } else {
            [center_twice / 2, station]
        }
    };
    Ok(WallBandWitness {
        schema: "tomoai.cad-wall-band-review/1",
        source_sha256: b.source_sha256.clone(),
        bundle_sha256: b.bundle_sha256.clone(),
        along_axis: if u == 0 { "x" } else { "y" },
        chart_elevation_mm: z,
        support_offsets_mm: offsets,
        centerline_segments_mm: stations.map(|r| r.map(at)),
        thickness_mm: thickness,
        jamb_stations_mm: gap,
        gap_width_mm: radius,
        hinge_mm: [o[0], o[1]],
        swing_closed_end_mm: at_face(u, c1, o[v]),
        swing_open_end_mm: open_end,
        source_curves: sources,
        omitted_source_records: b.omitted_source_records,
        omitted_session_segments: b.omitted_session_segments,
        wall_height_mm: None,
        opening_head_mm: None,
        project_write_authorized: false,
        review_candidate_only: true,
        three_dimensional_model: false,
    })
}
fn at_face(u: usize, along: i64, normal: i64) -> Point {
    if u == 0 {
        [along, normal]
    } else {
        [normal, along]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    fn digest(b: &[u8]) -> String {
        Sha256::digest(b)
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect()
    }
    #[test]
    fn independently_generated_wall_band_binds_actual_native_entities_and_refuses_stale() {
        // A small independent ezdxf drawing with six true lines and a
        // real INSERT of a cardinal quarter arc; actual pinned native
        // inspector and native review emitted the two receipt fixtures.
        let source = include_bytes!("../../tests/fixtures/cad-wall-band/wall-band.dxf");
        let inspection = include_bytes!("../../tests/fixtures/cad-wall-band/inspection.json");
        let bundle = include_bytes!("../../tests/fixtures/cad-wall-band/bundle.json");
        let pin = "fca022108aaf64d85c899f7111a084ec1e46c078b3adcb0b03775cad3094ba81";
        assert_eq!(digest(source), pin);
        assert_eq!(
            digest(inspection),
            "49408248a3541ac9c0f0379e259119a44be04e831d16fad6810600d3ba841746"
        );
        assert_eq!(
            digest(bundle),
            "4436fe758b05a03d928f9a7eb05fa6d278601a403ff49090dafbfb9d2b744684"
        );
        let review =
            crate::cad_reviewed_evidence::bind_attributed_review(source, pin, inspection, bundle)
                .unwrap();
        let pick = WallBandPick {
            bundle_sha256: digest(bundle),
            bands: [[[1, 0], [2, 0]], [[3, 0], [4, 0]]],
            jambs: [[5, 0], [6, 0]],
            door_arc: [8, 0],
        };
        let w = derive(&review, &pick).unwrap();
        assert_eq!(w.along_axis, "y");
        assert_eq!(w.thickness_mm, 150);
        assert_eq!(w.gap_width_mm, 900);
        assert_eq!(
            w.centerline_segments_mm,
            [[[75, 0], [75, 1000]], [[75, 1900], [75, 3000]]]
        );
        assert_eq!(
            (w.hinge_mm, w.swing_closed_end_mm, w.swing_open_end_mm),
            ([150, 1000], [150, 1900], [-750, 1000])
        );
        assert_eq!(w.source_curves.len(), 7);
        assert!(!w.source_curves[6].occurrence_path.is_empty());
        assert!(
            !w.project_write_authorized && !w.three_dimensional_model && w.review_candidate_only
        );
        assert!(w.wall_height_mm.is_none() && w.opening_head_mm.is_none());
        let reverse = WallBandPick {
            bundle_sha256: digest(bundle),
            bands: [[[4, 0], [3, 0]], [[2, 0], [1, 0]]],
            jambs: [[6, 0], [5, 0]],
            door_arc: [8, 0],
        };
        let rev = derive(&review, &reverse).unwrap();
        assert_eq!(rev.centerline_segments_mm, w.centerline_segments_mm);
        assert_eq!(rev.hinge_mm, w.hinge_mm);
        let stale = WallBandPick {
            bundle_sha256: "0".repeat(64),
            bands: pick.bands,
            jambs: pick.jambs,
            door_arc: pick.door_arc,
        };
        assert_eq!(derive(&review, &stale).unwrap_err().code, ErrorCode::Stale);
        let duplicate = WallBandPick {
            bundle_sha256: digest(bundle),
            bands: pick.bands,
            jambs: [[5, 0], [5, 0]],
            door_arc: pick.door_arc,
        };
        assert!(derive(&review, &duplicate).is_err());
        let bad_side = WallBandPick {
            bundle_sha256: digest(bundle),
            bands: [[[1, 0], [5, 0]], [[3, 0], [4, 0]]],
            jambs: [[2, 0], [6, 0]],
            door_arc: pick.door_arc,
        };
        assert!(derive(&review, &bad_side).is_err());
    }
}
