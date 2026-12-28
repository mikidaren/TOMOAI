//! Exact integer region boundary and material-overlap proof for a horizontal
//! planar prism with zero or more through holes. Proof never authors triangles.
use crate::simple_profile::{SimpleOutline, MAX_POINTS};
use serde::{Deserialize, Serialize};

pub(crate) type Q = [i64; 2];
const MAX_HOLES: usize = 32;
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RegionWire {
    outer_mm: Vec<Q>,
    #[serde(default)]
    holes_mm: Vec<Vec<Q>>,
}
/// Packed rings keep the existing Copy analytic shape storage bounded by the
/// same total 256 profile vertices, rather than allocating 32 full polygons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "RegionWire", into = "RegionWire")]
pub struct PlanarRegion {
    points: [Q; MAX_POINTS],
    ends: [u16; MAX_HOLES + 1],
    rings: usize,
}
fn cross(a: Q, b: Q, c: Q) -> i128 {
    (b[0] - a[0]) as i128 * (c[1] - a[1]) as i128 - (b[1] - a[1]) as i128 * (c[0] - a[0]) as i128
}
fn on(a: Q, b: Q, p: Q) -> bool {
    cross(a, b, p) == 0 && (0..2).all(|k| a[k].min(b[k]) <= p[k] && p[k] <= a[k].max(b[k]))
}
fn proper(a: Q, b: Q, c: Q, d: Q) -> bool {
    cross(a, b, c).signum() * cross(a, b, d).signum() < 0
        && cross(c, d, a).signum() * cross(c, d, b).signum() < 0
}
fn intersects(a: Q, b: Q, c: Q, d: Q) -> bool {
    proper(a, b, c, d) || on(a, b, c) || on(a, b, d) || on(c, d, a) || on(c, d, b)
}
fn area(r: &[Q]) -> i128 {
    edges(r)
        .map(|(a, b)| a[0] as i128 * b[1] as i128 - a[1] as i128 * b[0] as i128)
        .sum()
}
fn edges(r: &[Q]) -> impl Iterator<Item = (Q, Q)> + '_ {
    (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()]))
}
fn twice(p: Q) -> Q {
    [2 * p[0], 2 * p[1]]
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Location {
    Outside,
    Boundary,
    Inside,
}
/// Point is doubled; this classifies exact integer vertices and half-integer
/// edge interval midpoints without a floating-point tolerance.
fn ring_location(r: &[Q], p: Q) -> Location {
    let mut inside = false;
    for (a, b) in edges(r) {
        let (a, b) = (twice(a), twice(b));
        let c = cross(a, b, p);
        if c == 0 && on(a, b, p) {
            return Location::Boundary;
        }
        if (a[1] > p[1]) != (b[1] > p[1]) && (c > 0) == (b[1] > a[1]) {
            inside = !inside
        }
    }
    if inside {
        Location::Inside
    } else {
        Location::Outside
    }
}
fn material_location(r: &[Vec<Q>], p: Q) -> Location {
    let outer = ring_location(&r[0], p);
    if outer != Location::Inside {
        return outer;
    }
    for h in &r[1..] {
        match ring_location(h, p) {
            Location::Inside => return Location::Outside,
            Location::Boundary => return Location::Boundary,
            Location::Outside => {}
        }
    }
    Location::Inside
}
fn boundary_intersects(a: &[Q], b: &[Q]) -> bool {
    edges(a).any(|(p, q)| edges(b).any(|(r, s)| intersects(p, q, r, s)))
}
impl TryFrom<RegionWire> for PlanarRegion {
    type Error = &'static str;
    fn try_from(w: RegionWire) -> Result<Self, Self::Error> {
        if w.holes_mm.len() > MAX_HOLES {
            return Err("planar plate exceeds native 32 hole profile rings");
        }
        let mut rings = Vec::new();
        for (i, r) in std::iter::once(w.outer_mm).chain(w.holes_mm).enumerate() {
            let mut ring = SimpleOutline::try_from(r)?.slice().to_vec();
            // Material lies to the left of every boundary edge.
            if (area(&ring) > 0) != (i == 0) {
                ring.reverse()
            }
            rings.push(ring);
        }
        let outer = &rings[0];
        for (i, h) in rings.iter().enumerate().skip(1) {
            if boundary_intersects(outer, h)
                || h.iter()
                    .any(|p| ring_location(outer, twice(*p)) != Location::Inside)
            {
                return Err("planar plate hole must be strictly within outer boundary, without touching or crossing");
            }
            for other in &rings[1..i] {
                if boundary_intersects(h, other)
                    || ring_location(h, twice(other[0])) != Location::Outside
                    || ring_location(other, twice(h[0])) != Location::Outside
                {
                    return Err("planar plate holes must be disjoint and not nested");
                }
            }
        }
        let mut points = [[0; 2]; MAX_POINTS];
        let mut ends = [0; MAX_HOLES + 1];
        let mut n = 0;
        for (i, r) in rings.iter().enumerate() {
            if n + r.len() > MAX_POINTS {
                return Err("planar plate has more than 256 total profile vertices");
            }
            points[n..n + r.len()].copy_from_slice(r);
            n += r.len();
            ends[i] = n as u16;
        }
        Ok(Self {
            points,
            ends,
            rings: rings.len(),
        })
    }
}
impl From<PlanarRegion> for RegionWire {
    fn from(p: PlanarRegion) -> Self {
        Self {
            outer_mm: p.ring(0).to_vec(),
            holes_mm: (1..p.rings).map(|i| p.ring(i).to_vec()).collect(),
        }
    }
}
impl PlanarRegion {
    pub fn ring(&self, i: usize) -> &[Q] {
        let start = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        &self.points[start..self.ends[i] as usize]
    }
    pub fn ring_count(&self) -> usize {
        self.rings
    }
    pub fn ring_lengths(&self) -> Vec<usize> {
        (0..self.rings).map(|i| self.ring(i).len()).collect()
    }
    pub fn all_vertices(&self) -> &[Q] {
        &self.points[..self.ends[self.rings - 1] as usize]
    }
    pub fn twice_area(&self) -> i128 {
        (0..self.rings).map(|i| area(self.ring(i))).sum()
    }
    pub fn world_rings(&self, origin: [i64; 3]) -> Vec<Vec<Q>> {
        (0..self.rings)
            .map(|i| {
                self.ring(i)
                    .iter()
                    .map(|p| [p[0] + origin[0], p[1] + origin[1]])
                    .collect()
            })
            .collect()
    }
}
pub(crate) fn outer_world(r: &[Q], o: [i64; 3]) -> Vec<Vec<Q>> {
    let mut v = r
        .iter()
        .map(|p| [p[0] + o[0], p[1] + o[1]])
        .collect::<Vec<_>>();
    if area(&v) < 0 {
        v.reverse()
    }
    vec![v]
}
pub(crate) fn rect(lo: Q, hi: Q) -> Vec<Vec<Q>> {
    vec![vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]]]
}
/// Two proper crossings necessarily share a material quadrant. Collinear
/// overlaps have positive material area only when the material sides agree.
fn same_side_overlap(a: Q, b: Q, c: Q, d: Q) -> bool {
    if cross(a, b, c) != 0 || cross(a, b, d) != 0 {
        return false;
    }
    let axis = usize::from((b[1] - a[1]).abs() > (b[0] - a[0]).abs());
    (b[axis] - a[axis]).signum() == (d[axis] - c[axis]).signum()
        && a[axis].min(b[axis]).max(c[axis].min(d[axis]))
            < a[axis].max(b[axis]).min(c[axis].max(d[axis]))
}
fn edge_in_material(a: &[Vec<Q>], b: &[Vec<Q>]) -> bool {
    for ring in a {
        for (p, q) in edges(ring) {
            if material_location(b, twice(p)) == Location::Inside {
                return true;
            }
            // After proper crossings have been excluded, only vertices of the
            // peer boundary can split this edge between interior and exterior.
            let mut cuts = vec![p, q];
            cuts.extend(b.iter().flatten().copied().filter(|v| on(p, q, *v)));
            let axis = usize::from((q[1] - p[1]).abs() > (q[0] - p[0]).abs());
            cuts.sort_unstable_by_key(|v| v[axis]);
            cuts.dedup();
            if cuts.windows(2).any(|w| {
                material_location(b, [w[0][0] + w[1][0], w[0][1] + w[1][1]]) == Location::Inside
            }) {
                return true;
            }
        }
    }
    false
}
/// Exact positive XY material intersection of normalized polygon regions,
/// including holes. Boundary-only contact is not material overlap.
pub(crate) fn positive_overlap(a: &[Vec<Q>], b: &[Vec<Q>]) -> bool {
    for ra in a {
        for rb in b {
            for (p, q) in edges(ra) {
                for (r, s) in edges(rb) {
                    if proper(p, q, r, s) || same_side_overlap(p, q, r, s) {
                        return true;
                    }
                }
            }
        }
    }
    edge_in_material(a, b) || edge_in_material(b, a)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::component_layout_analytic::{
        prepare_analytic_component_layout, shapes_overlap, AnalyticShape,
    };
    use serde_json::{json, Value};
    fn sample(i: usize) -> (Value, [i64; 3], i64) {
        if i == 0 {
            (
                json!({"outer_mm":[[0,0],[7000,0],[7000,3500],[4500,3500],[4500,6000],[0,6000]],
              "holes_mm":[[[1000,1000],[2000,1000],[2000,2000],[1000,2000]],[[2800,3000],[3900,3000],[3900,4400],[2800,4400]]]}),
                [1250, 375, 2800],
                220,
            )
        } else {
            (
                json!({"outer_mm":[[0,0],[6000,0],[6500,2500],[4500,5000],[0,4000]],
              "holes_mm":[[[1000,1000],[2200,1200],[1400,2200]],[[3000,2200],[3800,2100],[4000,3100],[3100,3400]]]}),
                [-2300, 8150, 6200],
                180,
            )
        }
    }
    fn request(i: usize) -> Value {
        let (profile, o, depth) = sample(i);
        let voids=profile["holes_mm"].as_array().unwrap().iter().map(|h|json!({"kind":"simple_profile_prism","origin_mm":[0,0,0],"axis":2,"outline_mm":h,"depth_mm":depth})).collect::<Vec<_>>();
        json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":"plate-test","evidence":{"kind":"explicit_concept"},
            "materials":[{"key":"concrete","rgb":[185,183,173]}],
            "prototypes":[{"key":"plate","extent_mm":[if i==0{7000}else{6500},if i==0{6000}else{5000},depth],"parts":[{"key":"slab","role":if i==0{"floor"}else{"roof"},"material":"concrete","basis":"explicit_concept_assumption","photo_region_note":"Generic explicit planar structural boundary.","repeats":[],"shape":{"kind":"planar_plate_prism","origin_mm":[0,0,0],"profile":profile,"depth_mm":depth}}],"protected_voids":voids}],
            "instances":[{"key":"plate-a","prototype":"plate","group":"floor-one","origin_mm":o}]})
    }
    #[test]
    fn hole_footprint_exact_material_not_filled() {
        let (profile, _, depth) = sample(0);
        let plate:AnalyticShape=serde_json::from_value(json!({"kind":"planar_plate_prism","origin_mm":[0,0,0],"profile":profile,"depth_mm":depth})).unwrap();
        let box_at = |origin_mm, size_mm| AnalyticShape::RectPrism { origin_mm, size_mm };
        assert!(!shapes_overlap(plate, box_at([1000, 1000, 0], [1000, 1000, 220])).unwrap()); // exactly the open shaft
        assert!(!shapes_overlap(plate, box_at([1200, 1200, -100], [600, 600, 500])).unwrap()); // crossing Z through shaft
        assert!(shapes_overlap(plate, box_at([900, 1200, 0], [300, 600, 100])).unwrap()); // intersects actual material
        assert!(!shapes_overlap(plate, box_at([0, 0, 220], [1000, 1000, 100])).unwrap()); // top contact only
        let square = rect([0, 0], [10, 10]);
        let diamond = vec![vec![[5, 0], [10, 5], [5, 10], [0, 5]]];
        assert!(positive_overlap(&square, &diamond)); // vertices only on boundary, real interior overlap
        for i in 0..2 {
            let p = prepare_analytic_component_layout(&serde_json::to_vec(&request(i)).unwrap())
                .unwrap();
            assert_eq!(p["world_components"].as_array().unwrap().len(), 1);
            assert_eq!(p["world_protected_voids"].as_array().unwrap().len(), 2);
            assert_eq!(p["native_bodies"].as_array().unwrap().len(), 1);
        }
    }
    #[test]
    #[ignore = "requires actual pinned local native CLI"]
    fn actual_mcp_native_planar_plate_two_holes() {
        let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_NATIVE_CLI").unwrap());
        let pin = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_PLATE_NATIVE_OUT").unwrap());
        std::fs::create_dir(&out).unwrap();
        for i in 0..2 {
            let mut mcp = crate::mcp::LocalAgentMcp::default();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            mcp.exchange(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"native-plate-proof","version":"1"}}})).unwrap(),deadline).unwrap();
            mcp.exchange(
                br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                deadline,
            )
            .unwrap();
            let msg = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_prepare_analytic_component_layout","arguments":request(i)}});
            let reply = mcp
                .exchange(&serde_json::to_vec(&msg).unwrap(), deadline)
                .unwrap()
                .unwrap();
            let env: Value = serde_json::from_slice(&reply).unwrap();
            assert_ne!(env["result"]["isError"], true, "{env}");
            let p = env["result"]["structuredContent"].clone();
            let binding = json!({"tool":"analytic_component_layout","source_evidence":{"state":"explicit_concept"}});
            let result = crate::reference_runner::run_agent_draft(
                &p,
                &binding,
                &native,
                &pin,
                &out.join(format!("plate-{i}")),
            )
            .unwrap();
            assert_eq!(result["state"], "isolated_native_document_verified");
            assert_eq!(result["actual_occurrence_bounds_checked"], 1);
            assert_eq!(result["protected_voids_checked"], 2);
            assert_eq!(
                result["geometry"]["actual_solids"][0]["inner_rings_per_cap"],
                2
            );
            assert_eq!(
                result["analytic_occurrence_proof"]["protected_void_intrusion_count"],
                0
            );
        }
    }
}
