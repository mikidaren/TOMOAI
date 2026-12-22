//! Bounded window-like 2D witnesses. An exact plan symbol is not architectural
//! identity, verified vertical dimensions, a cut instruction, or a write grant.
use super::*;

type PathKey = Vec<usize>;
type ApertureKey = (usize, i64, Range, Range); // axis, z, offsets, stations

#[derive(Debug, Serialize)]
pub struct WindowSearchReport {
    schema: &'static str,
    source_sha256: String,
    bundle_sha256: String,
    state: &'static str,
    source_omissions: usize,
    native_session_omissions: usize,
    occurrence_groups: usize,
    unsupported_occurrences: usize,
    six_line_unmatched_occurrences: usize,
    off_grid_occurrences: usize,
    unmatched_plan_symbols: Vec<Vec<crate::cad_reviewed_evidence::ReviewedParentLink>>,
    indexed_lines: usize,
    work_units: usize,
    apertures: Vec<Aperture>,
    sill_mm: Option<i64>,
    head_mm: Option<i64>,
    three_dimensional_model: bool,
    project_write_authorized: bool,
}

#[derive(Debug, Serialize)]
struct Aperture {
    axis: &'static str,
    chart_elevation_mm: i64,
    support_offsets_mm: Range,
    jamb_stations_mm: Range,
    planar_gap_width_mm: i64,
    state: &'static str,
    possibilities: Vec<Possibility>,
}
#[derive(Debug, Serialize)]
struct Possibility {
    occurrence_path: Vec<crate::cad_reviewed_evidence::ReviewedParentLink>,
    // Low/high transverse rail, then low/high longitudinal station cap.
    outer_frame: [Key; 4],
    inside_tracks: [Key; 2],
    supports: Vec<Support>,
}
#[derive(Debug, Serialize)]
struct Support {
    outer_stations_mm: Range,
    outside_wall_side_aliases: [Vec<Key>; 4],
    outside_jamb_aliases: [Vec<Key>; 2],
}
enum Shape {
    NoSignature,
    OffGrid,
    Exact {
        aperture: ApertureKey,
        frame: [Key; 4],
        tracks: [Key; 2],
    },
}

#[derive(Clone, Copy)]
struct Stroke {
    key: Key,
    p: [f64; 3],
    q: [f64; 3],
}
fn stroke(key: Key, s: &Value) -> Option<Stroke> {
    if s["kind"] != "line" {
        return None;
    }
    fn p(v: &Value) -> Option<[f64; 3]> {
        let a = v.as_array().filter(|a| a.len() == 3)?;
        let p = [a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?];
        p.iter().all(|x| x.is_finite()).then_some(p)
    }
    Some(Stroke {
        key,
        p: p(&s["start"])?,
        q: p(&s["end"])?,
    })
}
fn ordered(a: f64, b: f64) -> [f64; 2] {
    if a <= b {
        [a, b]
    } else {
        [b, a]
    }
}

fn shape(s: &[Stroke]) -> Shape {
    if s.len() != 6 {
        return Shape::NoSignature;
    }
    for u in [0usize, 1] {
        let v = 1 - u;
        let z = s[0].p[2];
        let mut rails = Vec::with_capacity(4);
        let mut ends = Vec::with_capacity(2);
        for &Stroke { key, p, q } in s {
            if p[2] != z || q[2] != z {
                break;
            }
            if p[u] != q[u] && p[v] == q[v] {
                rails.push((ordered(p[u], q[u]), p[v], key));
            } else if p[u] == q[u] && p[v] != q[v] {
                ends.push((p[u], ordered(p[v], q[v]), key));
            } else {
                break;
            }
        }
        if rails.len() != 4 || ends.len() != 2 {
            continue;
        }
        rails.sort_by(|a, b| a.1.total_cmp(&b.1));
        ends.sort_by(|a, b| a.0.total_cmp(&b.0));
        let stations = rails[0].0;
        let offsets = [rails[0].1, rails[3].1];
        if rails.iter().any(|r| r.0 != stations)
            || rails.windows(2).any(|w| w[0].1 >= w[1].1)
            || ends[0].0 != stations[0]
            || ends[1].0 != stations[1]
            || ends.iter().any(|e| e.1 != offsets)
        {
            continue;
        }
        // Only boundary coordinates are reported in mm. Inner tracks certify
        // exact order and extent in their native chart, not material thickness.
        let mm0 = |x: f64| mm(&serde_json::json!(x));
        let (Ok(z), Ok(a), Ok(b), Ok(c), Ok(d)) = (
            mm0(z),
            mm0(offsets[0]),
            mm0(offsets[1]),
            mm0(stations[0]),
            mm0(stations[1]),
        ) else {
            return Shape::OffGrid;
        };
        if !(20..=1000).contains(&(b - a)) || (a + b) % 2 != 0 {
            return Shape::OffGrid;
        }
        return Shape::Exact {
            aperture: (u, z, [a, b], [c, d]),
            frame: [rails[0].2, rails[3].2, ends[0].2, ends[1].2],
            tracks: [rails[1].2, rails[2].2],
        };
    }
    Shape::NoSignature
}

fn support(
    idx: &GeometryIndex,
    aperture: ApertureKey,
    m: &mut Meter,
    outside: impl Fn(&Key) -> bool,
    remaining: &mut usize,
) -> Option<Vec<Support>> {
    let (u, z, off, [lo, hi]) = aperture;
    let (Some(j0), Some(j1)) = (
        idx.jambs.get(&(u, z, lo, off)),
        idx.jambs.get(&(u, z, hi, off)),
    ) else {
        return Some(vec![]);
    };
    if !m.spend(j0.len() + j1.len()) || j0.len() > MAX_ALIASES || j1.len() > MAX_ALIASES {
        return None;
    }
    let a: Vec<_> = j0.iter().filter(|k| outside(k)).copied().collect();
    let b: Vec<_> = j1.iter().filter(|k| outside(k)).copied().collect();
    if a.is_empty() || b.is_empty() {
        return Some(vec![]);
    }
    let lo_rows = matching(idx, u, z, off, lo, -1, m)?;
    let hi_rows = matching(idx, u, z, off, hi, 1, m)?;
    let mut out = Vec::new();
    for (l, x, y) in lo_rows {
        for &(r, p, q) in &hi_rows {
            let slots = [x, y, p, q];
            if !m.spend(1 + slots.iter().map(|s| s.len()).sum::<usize>()) {
                return None;
            }
            let aliases =
                slots.map(|s| s.iter().filter(|k| outside(k)).copied().collect::<Vec<_>>());
            if aliases.iter().any(Vec::is_empty) {
                continue;
            }
            if *remaining == 0 || !m.spend(a.len() + b.len()) {
                return None;
            }
            *remaining -= 1;
            out.push(Support {
                outer_stations_mm: [l, r],
                outside_wall_side_aliases: aliases,
                outside_jamb_aliases: [a.clone(), b.clone()],
            });
        }
    }
    Some(out)
}

pub(crate) fn windows(review: &BoundAttributedReview) -> Result<WindowSearchReport> {
    if review.source_insunits != Some(4) || review.metres_per_source_unit != 0.001 {
        return Err(refuse(
            "first window search profile requires a declared mm drawing",
        ));
    }
    let b = &review.binding;
    let mut out = WindowSearchReport {
        schema: "tomoai.cad-window-plan-search/1",
        source_sha256: b.source_sha256.clone(),
        bundle_sha256: b.bundle_sha256.clone(),
        state: "enumerated_within_profile",
        source_omissions: b.omitted_source_records,
        native_session_omissions: b.omitted_session_segments,
        occurrence_groups: 0,
        unsupported_occurrences: 0,
        six_line_unmatched_occurrences: 0,
        off_grid_occurrences: 0,
        unmatched_plan_symbols: vec![],
        indexed_lines: 0,
        work_units: 0,
        apertures: vec![],
        sill_mm: None,
        head_mm: None,
        three_dimensional_model: false,
        project_write_authorized: false,
    };
    if b.admitted.len() > MAX_INPUT {
        out.state = "incomplete_budget";
        return Ok(out);
    }
    let cold = read_cold(review)?;
    let links = index_links(review, &cold)?;
    let mut idx = GeometryIndex::default();
    let mut groups: BTreeMap<PathKey, Vec<Key>> = BTreeMap::new();
    let mut paths = BTreeMap::new();
    for (&key, &(link, s)) in &links {
        if !link.occurrence_path.is_empty() {
            let path: Vec<_> = link.occurrence_path.iter().map(|p| p.ordinal).collect();
            groups.entry(path.clone()).or_default().push(key);
            paths.insert(key, path);
        }
        if line(s).is_ok_and(|l| idx.add(key, l)) {
            out.indexed_lines += 1;
        }
    }
    out.occurrence_groups = groups.len();
    let mut m = Meter {
        used: 0,
        max: MAX_WORK,
    };
    let mut remaining = MAX_CANDIDATES;
    let mut apertures: BTreeMap<ApertureKey, Vec<Possibility>> = BTreeMap::new();
    for (p, keys) in groups {
        if !m.spend(1 + keys.len()) {
            out.state = "incomplete_budget";
            break;
        }
        if keys.len() != 6 || review.incomplete_occurrences.contains(&p) {
            out.unsupported_occurrences += 1;
            continue;
        }
        let Some(strokes) = keys
            .iter()
            .map(|k| stroke(*k, links[k].1))
            .collect::<Option<Vec<_>>>()
        else {
            out.unsupported_occurrences += 1;
            continue;
        };
        let (aperture, frame, tracks) = match shape(&strokes) {
            Shape::Exact {
                aperture,
                frame,
                tracks,
            } => (aperture, frame, tracks),
            Shape::NoSignature => {
                out.unsupported_occurrences += 1;
                continue;
            }
            Shape::OffGrid => {
                out.off_grid_occurrences += 1;
                continue;
            }
        };
        let Some(supports) = support(
            &idx,
            aperture,
            &mut m,
            |k| paths.get(k) != Some(&p),
            &mut remaining,
        ) else {
            out.state = "incomplete_budget";
            break;
        };
        if supports.is_empty() {
            if out.unmatched_plan_symbols.len() >= MAX_CANDIDATES {
                out.state = "incomplete_budget";
                break;
            }
            out.six_line_unmatched_occurrences += 1;
            out.unmatched_plan_symbols
                .push(links[&keys[0]].0.occurrence_path.clone());
            continue;
        }
        apertures.entry(aperture).or_default().push(Possibility {
            occurrence_path: links[&keys[0]].0.occurrence_path.clone(),
            outer_frame: frame,
            inside_tracks: tracks,
            supports,
        });
    }
    let mut family = None;
    let mut component_start = 0usize;
    let mut far = i64::MIN;
    for ((u, z, off, stations), possibilities) in apertures {
        let same_component = family == Some((u, z, off)) && stations[0] < far;
        let state = if possibilities.len() > 1 || possibilities.iter().any(|p| p.supports.len() > 1)
        {
            "ambiguous_sources_or_supports"
        } else {
            "one_plan_candidate"
        };
        if same_component {
            for existing in &mut out.apertures[component_start..] {
                existing.state = "ambiguous_overlapping_apertures";
            }
            far = far.max(stations[1]);
        } else {
            family = Some((u, z, off));
            component_start = out.apertures.len();
            far = stations[1];
        }
        out.apertures.push(Aperture {
            axis: if u == 0 { "x" } else { "y" },
            chart_elevation_mm: z,
            support_offsets_mm: off,
            jamb_stations_mm: stations,
            planar_gap_width_mm: stations[1] - stations[0],
            state: if same_component {
                "ambiguous_overlapping_apertures"
            } else {
                state
            },
            possibilities,
        });
    }
    if out.state == "incomplete_budget" {
        for a in &mut out.apertures {
            if a.state == "one_plan_candidate" {
                a.state = "incomplete_budget";
            }
        }
    }
    out.work_units = m.used;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    // Independently authored, exact 900×300 rectangle and two interior tracks.
    fn authored() -> Vec<Stroke> {
        [
            ([0., -0.15, 0.], [0.9, -0.15, 0.]),
            ([0.9, 0.15, 0.], [0., 0.15, 0.]),
            ([0., -0.15, 0.], [0., 0.15, 0.]),
            ([0.9, -0.15, 0.], [0.9, 0.15, 0.]),
            ([0., -0.045, 0.], [0.9, -0.045, 0.]),
            (
                [0.9, 0.04500000000000004, 0.],
                [0., 0.04500000000000004, 0.],
            ),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (p, q))| Stroke {
            key: [i + 1, 0],
            p,
            q,
        })
        .collect()
    }
    fn surrounding() -> GeometryIndex {
        let mut idx = GeometryIndex::default();
        for (i, p, q) in [
            (11, [-800, -150, 0], [0, -150, 0]),
            (12, [-800, 150, 0], [0, 150, 0]),
            (13, [900, -150, 0], [1500, -150, 0]),
            (14, [900, 150, 0], [1500, 150, 0]),
            (15, [0, -150, 0], [0, 150, 0]),
            (16, [900, -150, 0], [900, 150, 0]),
            (17, [0, -150, 0], [0, 150, 0]), // identical physical shape, independent source
            (3, [0, -150, 0], [0, 150, 0]),
            (4, [900, -150, 0], [900, 150, 0]), // self ends, must not count
        ] {
            assert!(idx.add([i, 0], [p, q]));
        }
        idx
    }
    #[test]
    fn strict_six_strokes_and_independent_wall_bands_retain_aliases() {
        let Shape::Exact {
            aperture,
            frame,
            tracks,
        } = shape(&authored())
        else {
            panic!("six-line signature refused");
        };
        assert_eq!(aperture, (0, 0, [-150, 150], [0, 900]));
        assert_eq!(
            (frame, tracks),
            ([[1, 0], [2, 0], [3, 0], [4, 0]], [[5, 0], [6, 0]])
        );
        let mut m = Meter { used: 0, max: 100 };
        let v = support(&surrounding(), aperture, &mut m, |k| k[0] > 6, &mut 5).unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(
            v[0].outside_jamb_aliases,
            [vec![[15, 0], [17, 0]], vec![[16, 0]]]
        );
        assert_eq!(v[0].outer_stations_mm, [-800, 1500]);
    }
    #[test]
    fn furniture_like_extra_strokes_self_jambs_and_short_budget_never_certify() {
        let mut s = authored();
        s.push(Stroke {
            key: [7, 0],
            p: [0., 0., 0.],
            q: [0.9, 0., 0.],
        });
        assert!(matches!(shape(&s), Shape::NoSignature));
        let Shape::Exact { aperture, .. } = shape(&authored()) else {
            unreachable!();
        };
        let mut m = Meter { used: 0, max: 100 };
        assert!(support(
            &surrounding(),
            aperture,
            &mut m,
            |k| k[0] > 6 && k[0] != 16,
            &mut 5
        )
        .unwrap()
        .is_empty());
        let mut m = Meter { used: 0, max: 1 };
        assert!(support(&surrounding(), aperture, &mut m, |_| true, &mut 5).is_none());
        let mut s = authored();
        s[2].p[0] = 0.001;
        s[2].q[0] = 0.001;
        assert!(matches!(shape(&s), Shape::NoSignature));
    }
}
