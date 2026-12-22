//! Deterministic connected raised-surface candidates from a supplied regular
//! elevation grid. This is a sampled surface observation, not an object
//! recognition model, survey, roof semantic classification or network reader.
use crate::{
    architectural_assembly::prepare_assembly,
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, VecDeque};
pub const MAX_ROOF_GRID_BYTES: usize = 2 * 1024 * 1024;
const MAX_CELLS: usize = 200_000;
const MAX_RECTANGLES: usize = 256;
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Source {
    source_sha256: String,
    ground_sha256: String,
    footprint_sha256: String,
    source_label: String,
    vertical_datum: String,
    transform_label: String,
    origin_lambert93_m: [f64; 2],
    local_x_direction: [f64; 2],
    local_y_direction: [f64; 2],
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grid {
    schema: String,
    source: Source,
    width: usize,
    height: usize,
    cell_mm: i64,
    surface_mm: Vec<Option<i64>>,
    min_patch_cells: usize,
    threshold_above_median_mm: i64,
    band_mm: i64,
}
#[derive(Serialize)]
struct Patch {
    id: String,
    band: i64,
    cells: usize,
    min_mm: i64,
    median_mm: i64,
    max_mm: i64,
    bounds_cells: [usize; 4],
    rectangles: Vec<[usize; 4]>,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
fn text(s: &str, n: usize) -> bool {
    !s.trim().is_empty() && s.len() <= n && !s.chars().any(char::is_control)
}
fn median(a: &mut [i64]) -> i64 {
    a.sort_unstable();
    let n = a.len();
    if n % 2 == 1 {
        a[n / 2]
    } else {
        a[n / 2 - 1] + (a[n / 2] - a[n / 2 - 1]) / 2
    }
}
fn source_valid(s: &Source) -> bool {
    let [a, b] = s.local_x_direction;
    let [c, d] = s.local_y_direction;
    hash(&s.source_sha256)
        && hash(&s.ground_sha256)
        && hash(&s.footprint_sha256)
        && text(&s.source_label, 256)
        && text(&s.vertical_datum, 64)
        && text(&s.transform_label, 256)
        && s.origin_lambert93_m
            .iter()
            .all(|x| x.is_finite() && x.abs() < 1e8)
        && (a * a + b * b - 1.).abs() < 1e-8
        && (c * c + d * d - 1.).abs() < 1e-8
        && (a * c + b * d).abs() < 1e-8
        && (a * d - b * c - 1.).abs() < 1e-8
}
/// Decompose a connected finite cell set into disjoint horizontal-run
/// rectangles, merging only identical runs on adjacent rows. The union
/// equals the supplied selected cells, not their rectangular hull.
pub(crate) fn rectangles(cells: &[usize], w: usize) -> Vec<[usize; 4]> {
    let mut rows: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for &i in cells {
        rows.entry(i / w).or_default().push(i % w);
    }
    let mut active: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let mut out = Vec::new();
    let last = *rows.keys().last().unwrap();
    for y in *rows.keys().next().unwrap()..=last {
        let mut runs: Vec<(usize, usize)> = Vec::new();
        if let Some(xs) = rows.get_mut(&y) {
            xs.sort_unstable();
            for &x in xs.iter() {
                if let Some((_, e)) = runs.last_mut() {
                    if *e == x {
                        *e = x + 1;
                        continue;
                    }
                }
                runs.push((x, x + 1));
            }
        }
        let mut next = BTreeMap::new();
        for run in runs {
            next.insert(run, active.remove(&run).unwrap_or(y));
        }
        for ((l, r), start) in active {
            out.push([l, start, r, y]);
        }
        active = next;
    }
    for ((l, r), start) in active {
        out.push([l, start, r, last + 1]);
    }
    out.sort_unstable();
    out
}
pub fn review_roof_grid(bytes: &[u8]) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_ROOF_GRID_BYTES)
        .map_err(|_| bad("strict roof grid JSON required"))?;
    if !v.is_object() || !v["source"].is_object() || !v["surface_mm"].is_array() {
        return Err(bad("named roof grid fields required"));
    }
    let g: Grid = serde_json::from_value(v).map_err(|_| bad("invalid roof grid fields"))?;
    let n = g
        .width
        .checked_mul(g.height)
        .ok_or_else(|| bad("grid overflow"))?;
    if g.schema != "tomoai.roof-grid/1"
        || !source_valid(&g.source)
        || g.width == 0
        || g.height == 0
        || n > MAX_CELLS
        || g.surface_mm.len() != n
        || !(125..=2000).contains(&g.cell_mm)
        || g.cell_mm % 125 != 0
        || !(4..=1024).contains(&g.min_patch_cells)
        || !(500..=10000).contains(&g.threshold_above_median_mm)
        || !(500..=5000).contains(&g.band_mm)
    {
        return Err(bad("roof grid limits or coordinate source invalid"));
    }
    if g.surface_mm
        .iter()
        .flatten()
        .any(|v| v.unsigned_abs() > 10_000_000)
    {
        return Err(bad("surface height out of range"));
    }
    let mut valid = g.surface_mm.iter().flatten().copied().collect::<Vec<_>>();
    if valid.len() < g.min_patch_cells {
        return Err(bad("insufficient observed cells"));
    }
    let base = median(&mut valid);
    let band = |i: usize| {
        g.surface_mm[i].and_then(|h| {
            (h - base >= g.threshold_above_median_mm).then_some((h - base) / g.band_mm)
        })
    };
    let mut seen = vec![false; n];
    let mut patches = Vec::new();
    let (mut selected, mut excluded) = (0usize, 0usize);
    for i in 0..n {
        let Some(b) = band(i) else { continue };
        if seen[i] {
            continue;
        }
        seen[i] = true;
        let mut cells = Vec::new();
        let mut q = VecDeque::from([i]);
        while let Some(k) = q.pop_front() {
            cells.push(k);
            let x = k % g.width;
            let y = k / g.width;
            let next = [
                if x > 0 { Some(k - 1) } else { None },
                if x + 1 < g.width { Some(k + 1) } else { None },
                if y > 0 { Some(k - g.width) } else { None },
                if y + 1 < g.height {
                    Some(k + g.width)
                } else {
                    None
                },
            ];
            for p in next.into_iter().flatten() {
                if !seen[p] && band(p) == Some(b) {
                    seen[p] = true;
                    q.push_back(p);
                }
            }
        }
        if cells.len() < g.min_patch_cells {
            excluded += cells.len();
            continue;
        }
        selected += cells.len();
        let mut z = cells
            .iter()
            .map(|&i| g.surface_mm[i].unwrap())
            .collect::<Vec<_>>();
        let med = median(&mut z);
        let rect = rectangles(&cells, g.width);
        let area = rect
            .iter()
            .map(|r| (r[2] - r[0]) * (r[3] - r[1]))
            .sum::<usize>();
        if area != cells.len() {
            return Err(bad("cell partition mismatch"));
        }
        let bbox = [
            rect.iter().map(|r| r[0]).min().unwrap(),
            rect.iter().map(|r| r[1]).min().unwrap(),
            rect.iter().map(|r| r[2]).max().unwrap(),
            rect.iter().map(|r| r[3]).max().unwrap(),
        ];
        patches.push(Patch {
            id: format!("surface-{:03}", patches.len()),
            band: b,
            cells: cells.len(),
            min_mm: z[0],
            median_mm: med,
            max_mm: *z.last().unwrap(),
            bounds_cells: bbox,
            rectangles: rect,
        });
    }
    let nrect = patches.iter().map(|p| p.rectangles.len()).sum::<usize>();
    let digest: String = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let mut assembly = None;
    // Above limit is evidence-only, never silently select a preferred subset.
    if nrect > 0 && nrect <= MAX_RECTANGLES {
        let mut fam = Vec::new();
        for p in &patches {
            for (i, r) in p.rectangles.iter().enumerate() {
                let z = p.median_mm - base;
                fam.push(json!({"key":format!("{}-rect-{i:03}",p.id),"role":"roof","origin_mm":[r[0] as i64*g.cell_mm,r[1] as i64*g.cell_mm,0],
    "shape":{"kind":"box","size_mm":[(r[2]-r[0]) as i64*g.cell_mm,(r[3]-r[1]) as i64*g.cell_mm,z]},
    "repeats":[],"claims":["surface-input","grid-concept"],"appearance_hint":"neutral"}));
            }
        }
        let req = json!({"schema":"tomoai.arch-assembly/2","coordinate_policy":"integer_mm_to_binary64_m","destination":"new_isolated_checkpoint","claims":[
    {"id":"surface-input","basis":"reported","reference":format!("Supplied grid SHA256 {digest}"),"statement":"Declared derived sampled surface grid, source hash binding is not authority or survey verification."},
    {"id":"grid-concept","basis":"explicit_concept_assumption","reference":"Raised surface grid policy, not building component recognition","statement":"Rectangular runs preserve selected cell footprints; each patch uses median height above global supplied-mask median. Candidate vertical faces and occupied interior are assumptions."}
   ],"families":fam});
        assembly = Some(prepare_assembly(req.to_string().as_bytes())?);
    }
    Ok(
        json!({"schema":"tomoai.roof-grid-review/1","source":g.source,"input_sha256":digest,"valid_cells":valid.len(),"unknown_cells":n-valid.len(),
  "baseline_mm":base,"candidate_cells":selected,"small_patch_excluded_cells":excluded,"rectangles":nrect,"patches":patches,
  "assembly":assembly,"assembly_state":if nrect==0{"no_raised_patch"}else if nrect>MAX_RECTANGLES{"evidence_only_rectangle_cap"}else{"isolated_candidate_only"},
  "actual_geometry_generated":false,"execution_authorized":false,"requires_user_confirmation":true,"source_bytes_verified":false,"observed_surface_not_semantic_roof_objects":true}),
    )
}

pub fn roof_grid_schema() -> Value {
    fn closed(p: Value) -> Value {
        let required = p.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        json!({"type":"object","properties":p,"required":required,"additionalProperties":false})
    }
    let sha = json!({"type":"string","pattern":"^[a-f0-9]{64}$"});
    let txt = json!({"type":"string","minLength":1,"maxLength":256});
    let xy = json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}});
    let source = closed(
        json!({"source_sha256":sha,"ground_sha256":sha,"footprint_sha256":sha,"source_label":txt,"vertical_datum":txt,"transform_label":txt,"origin_lambert93_m":xy,"local_x_direction":xy,"local_y_direction":xy}),
    );
    closed(
        json!({"schema":{"const":"tomoai.roof-grid/1"},"source":source,"width":{"type":"integer","minimum":1,"maximum":200000},"height":{"type":"integer","minimum":1,"maximum":200000},
  "cell_mm":{"type":"integer","minimum":125,"maximum":2000,"multipleOf":125},
  "surface_mm":{"type":"array","maxItems":200000,"items":{"type":["integer","null"]}},
  "min_patch_cells":{"type":"integer","minimum":4,"maximum":1024},"threshold_above_median_mm":{"type":"integer","minimum":500,"maximum":10000},"band_mm":{"type":"integer","minimum":500,"maximum":5000}}),
    )
}
