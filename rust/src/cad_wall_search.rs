//! Space-bounded exact cold-curve index. No distance, layer, or block-name heuristics.
use super::*;
use std::collections::BTreeMap;
type Key = WallFragmentKey;

const MAX_INPUT: usize = 20_000;
const MAX_ARCS: usize = 2_000;
const MAX_ALIASES: usize = 32;
const MAX_CANDIDATES: usize = 128;
const MAX_WORK: usize = 100_000;

#[derive(Debug, Serialize)]
pub struct WallSearchReport {
    schema: &'static str,
    source_sha256: String,
    bundle_sha256: String,
    complete_within_profile: bool,
    state: &'static str,
    source_omissions: usize,
    native_session_omissions: usize,
    admitted_fragments: usize,
    indexed_lines: usize,
    unsupported_search_lines: usize,
    unsupported_search_arcs: usize,
    other_search_fragments: usize,
    work_units: usize,
    arcs: Vec<ArcSearch>,
    wall_height_mm: Option<i64>,
    three_dimensional_model: bool,
    project_write_authorized: bool,
}
#[derive(Debug, Serialize)]
struct ArcSearch {
    source: Key,
    state: &'static str,
    candidates: Vec<Candidate>,
}
#[derive(Debug, Serialize)]
struct Candidate {
    witness: WallBandWitness,
    /// Same geometry alternatives, each retaining its own source ledger key.
    /// Order: negative/positive support on the low band, then high band, then low/high jamb.
    equivalent_source_keys: [Vec<Key>; 6],
}

type Bucket = BTreeMap<i64, Vec<Key>>;
// Axis, elevation, normal offset, station, outward sign.
type SideKey = (usize, i64, i64, i64, i8);
// Axis to which the jamb is perpendicular, elevation, station, normal offsets.
type JambKey = (usize, i64, i64, Range);
#[derive(Default)]
struct GeometryIndex {
    sides: BTreeMap<SideKey, Bucket>,
    jambs: BTreeMap<JambKey, Vec<Key>>,
    hinge: BTreeMap<(usize, i64, i64, i64), BTreeSet<Range>>,
}
impl GeometryIndex {
    fn add(&mut self, key: Key, e: [[i64; 3]; 2]) -> bool {
        let [p, q] = e;
        let u = match (p[0] != q[0], p[1] != q[1]) {
            (true, false) => 0,
            (false, true) => 1,
            _ => return false,
        };
        if p[2] != q[2] {
            return false;
        }
        let n = 1 - u;
        let z = p[2];
        let [lo, hi] = sorted(p[u], q[u]);
        for (station, far, sign) in [(lo, hi, 1), (hi, lo, -1)] {
            self.sides
                .entry((u, z, p[n], station, sign))
                .or_default()
                .entry(far)
                .or_default()
                .push(key);
        }
        let offsets = [lo, hi];
        if (20..=1000).contains(&(hi - lo)) && (lo + hi) % 2 == 0 {
            self.jambs
                .entry((n, z, p[n], offsets))
                .or_default()
                .push(key);
            for edge in offsets {
                self.hinge
                    .entry((n, z, p[n], edge))
                    .or_default()
                    .insert(offsets);
            }
        }
        true
    }
}

#[derive(Clone, Copy)]
struct ArcSeed {
    o: [i64; 3],
    radial: [[i64; 3]; 2],
    radius: i64,
}
fn arc_seed(snapshot: &Value, link: &ReviewedSourceLink) -> Option<ArcSeed> {
    if link.occurrence_path.is_empty()
        || snapshot["angles"] != serde_json::json!([0., std::f64::consts::FRAC_PI_2])
    {
        return None;
    }
    let f = snapshot["frame"].as_array().filter(|a| a.len() == 4)?;
    let [o, x, y, n] = [
        xyz(&f[0]).ok()?,
        xyz(&f[1]).ok()?,
        xyz(&f[2]).ok()?,
        xyz(&f[3]).ok()?,
    ];
    let cardinal = |a: [i64; 3]| {
        a[2] == 0 && ((a[0].abs() == 1000 && a[1] == 0) || (a[1].abs() == 1000 && a[0] == 0))
    };
    let radius = mm(&snapshot["radius"]).ok()?;
    (radius > 0
        && cardinal(x)
        && cardinal(y)
        && n[0] == 0
        && n[1] == 0
        && n[2].abs() == 1000
        && x[0] * y[1] - x[1] * y[0] == n[2] * 1000)
        .then_some(ArcSeed {
            o,
            radial: [x, y],
            radius,
        })
}
#[derive(Clone, Copy)]
struct Meter {
    used: usize,
    max: usize,
}
impl Meter {
    fn spend(&mut self, n: usize) -> bool {
        let Some(next) = self.used.checked_add(n) else {
            return false;
        };
        if next > self.max {
            return false;
        }
        self.used = next;
        true
    }
}
type Pair<'a> = (i64, &'a [Key], &'a [Key]);
fn matching<'a>(
    idx: &'a GeometryIndex,
    u: usize,
    z: i64,
    normal: Range,
    station: i64,
    sgn: i8,
    m: &mut Meter,
) -> Option<Vec<Pair<'a>>> {
    let Some(a) = idx.sides.get(&(u, z, normal[0], station, sgn)) else {
        return Some(vec![]);
    };
    let Some(b) = idx.sides.get(&(u, z, normal[1], station, sgn)) else {
        return Some(vec![]);
    };
    if !m.spend(a.len().min(b.len())) {
        return None;
    }
    let mut out = Vec::new();
    for k in if a.len() <= b.len() {
        a.keys()
    } else {
        b.keys()
    } {
        if let (Some(x), Some(y)) = (a.get(k), b.get(k)) {
            if x.len() > MAX_ALIASES || y.len() > MAX_ALIASES {
                return None;
            }
            out.push((*k, x.as_slice(), y.as_slice()));
        }
    }
    Some(out)
}
/// Visit geometrically distinct source combinations once. Duplicated source
/// curves remain in their numbered slots, without a Cartesian alias product.
fn visit_shapes<'a>(
    idx: &'a GeometryIndex,
    seed: ArcSeed,
    m: &mut Meter,
    mut visit: impl FnMut([&'a [Key]; 6]) -> Result<bool>,
) -> Result<bool> {
    let ArcSeed { o, radial, radius } = seed;
    for r in radial {
        let u = if r[0] == 0 { 1 } else { 0 };
        let v = 1 - u;
        let gap = sorted(o[u], o[u] + r[u] / 1000 * radius);
        let Some(offsets) = idx.hinge.get(&(u, o[2], o[u], o[v])) else {
            continue;
        };
        if !m.spend(offsets.len()) {
            return Ok(false);
        }
        for &off in offsets {
            let (Some(j0), Some(j1)) = (
                idx.jambs.get(&(u, o[2], gap[0], off)),
                idx.jambs.get(&(u, o[2], gap[1], off)),
            ) else {
                continue;
            };
            if j0.len() > MAX_ALIASES || j1.len() > MAX_ALIASES {
                return Ok(false);
            }
            let Some(low) = matching(idx, u, o[2], off, gap[0], -1, m) else {
                return Ok(false);
            };
            let Some(high) = matching(idx, u, o[2], off, gap[1], 1, m) else {
                return Ok(false);
            };
            for &(_, a, b) in &low {
                for &(_, c, d) in &high {
                    if !m.spend(1 + a.len() + b.len() + c.len() + d.len() + j0.len() + j1.len())
                        || !visit([a, b, c, d, j0, j1])?
                    {
                        return Ok(false);
                    }
                }
            }
        }
    }
    Ok(true)
}

pub(crate) fn search(review: &BoundAttributedReview) -> Result<WallSearchReport> {
    if review.source_insunits != Some(4) || review.metres_per_source_unit != 0.001 {
        return Err(refuse(
            "first wall search profile requires a declared mm drawing",
        ));
    }
    let b = &review.binding;
    let mut report = WallSearchReport {
        schema: "tomoai.cad-wall-band-search/1",
        source_sha256: b.source_sha256.clone(),
        bundle_sha256: b.bundle_sha256.clone(),
        complete_within_profile: true,
        state: "enumerated_within_profile",
        source_omissions: b.omitted_source_records,
        native_session_omissions: b.omitted_session_segments,
        admitted_fragments: b.admitted.len(),
        indexed_lines: 0,
        unsupported_search_lines: 0,
        unsupported_search_arcs: 0,
        other_search_fragments: 0,
        work_units: 0,
        arcs: vec![],
        wall_height_mm: None,
        three_dimensional_model: false,
        project_write_authorized: false,
    };
    if b.admitted.len() > MAX_INPUT {
        report.complete_within_profile = false;
        report.state = "incomplete_budget";
        return Ok(report);
    }
    let cold = read_cold(review)?;
    let links = index_links(review, &cold)?;
    let mut idx = GeometryIndex::default();
    let mut arcs = Vec::new();
    for (&key, &(link, s)) in &links {
        match s["kind"].as_str() {
            Some("line") => {
                if line(s).is_ok_and(|l| idx.add(key, l)) {
                    report.indexed_lines += 1;
                } else {
                    report.unsupported_search_lines += 1;
                }
            }
            Some("arc") => match arc_seed(s, link) {
                Some(seed) => arcs.push((key, seed)),
                None => report.unsupported_search_arcs += 1,
            },
            _ => report.other_search_fragments += 1,
        }
    }
    let mut m = Meter {
        used: 0,
        max: MAX_WORK,
    };
    let mut count = 0;
    let arc_over = arcs.len() > MAX_ARCS;
    for (key, seed) in arcs.into_iter().take(MAX_ARCS) {
        let mut candidates = Vec::new();
        let complete = visit_shapes(&idx, seed, &mut m, |slots| {
            if count >= MAX_CANDIDATES {
                return Ok(false);
            }
            let pick = WallBandPick {
                bundle_sha256: b.bundle_sha256.clone(),
                bands: [[slots[0][0], slots[1][0]], [slots[2][0], slots[3][0]]],
                jambs: [slots[4][0], slots[5][0]],
                door_arc: key,
            };
            let witness = derive_indexed(review, &pick, &links)?;
            candidates.push(Candidate {
                witness,
                equivalent_source_keys: slots.map(<[Key]>::to_vec),
            });
            count += 1;
            Ok(true)
        })?;
        let state = if !complete {
            "incomplete_budget"
        } else {
            match candidates.len() {
                0 => "no_exact_wall_band",
                1 => "one_geometry_candidate",
                _ => "ambiguous_geometry_candidates",
            }
        };
        if !complete {
            report.complete_within_profile = false;
        }
        report.arcs.push(ArcSearch {
            source: key,
            state,
            candidates,
        });
    }
    if arc_over {
        report.complete_within_profile = false;
    }
    if !report.complete_within_profile {
        report.state = "incomplete_budget";
    }
    report.work_units = m.used;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> GeometryIndex {
        let mut idx = GeometryIndex::default();
        for (i, a, b) in [
            (1, [-200, 0, 0], [0, 0, 0]),
            (2, [-200, 150, 0], [0, 150, 0]),
            (3, [900, 0, 0], [1200, 0, 0]),
            (4, [900, 150, 0], [1200, 150, 0]),
            (5, [0, 0, 0], [0, 150, 0]),
            (6, [900, 0, 0], [900, 150, 0]),
            (7, [0, 0, 0], [-200, 0, 0]), // same geometry, reversed source
        ] {
            assert!(idx.add([i, 0], [a, b]));
        }
        idx
    }
    fn arc(y: i64) -> ArcSeed {
        ArcSeed {
            o: [0, y, 0],
            radial: [[1000, 0, 0], [0, 1000, 0]],
            radius: 900,
        }
    }
    #[test]
    fn exact_source_aliases_do_not_multiply_shapes_and_shift_is_not_snapped() {
        let idx = sample();
        let mut m = Meter { used: 0, max: 100 };
        let mut count = 0;
        assert!(visit_shapes(&idx, arc(0), &mut m, |groups| {
            count += 1;
            assert_eq!(groups[0], &[[1, 0], [7, 0]]);
            assert_eq!(groups[5], &[[6, 0]]);
            Ok(true)
        })
        .unwrap());
        assert_eq!(count, 1);
        assert!(visit_shapes(&idx, arc(1), &mut m, |_| panic!("near hinge is not exact")).unwrap());
    }
    #[test]
    fn distinct_supported_extents_are_not_merged_and_budget_is_not_unique() {
        let mut idx = sample();
        idx.add([8, 0], [[900, 0, 0], [1300, 0, 0]]);
        idx.add([9, 0], [[900, 150, 0], [1300, 150, 0]]);
        let mut m = Meter { used: 0, max: 100 };
        let mut count = 0;
        assert!(visit_shapes(&idx, arc(0), &mut m, |_| {
            count += 1;
            Ok(true)
        })
        .unwrap());
        assert_eq!(count, 2);
        let mut m = Meter { used: 0, max: 1 };
        assert!(!visit_shapes(&idx, arc(0), &mut m, |_| panic!(
            "short budget may not claim a match"
        ))
        .unwrap());
    }
}

#[path = "cad_window_search.rs"]
mod window;
pub(crate) use window::windows;
pub use window::WindowSearchReport;
