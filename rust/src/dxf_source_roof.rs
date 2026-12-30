use crate::{
    component_layout_analytic::prepare_analytic_component_layout,
    dxf_prepared_pages::{PreparedDxfPagePin, PreparedDxfPages},
    dxf_sheet_registration::{load_inventory, InventoryPin},
    reference_runner::{digest_file, read_checkpoint, run_agent_draft},
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
type Q = [i64; 2];
type Edge = (Q, Q, Value);
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn read(p: &Path, pin: &str) -> Result<Value> {
    if digest_file(p, 128 * 1024 * 1024)? != pin {
        return Err(bad("roof source pin differs"));
    }
    serde_json::from_slice(&fs::read(p).map_err(|_| bad("roof source read"))?)
        .map_err(|_| bad("roof source JSON"))
}
fn save(p: &Path, v: &Value) -> Result<()> {
    fs::write(
        p,
        serde_json::to_vec(v).map_err(|_| bad("roof receipt encoding"))?,
    )
    .map_err(|_| bad("roof receipt write"))
}
fn arr(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn st(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| bad("roof source string"))
}
fn finite(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}
fn xy(v: &Value) -> Option<[f64; 2]> {
    Some([finite(&v["x"])?, finite(&v["y"])?])
}
fn label_xy(v: &Value) -> Option<[f64; 2]> {
    Some([finite(&v[0])?, finite(&v[1])?])
}
struct Chart {
    bounds: [f64; 4],
    mat: [[f64; 2]; 2],
    trans: [f64; 2],
}
impl Chart {
    fn new(v: &Value) -> Result<Self> {
        let m = &v["comparison"]["nominal_mapping"];
        if m.is_null() {
            return Err(bad("roof nominal chart missing"));
        }
        Ok(Self {
            bounds: serde_json::from_value(v["grid_bounds_xy_m"].clone())
                .map_err(|_| bad("roof scope bounds"))?,
            mat: serde_json::from_value(m["linear_matrix"].clone())
                .map_err(|_| bad("roof map matrix"))?,
            trans: serde_json::from_value(m["translation_m"].clone())
                .map_err(|_| bad("roof map translation"))?,
        })
    }
    fn inside(&self, p: [f64; 2]) -> bool {
        let margin = 2.;
        self.bounds[0] - margin <= p[0]
            && p[0] <= self.bounds[2] + margin
            && self.bounds[1] - margin <= p[1]
            && p[1] <= self.bounds[3] + margin
    }
    fn world(&self, p: [f64; 2]) -> Q {
        std::array::from_fn(|i| {
            ((self.mat[i][0] * p[0] + self.mat[i][1] * p[1] + self.trans[i]) * 1000.).round() as i64
        })
    }
}
fn actual_scope<'a>(reg: &'a Value, p: &InventoryPin, structure: bool) -> Result<&'a Value> {
    let rows: Vec<_> = arr(&reg["source_sheet_comparisons"])
        .filter(|r| {
            r["source_id"] == p.source_id
                && r["source_sha256"] == p.source_sha256
                && r["inventory_sha256"] == p.inventory_sha256
                && !r["comparison"]["nominal_mapping"].is_null()
                && arr(&r["title_candidates"]).any(|t| {
                    let s = t["raw_text"].as_str().unwrap_or("");
                    (s.contains("屋顶")
                        || s.contains("屋面")
                        || s.to_ascii_lowercase().contains("roof"))
                        && if structure {
                            (s.contains("结构平面布置")
                                || s.to_ascii_lowercase().contains("structural roof plan"))
                                && !s.contains("详对应")
                        } else {
                            (s.contains("平面图") || s.to_ascii_lowercase().contains("roof plan"))
                                && !s.contains("平面图中")
                                && s.len() < 100
                        }
                })
        })
        .collect();
    if rows.len() != 1 {
        return Err(bad("unique registered roof plan scope unavailable"));
    }
    Ok(rows[0])
}
fn pages(
    p: &InventoryPin,
    inv: &Value,
    native: &Path,
    pin: &str,
) -> Result<std::sync::Arc<PreparedDxfPages>> {
    let (native, pin) = match (&p.source_native, &p.source_native_sha256) {
        (Some(path), Some(sha)) => (path.as_path(), sha.as_str()),
        (None, None) => (native, pin),
        _ => return Err(bad("roof source carrier path and SHA must be paired")),
    };
    PreparedDxfPages::load(
        serde_json::from_value::<PreparedDxfPagePin>(inv["prepared_pages"].clone())
            .map_err(|_| bad("roof prepared cache"))?,
        &p.drawing,
        &p.source_sha256,
        native,
        pin,
        p.unit_assumption.as_deref(),
    )
}
fn area(r: &[Q]) -> i128 {
    r.iter()
        .zip(r.iter().cycle().skip(1))
        .map(|(a, b)| a[0] as i128 * b[1] as i128 - a[1] as i128 * b[0] as i128)
        .sum()
}
fn cross(a: Q, b: Q, c: Q) -> i128 {
    (b[0] - a[0]) as i128 * (c[1] - a[1]) as i128 - (b[1] - a[1]) as i128 * (c[0] - a[0]) as i128
}
fn point_in(r: &[Q], p: Q) -> bool {
    let mut inside = false;
    for (a, b) in r.iter().zip(r.iter().cycle().skip(1)) {
        if (a[1] > p[1]) != (b[1] > p[1])
            && ((p[0] as f64)
                < (b[0] - a[0]) as f64 * (p[1] - a[1]) as f64 / (b[1] - a[1]) as f64 + a[0] as f64)
        {
            inside = !inside
        }
    }
    inside
}
fn bary(a: Q, b: Q, c: Q, v: Q) -> Option<[f64; 3]> {
    let det = cross(a, b, c) as f64;
    if det.abs() < 1. {
        return None;
    }
    Some([
        cross(v, b, c) as f64 / det,
        cross(a, v, c) as f64 / det,
        cross(a, b, v) as f64 / det,
    ])
}
fn solve(a: &[Vec<f64>], y: &[f64], n: usize) -> Result<Vec<f64>> {
    let mut m = vec![vec![0.; n + 1]; n];
    for (r, b) in a.iter().zip(y) {
        for i in 0..n {
            for j in 0..n {
                m[i][j] += r[i] * r[j]
            }
            m[i][n] += r[i] * b
        }
    }
    for i in 0..n {
        let best = (i..n)
            .max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs()))
            .unwrap();
        m.swap(i, best);
        let q = m[i][i];
        if q.abs() < 1e-9 {
            return Err(bad("source roof elevations underdetermined"));
        }
        for j in i..=n {
            m[i][j] /= q
        }
        for j in 0..n {
            if j == i {
                continue;
            }
            let f = m[j][i];
            for k in i..=n {
                m[j][k] -= f * m[i][k]
            }
        }
    }
    Ok(m.into_iter().map(|r| r[n]).collect())
}
fn residual(a: &[Vec<f64>], y: &[f64], z: &[f64]) -> f64 {
    a.iter()
        .zip(y)
        .map(|(r, v)| (r.iter().zip(z).map(|(x, z)| x * z).sum::<f64>() - v).abs())
        .fold(0., f64::max)
}
fn triangles(r: &[Q]) -> Result<Vec<Vec<Q>>> {
    let mut rem = r.to_vec();
    let mut out = vec![];
    while rem.len() > 3 {
        let len = rem.len();
        let mut ear = None;
        for i in 0..len {
            let a = rem[(i + len - 1) % len];
            let b = rem[i];
            let c = rem[(i + 1) % len];
            if cross(a, b, c) <= 0 {
                continue;
            }
            if rem.iter().any(|p| {
                *p != a
                    && *p != b
                    && *p != c
                    && cross(a, b, *p) >= 0
                    && cross(b, c, *p) >= 0
                    && cross(c, a, *p) >= 0
            }) {
                continue;
            }
            ear = Some((i, vec![a, b, c]));
            break;
        }
        let (i, t) =
            ear.ok_or_else(|| bad("source roof face cannot triangulate without cutting boundary"))?;
        out.push(t);
        rem.remove(i);
    }
    out.push(rem);
    Ok(out)
}
fn digits_after(s: &str, needle: &str) -> Option<i64> {
    let p = s.find(needle)? + needle.len();
    let t =
        s[p..].trim_start_matches(|c: char| c.is_whitespace() || c == '=' || c == '：' || c == ':');
    let d: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
    (!d.is_empty()).then(|| d.parse().ok()).flatten()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    architecture: InventoryPin,
    structure: Option<InventoryPin>,
    registration: PathBuf,
    registration_sha256: String,
    native: PathBuf,
    native_sha256: String,
    out: PathBuf,
    adjustable_default_vertical_thickness_mm: i64,
}
pub fn run_roof_request(raw: &[u8]) -> Result<Value> {
    let req: Request = serde_json::from_slice(raw).map_err(|_| bad("roof source request"))?;
    if req.schema != "tomoai.dxf-source-roof-draft-request/1"
        || req.adjustable_default_vertical_thickness_mm <= 0
    {
        return Err(bad("roof request schema"));
    }
    let reg = read(&req.registration, &req.registration_sha256)?;
    let inv = load_inventory(&req.architecture, &req.native, &req.native_sha256)?;
    let scope = actual_scope(&reg, &req.architecture, false)?;
    let chart = Chart::new(scope)?;
    let mut es = Vec::<Edge>::new();
    let mut refs = BTreeMap::new();
    for row in arr(&inv["semantic_records"]) {
        let r = &row["source_record_reference"];
        let layer = r["layer"].as_str().unwrap_or("").to_ascii_uppercase();
        if layer.contains("ELEV") {
            if let Some(i) = r["record"].as_u64() {
                refs.insert(i, r.clone());
            }
        }
        if !(layer.contains("ROOF") || layer.contains("屋面") || layer.contains("屋顶"))
            || r["entity_kind"] != "LINE"
        {
            continue;
        }
        for s in arr(&row["actual_native_segments"]) {
            let c = &s["curve"];
            if c["kind"] != "line" {
                continue;
            }
            let (Some(a), Some(b)) = (xy(&c["start"]), xy(&c["end"])) else {
                continue;
            };
            if chart.inside(a) && chart.inside(b) {
                let (a, b) = (chart.world(a), chart.world(b));
                if a != b {
                    es.push((
                        a,
                        b,
                        json!({"source_record_reference":r,"native_segment":s}),
                    ))
                }
            }
        }
    }
    let mut adj = BTreeMap::<Q, BTreeSet<Q>>::new();
    for (a, b, _) in &es {
        adj.entry(*a).or_default().insert(*b);
        adj.entry(*b).or_default().insert(*a);
    }
    let mut unseen: BTreeSet<_> = adj.keys().copied().collect();
    let mut groups = vec![];
    while let Some(a) = unseen.pop_first() {
        let mut c = BTreeSet::from([a]);
        let mut work = vec![a];
        while let Some(v) = work.pop() {
            for p in &adj[&v] {
                if c.insert(*p) {
                    unseen.remove(p);
                    work.push(*p)
                }
            }
        }
        groups.push(c)
    }
    groups.sort_by_key(|g| std::cmp::Reverse(g.len()));
    let group = groups.first().ok_or_else(|| bad("roof graph absent"))?;
    if group.len() < 3
        || groups.get(1).is_some_and(|g| g.len() == group.len())
        || group.iter().any(|p| adj[p].len() < 2)
    {
        return Err(bad("ambiguous or open roof line graph"));
    }
    es.retain(|(a, b, _)| group.contains(a) && group.contains(b));
    let mut angles: BTreeMap<Q, Vec<Q>> = BTreeMap::new();
    for p in group {
        let mut q = adj[p].iter().copied().collect::<Vec<_>>();
        q.sort_by(|a, b| {
            ((a[1] - p[1]) as f64)
                .atan2((a[0] - p[0]) as f64)
                .total_cmp(&((b[1] - p[1]) as f64).atan2((b[0] - p[0]) as f64))
        });
        angles.insert(*p, q);
    }
    let mut used = BTreeSet::new();
    let mut faces = vec![];
    for a in group {
        for b in &adj[a] {
            if used.contains(&(*a, *b)) {
                continue;
            }
            let mut ring = vec![];
            let (mut u, mut v) = (*a, *b);
            while used.insert((u, v)) {
                ring.push(u);
                let q = &angles[&v];
                let i = q.iter().position(|x| *x == u).unwrap();
                let w = q[(i + q.len() - 1) % q.len()];
                u = v;
                v = w;
            }
            if u != *a || v != *b {
                return Err(bad("roof graph has inconsistent face traversal"));
            }
            if area(&ring) > 0 {
                faces.push(ring)
            }
        }
    }
    if faces.is_empty() {
        return Err(bad("roof closed faces absent"));
    }
    let pg = pages(&req.architecture, &inv, &req.native, &req.native_sha256)?;
    let mut mk = Vec::<Edge>::new();
    for page in pg.geometry_pages()? {
        let (item, p) = page?;
        for r in arr(&p["report"]["curves"]) {
            let Some(id) = r["source_record"].as_u64() else {
                continue;
            };
            let Some(refv) = refs.get(&id) else { continue };
            let c = &r["curve"];
            if c["kind"] != "line" {
                continue;
            }
            let (Some(a), Some(b)) = (xy(&c["start"]), xy(&c["end"])) else {
                continue;
            };
            if chart.inside(a) && chart.inside(b) {
                mk.push((chart.world(a),chart.world(b),json!({"source_record_reference":refv,"native_curve_receipt_sha256":item["sha256"],"native_curve":r})))
            }
        }
    }
    let mut labels = vec![];
    for p in pg.label_pages()? {
        let (item, p) = p?;
        for r in arr(&p["rows"]) {
            let Some(x) = label_xy(&r["nominal_world_anchor_metres"]) else {
                continue;
            };
            let s = r["display_text"].as_str().unwrap_or("").trim();
            let Ok(z) = s.parse::<f64>() else { continue };
            if !z.is_finite()
                || !s.contains('.')
                || !chart.inside(x)
                || s.split('.').last().unwrap_or("").len() != 3
            {
                continue;
            }
            labels.push((
                chart.world(x),
                z * 1000.,
                json!({"native_label_receipt_sha256":item["sha256"],"native_row":r}),
            ));
        }
    }
    let mut ma = BTreeMap::<Q, Vec<(Q, Value)>>::new();
    for (a, b, r) in &mk {
        ma.entry(*a).or_default().push((*b, r.clone()));
        ma.entry(*b).or_default().push((*a, r.clone()));
    }
    let verts: Vec<_> = group.iter().copied().collect();
    let idx: BTreeMap<_, _> = verts.iter().enumerate().map(|(i, v)| (*v, i)).collect();
    let mut a = vec![];
    let mut y = vec![];
    let mut marker_proofs = vec![];
    for (tip, ls) in &ma {
        if ls.len() != 2 {
            continue;
        }
        let (mut b, mut c) = (ls[0].0, ls[1].0);
        if b > c {
            std::mem::swap(&mut b, &mut c)
        }
        if b[1] != c[1] || b[1] == tip[1] || b[0] >= tip[0] || c[0] <= tip[0] {
            continue;
        }
        let base: Vec<_> = mk
            .iter()
            .filter(|(u, v, _)| {
                u[1] == b[1] && v[1] == b[1] && u[0].min(v[0]) <= b[0] && u[0].max(v[0]) >= c[0]
            })
            .collect();
        if base.len() != 1 {
            continue;
        }
        let (u, v, br) = base[0];
        let span = (b[1] - tip[1]).abs().max(100);
        let ll: Vec<_> = labels
            .iter()
            .filter(|(p, _, _)| {
                u[0].min(v[0]) - 50 <= p[0]
                    && p[0] <= u[0].max(v[0]) + 50
                    && p[1] > b[1]
                    && p[1] - b[1] < span
            })
            .collect();
        if ll.len() != 1 {
            continue;
        }
        let mut hits = vec![];
        for (u, v, r) in &es {
            let dx = (v[0] - u[0]) as f64;
            let dy = (v[1] - u[1]) as f64;
            let t =
                ((tip[0] - u[0]) as f64 * dx + (tip[1] - u[1]) as f64 * dy) / (dx * dx + dy * dy);
            if (0.0..=1.0).contains(&t)
                && ((tip[0] - u[0]) as f64 * dy - (tip[1] - u[1]) as f64 * dx).abs() / dx.hypot(dy)
                    <= 1.
            {
                hits.push((u, v, r, t))
            }
        }
        if hits.len() != 1 {
            continue;
        }
        let (u, v, r, t) = hits[0];
        let mut row = vec![0.; verts.len()];
        row[idx[u]] = 1. - t;
        row[idx[v]] = t;
        a.push(row);
        y.push(ll[0].1);
        marker_proofs.push(json!({"registered_marker_tip_mm":tip,"elevation_mm":ll[0].1,"actual_label":ll[0].2,"actual_diagonal_legs":ls,"actual_baseline":br,"actual_roof_edge":r,"edge_fraction":t}));
    }
    for f in &faces {
        let basis = (0..f.len())
            .flat_map(|i| {
                (i + 1..f.len()).flat_map(move |j| (j + 1..f.len()).map(move |k| (i, j, k)))
            })
            .find_map(|(i, j, k)| (cross(f[i], f[j], f[k]) != 0).then_some([f[i], f[j], f[k]]))
            .ok_or_else(|| bad("roof face degenerate"))?;
        for v in f {
            if basis.contains(v) {
                continue;
            }
            let q = bary(basis[0], basis[1], basis[2], *v).unwrap();
            let mut row = vec![0.; verts.len()];
            row[idx[v]] = 1.;
            for (i, p) in basis.iter().enumerate() {
                row[idx[p]] -= q[i]
            }
            a.push(row);
            y.push(0.)
        }
    }
    let z = solve(&a, &y, verts.len())?;
    let fit = residual(&a, &y, &z);
    let zi: Vec<f64> = z.iter().map(|x| x.round()).collect();
    let rounded = residual(&a, &y, &zi);
    if fit > 1. || rounded > 2. {
        return Err(bad(
            "roof source marker and plane constraints disagree beyond nominal millimetre chart",
        ));
    }
    let mut local_depths = vec![];
    let mut defaults = vec![];
    if let Some(p) = &req.structure {
        let inv = load_inventory(p, &req.native, &req.native_sha256)?;
        let s = actual_scope(&reg, p, true)?;
        let c = Chart::new(s)?;
        let pg = pages(p, &inv, &req.native, &req.native_sha256)?;
        for page in pg.label_pages()? {
            let (item, page) = page?;
            for row in arr(&page["rows"]) {
                let t = row["display_text"]
                    .as_str()
                    .unwrap_or("")
                    .replace(' ', "")
                    .to_ascii_lowercase();
                let refv = json!({"native_label_receipt_sha256":item["sha256"],"native_row":row});
                if let Some(x) = label_xy(&row["nominal_world_anchor_metres"]) {
                    if c.inside(x) {
                        if let Some(d) = digits_after(&t, "h=") {
                            if t.starts_with("h=") && d > 0 {
                                local_depths.push((c.world(x), d, refv.clone()));
                            }
                        }
                    }
                }
                if t.contains("未注明板厚") || t.contains("unmarkedslabthickness") {
                    if let Some(d) =
                        digits_after(&t, "均为").or_else(|| digits_after(&t, "thickness"))
                    {
                        if d > 0 {
                            defaults.push((d, refv));
                        }
                    }
                }
            }
        }
    }
    let ds: BTreeSet<i64> = defaults.iter().map(|(d, _)| *d).collect();
    let default = if ds.len() == 1 {
        *ds.first().unwrap()
    } else {
        req.adjustable_default_vertical_thickness_mm
    };
    fs::create_dir(&req.out).map_err(|_| bad("fresh roof output"))?;
    let mut protos = vec![];
    let mut instances = vec![];
    let mut rows = vec![];
    let level = zi.iter().copied().fold(f64::INFINITY, f64::min) as i64;
    for (i, f) in faces.iter().enumerate() {
        let local: Vec<_> = local_depths
            .iter()
            .filter(|(p, _, _)| point_in(f, *p))
            .collect();
        let vals: BTreeSet<_> = local.iter().map(|(_, d, _)| *d).collect();
        let depth = if vals.len() == 1 {
            *vals.first().unwrap()
        } else {
            default
        };
        let minxy = std::array::from_fn::<_, 2, _>(|k| f.iter().map(|p| p[k]).min().unwrap());
        let maxxy = std::array::from_fn::<_, 2, _>(|k| f.iter().map(|p| p[k]).max().unwrap());
        let minz = f.iter().map(|p| zi[idx[p]] as i64).min().unwrap();
        let maxz = f.iter().map(|p| zi[idx[p]] as i64).max().unwrap();
        let base = [minxy[0], minxy[1], minz];
        let key = format!("roof-{}", i + 1);
        let mut parts = vec![];
        // Exact integral plane check; only source rounding residual requires shared-edge subpanels.
        let tri = triangles(f)?;
        let basis = &tri[0];
        let planar = f.iter().all(|v| {
            let q = bary(basis[0], basis[1], basis[2], *v).unwrap();
            (q.iter()
                .zip(basis)
                .map(|(q, p)| q * zi[idx[p]])
                .sum::<f64>()
                - zi[idx[v]])
                .abs()
                < 1e-7
        });
        let rings = if planar { vec![f.clone()] } else { tri };
        for (j, r) in rings.iter().enumerate() {
            let basis = (0..r.len())
                .flat_map(|u| {
                    (u + 1..r.len()).flat_map(move |v| (v + 1..r.len()).map(move |w| (u, v, w)))
                })
                .find_map(|(u, v, w)| (cross(r[u], r[v], r[w]) != 0).then_some([r[u], r[v], r[w]]))
                .unwrap();
            let lo = std::array::from_fn::<_, 2, _>(|k| r.iter().map(|p| p[k]).min().unwrap());
            let origin = [lo[0] - base[0], lo[1] - base[1], 0];
            parts.push(json!({"key":format!("slope-{}",j+1),"role":"roof","material":"nominal","repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Actual registered roof face and solved source elevation markers; shared nominal millimetre vertices. Thickness vertical concept.","shape":{"kind":"planar_plate_prism","origin_mm":origin,"profile":{"outer_mm":r.iter().map(|p|[p[0]-lo[0],p[1]-lo[1]]).collect::<Vec<_>>(),"holes_mm":[]},"depth_mm":depth,"top_plane_mm":basis.map(|p|[p[0]-lo[0],p[1]-lo[1],zi[idx[&p]] as i64-base[2]])}}));
        }
        protos.push(json!({"key":key,"local_min_mm":[0,0,-depth],"extent_mm":[maxxy[0]-minxy[0],maxxy[1]-minxy[1],maxz-minz+depth],"parts":parts,"protected_voids":[]}));
        instances.push(json!({"key":key,"prototype":key,"group":"roof-level","origin_mm":base}));
        let erefs: Vec<_> = es
            .iter()
            .filter(|(u, v, _)| {
                f.iter()
                    .zip(f.iter().cycle().skip(1))
                    .any(|(a, b)| (a == u && b == v) || (a == v && b == u))
            })
            .map(|(_, _, r)| r.clone())
            .collect();
        let id = crate::agent_loop::hash(
            &serde_json::to_vec(&json!([
                "source-roof-face",
                req.architecture.source_sha256,
                scope["sheet_grid_candidate_id"],
                f
            ]))
            .unwrap(),
        );
        rows.push(json!({"component_id":id,"class":"roof","source_id":req.architecture.source_id,"source_scope_id":scope["sheet_grid_candidate_id"],"source_segment_references":erefs.iter().map(|r|r["source_record_reference"].clone()).collect::<Vec<_>>(),"geometry_basis":"actual_roof_plan_halfedge_face_and_source_elevation_marker_constraints","source_roof_edge_evidence":erefs,"native_instance_key":key,"native_prototype_key":key,"nominal_world_bounds_mm":[[minxy[0],minxy[1],minz-depth],[maxxy[0],maxxy[1],maxz]],"actual_material_boxes_mm":[],"native_part_count":rings.len(),"ifc_geometry_profile":"planar_facets","level_group":"roof-level","nominal_level_elevation_mm":level,"vertical_dimension_basis":"source_elevation_markers_and_explicit_vertical_thickness_concept","local_thickness_source_evidence":local,"default_thickness_source_evidence":defaults,"vertical_thickness_mm":depth,"normal_thickness_verified":false,"shared_nominal_vertices_mm":f.iter().map(|p|[p[0],p[1],zi[idx[p]] as i64]).collect::<Vec<_>>(),"semantic_verified":false,"nominal_subpanels_due_to_source_rounding":!planar}));
    }
    let col = req.out.join("source-roof-binding.json");
    save(
        &col,
        &json!({"registration_path":req.registration,"registration_sha256":req.registration_sha256,"architecture":req.architecture,"structure":req.structure,"marker_proofs":marker_proofs,"source_graph_vertices_mm":verts,"source_graph_edges":es,"source_elevation_fit_residual_mm":fit,"rounded_nominal_plane_residual_mm":rounded,"solved_source_elevations_mm":z,"nominal_shared_vertex_elevations_mm":zi,"nominal_components":rows}),
    )?;
    let pin = digest_file(&col, 128 * 1024 * 1024)?;
    let layout = json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":format!("rf-{}",&pin[..10]),"evidence":{"kind":"explicit_concept"},"materials":[{"key":"nominal","rgb":[180,180,180]}],"prototypes":protos,"instances":instances});
    save(&req.out.join("source-bound-layout.json"), &layout)?;
    let plan = prepare_analytic_component_layout(&serde_json::to_vec(&layout).unwrap())?;
    let native = run_agent_draft(
        &plan,
        &json!({"kind":"source_bound_roof_plan_and_elevation_markers","source_evidence":{"source_collection_sha256":pin}}),
        &req.native,
        &req.native_sha256,
        &req.out.join("native"),
    )?;
    let cp_path = req.out.join("native/document/master.checkpoint.json");
    let cp_pin = digest_file(
        &cp_path,
        crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
    )?;
    let cp = read_checkpoint(&cp_path, &cp_pin)?;
    let graph = cp["edits"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .rev()
                .find_map(|e| e.get("document").filter(|d| d.is_object()))
        })
        .ok_or_else(|| bad("roof native graph"))?;
    if native["native_document"]["native_graph_verified"] != true
        || native["native_document"]["native_checkpoint_sha256"] != cp_pin
        || native["actual_occurrence_bounds_checked"]
            != rows
                .iter()
                .map(|r| r["native_part_count"].as_u64().unwrap_or(0))
                .sum::<u64>()
    {
        return Err(bad("roof native material count"));
    }
    for c in &mut rows {
        let i = arr(&graph["instances"])
            .find(|i| i["name"] == c["native_instance_key"])
            .ok_or_else(|| bad("roof instance"))?;
        let d = arr(&graph["definitions"])
            .find(|d| d["id"] == i["definition"])
            .ok_or_else(|| bad("roof definition"))?;
        let mut occ = vec![];
        for m in arr(&d["members"]) {
            let o = arr(&graph["objects"])
                .find(|o| o["id"] == *m)
                .ok_or_else(|| bad("roof native object"))?;
            let e = &o["geometry"]["entity"];
            let a: Value =
                serde_json::from_str(st(&e["archive"])?).map_err(|_| bad("roof archive"))?;
            if e["kind"] != "body" || a["schema"] != "tomo.brep/2" {
                return Err(bad("roof native body"));
            }
            occ.push(json!({"source_body_id":a["id"],"object_id":o["id"],"instance_path":[i["id"]],"definition_id":d["id"],"metre_transform":i["metre_transform"],"logical_part_role":"material_part"}));
        }
        if occ.len() as u64 != c["native_part_count"].as_u64().unwrap_or(0) {
            return Err(bad("roof native parts"));
        }
        c["native_occurrences"] = json!(occ);
        c["native_binding_verified"] = json!(true)
    }
    let result = json!({"schema":"tomoai.dxf-component-draft/1","source_collection":"source-roof-binding.json","source_collection_sha256":pin,"source_inventories":std::iter::once(&req.architecture).chain(req.structure.iter()).collect::<Vec<_>>(),"level_elevations_mm":[{"level_group":"roof-level","elevation_mm":level,"basis":"minimum_source_roof_eave_marker"}],"accepted_component_candidates":rows,"unresolved_component_candidates":[],"native_geometry_written":true,"native_checkpoint_sha256":cp_pin,"native_result":native,"source_elevation_fit_residual_mm":fit,"rounded_nominal_plane_residual_mm":rounded,"physical_registration_verified":false,"measurement_verified":false,"provider_calls":0});
    save(&req.out.join("component-draft.json"), &result)?;
    Ok(result)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ColumnRequest {
    schema: String,
    structure: InventoryPin,
    registration: PathBuf,
    registration_sha256: String,
    level_table: PathBuf,
    level_table_sha256: String,
    roof_draft: PathBuf,
    roof_draft_sha256: String,
    native: PathBuf,
    native_sha256: String,
    out: PathBuf,
    owner_nominal_level_mm: i64,
    #[serde(default)]
    receiving_beam_drafts: Vec<ReceivingBeamPin>,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct ReceivingBeamPin {
    path: PathBuf,
    sha256: String,
}

fn ordinal(s: &str) -> Option<u32> {
    let prefix = s.split("层板面").next()?;
    let number: String = prefix.chars().filter(|c| c.is_ascii_digit()).collect();
    if !number.is_empty() {
        return number.parse().ok();
    }
    let c = prefix.chars().last()?;
    ["一", "二", "三", "四", "五", "六", "七", "八", "九", "十"]
        .iter()
        .position(|x| x.chars().next() == Some(c))
        .map(|i| i as u32 + 1)
}
fn roof_column_span_ordinal(s: &str) -> Option<u32> {
    if s.contains("屋面") && s.contains("墙柱") && s.contains("板面") {
        return ordinal(s);
    }
    let lower = s.to_ascii_lowercase();
    if !(lower.contains("to roof") && lower.contains("column") && lower.contains("plan")) {
        return None;
    }
    let words: Vec<_> = lower.split_whitespace().collect();
    words.windows(2).find_map(|w| {
        if w[0] == "floor" {
            w[1].parse().ok()
        } else {
            None
        }
    })
}
fn point_on_or_in(r: &[Q], p: Q) -> bool {
    point_in(r, p)
        || r.iter().zip(r.iter().cycle().skip(1)).any(|(a, b)| {
            cross(*a, *b, p) == 0
                && (0..2).all(|i| a[i].min(b[i]) <= p[i] && p[i] <= a[i].max(b[i]))
        })
}
fn receiving_beams(
    req: &ColumnRequest,
    reg: &Value,
    inv: &Value,
) -> Result<Vec<([[i64; 3]; 2], i64, Value)>> {
    let mut out = Vec::new();
    for pin in &req.receiving_beam_drafts {
        let draft = read(&pin.path, &pin.sha256)?;
        let cp = pin
            .path
            .parent()
            .ok_or_else(|| bad("roof beam owner"))?
            .join("native/document/master.checkpoint.json");
        if draft["native_geometry_written"] != true
            || draft["native_result"]["native_document"]["native_graph_verified"] != true
            || digest_file(
                &cp,
                crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
            )? != st(&draft["native_checkpoint_sha256"])?
        {
            return Err(bad("actual receiving beam native pin"));
        }
        for beam in arr(&draft["accepted_component_candidates"]).filter(|c| {
            c["class"] == "beam"
                && c["source_id"] == req.structure.source_id
                && c["native_part_count"] == 1
                && c["native_binding_verified"] == true
        }) {
            let Some(bounds) = beam["actual_material_boxes_mm"]
                .as_array()
                .filter(|b| b.len() == 1)
                .and_then(|b| serde_json::from_value::<[[i64; 3]; 2]>(b[0].clone()).ok())
            else {
                continue;
            };
            if !arr(&beam["source_segment_references"])
                .all(|r| r["source_sha256"] == req.structure.source_sha256)
            {
                continue;
            }
            let Some(scope) = arr(&reg["source_sheet_comparisons"]).find(|r| {
                r["source_id"] == req.structure.source_id
                    && r["inventory_sha256"] == req.structure.inventory_sha256
                    && r["sheet_grid_candidate_id"] == beam["source_scope_id"]
                    && !r["comparison"]["nominal_mapping"].is_null()
            }) else {
                continue;
            };
            let chart = Chart::new(scope)?;
            for label in arr(&inv["native_label_evidence"]["labels"]) {
                let r = &label["native_row"];
                let Some(top) = crate::dxf_roof_receiving::explicit_upstand_top_mm(
                    r["display_text"].as_str().unwrap_or(""),
                ) else {
                    continue;
                };
                let Some(p) = label_xy(&r["nominal_world_anchor_metres"]) else {
                    continue;
                };
                if !chart.inside(p) {
                    continue;
                }
                let p = chart.world(p);
                if !(0..2).all(|i| bounds[0][i] <= p[i] && p[i] <= bounds[1][i])
                    || top != bounds[1][2]
                {
                    continue;
                }
                out.push((bounds,top,json!({"basis":"actual_local_explicit_upstand_top_and_cold_native_receiving_beam","source_label":label,"actual_beam_component_id":beam["component_id"],"actual_beam_native_occurrences":beam["native_occurrences"],"actual_beam_draft_sha256":pin.sha256,"native_material_bounds_mm":bounds,"source_chart_anchor_mm":p})));
            }
        }
    }
    Ok(out)
}
pub fn run_roof_columns_request(raw: &[u8]) -> Result<Value> {
    let req: ColumnRequest = serde_json::from_slice(raw).map_err(|_| bad("roof column request"))?;
    if req.schema != "tomoai.dxf-roof-column-draft-request/1" {
        return Err(bad("roof column request schema"));
    }
    let reg = read(&req.registration, &req.registration_sha256)?;
    let inv = load_inventory(&req.structure, &req.native, &req.native_sha256)?;
    let mut scopes = vec![];
    for r in arr(&reg["source_sheet_comparisons"]) {
        if r["source_id"] != req.structure.source_id
            || r["source_sha256"] != req.structure.source_sha256
            || r["inventory_sha256"] != req.structure.inventory_sha256
            || r["comparison"]["nominal_mapping"].is_null()
        {
            continue;
        }
        for t in arr(&r["title_candidates"]) {
            let s = t["raw_text"].as_str().unwrap_or("");
            if let Some(n) = roof_column_span_ordinal(s) {
                scopes.push((r, t, n));
                break;
            }
        }
    }
    if scopes.len() != 1 {
        return Err(bad("unique actual roof terminating column scope missing"));
    }
    let (scope, title, floor) = scopes[0];
    let chart = Chart::new(scope)?;
    let table = read(&req.level_table, &req.level_table_sha256)?;
    if table["native_sha256"] != inv["native_sha256"]
        || table["source_sha256"] != req.structure.source_sha256
        || table["inventory_sha256"] != req.structure.inventory_sha256
    {
        return Err(bad("roof column structural table pin"));
    }
    let key = format!("floor_{floor}");
    let row = arr(&table["consensus_level_rows"])
        .find(|r| r["level_key"] == key && r["state"] == "consistent_source_table_elevation")
        .ok_or_else(|| bad("source lower column datum unresolved"))?;
    let lower = (finite(&row["nominal_elevation_m"]).ok_or_else(|| bad("source lower datum"))?
        * 1000.)
        .round() as i64;
    let roof = read(&req.roof_draft, &req.roof_draft_sha256)?;
    let cp_path = req
        .roof_draft
        .parent()
        .ok_or_else(|| bad("roof draft owner"))?
        .join("native/document/master.checkpoint.json");
    if digest_file(
        &cp_path,
        crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
    )? != st(&roof["native_checkpoint_sha256"])?
        || roof["native_result"]["native_document"]["native_graph_verified"] != true
    {
        return Err(bad("roof source native checkpoint pin"));
    }
    let mut planes = vec![];
    for w in arr(&roof["native_result"]["analytic_occurrence_proof"]["actual_world_components"]) {
        let s = &w["shape"];
        if s["kind"] != "planar_plate_prism" {
            continue;
        }
        let o: [i64; 3] =
            serde_json::from_value(s["origin_mm"].clone()).map_err(|_| bad("roof world origin"))?;
        let ring: Vec<Q> = serde_json::from_value(s["profile"]["outer_mm"].clone())
            .map_err(|_| bad("roof world ring"))?;
        let q: [[i64; 3]; 3] = serde_json::from_value(s["top_plane_mm"].clone())
            .map_err(|_| bad("roof world top plane"))?;
        let r = ring
            .iter()
            .map(|p| [p[0] + o[0], p[1] + o[1]])
            .collect::<Vec<_>>();
        let basis = q.map(|p| [p[0] + o[0], p[1] + o[1]]);
        let z = q.map(|p| (p[2] + o[2]) as f64);
        planes.push((r, basis, z, w.clone()));
    }
    let receiving = receiving_beams(&req, &reg, &inv)?;
    let candidates =
        crate::dxf_semantic_inventory::scoped_component_candidates(&inv, chart.bounds, 0.0005)?;
    let mut rows = vec![];
    let mut pending = vec![];
    let mut protos = vec![];
    let mut instances = vec![];
    for c in arr(&candidates["connected_line_candidates"])
        .filter(|r| r["semantic_candidates"] == json!(["column"]))
    {
        let Ok(rect) = serde_json::from_value::<[[f64; 2]; 2]>(
            c["nominal_exact_cardinal_rectangle_xy_m"].clone(),
        ) else {
            pending.push(json!({"candidate":c,"reason":"non_cardinal_source_column_footprint"}));
            continue;
        };
        let a = chart.world(rect[0]);
        let b = chart.world(rect[1]);
        let lo = [a[0].min(b[0]), a[1].min(b[1])];
        let hi = [a[0].max(b[0]), a[1].max(b[1])];
        if lo[0] >= hi[0] || lo[1] >= hi[1] {
            continue;
        }
        let corners = [
            [lo[0], lo[1]],
            [hi[0], lo[1]],
            [hi[0], hi[1]],
            [lo[0], hi[1]],
        ];
        let mut elevations = vec![];
        let mut source_planes = vec![];
        let mut unknown = false;
        for p in corners {
            let mut at = vec![];
            for (r, b, z, w) in &planes {
                if !point_on_or_in(r, p) {
                    continue;
                }
                if let Some(q) = bary(b[0], b[1], b[2], p) {
                    at.push(q.iter().zip(z).map(|(a, b)| a * b).sum::<f64>());
                    source_planes.push(w.clone())
                }
            }
            if at.is_empty()
                || at.iter().copied().fold(f64::NEG_INFINITY, f64::max)
                    - at.iter().copied().fold(f64::INFINITY, f64::min)
                    > 0.001
            {
                unknown = true;
                break;
            }
            elevations.push(at[0]);
        }
        if unknown || elevations.len() != 4 {
            pending.push(json!({"candidate":c,"reason":"roof_top_not_covered_by_unique_actual_source_plane"}));
            continue;
        }
        let valid: Vec<_> = receiving
            .iter()
            .filter(|(b, top, _)| {
                crate::dxf_roof_receiving::receiving_upstand([lo, hi], &elevations, *b, *top)
            })
            .collect();
        let tops: BTreeSet<_> = valid.iter().map(|(_, t, _)| *t).collect();
        if tops.len() > 1 {
            pending.push(json!({"candidate":c,"reason":"conflicting_actual_receiving_upstand_beam_tops","actual_receiving_beams":valid}));
            continue;
        }
        let receiving_top = tops.first().copied();
        let z = if let Some(top) = receiving_top {
            vec![top; 4]
        } else {
            elevations
                .iter()
                .map(|v| v.round() as i64)
                .collect::<Vec<_>>()
        };
        let receiving_basis = if receiving_top.is_some() {
            "actual_source_upstand_receiving_beam_top"
        } else {
            "nominal_source_roof_slab_top_upstand_unverified"
        };

        if z.iter().any(|v| *v <= lower) {
            continue;
        }
        let axis = if z[0] == z[3] && z[1] == z[2] {
            1
        } else if z[0] == z[1] && z[3] == z[2] {
            0
        } else {
            pending.push(json!({"candidate":c,"reason":"roof_top_non_cardinal_or_ridge_crossing_requires_general_native_sloped_column","actual_roof_corner_heights_mm":elevations}));
            continue;
        };
        let x = hi[0] - lo[0];
        let y = hi[1] - lo[1];
        let top_z = z.iter().copied().max().unwrap();
        let ring = if axis == 1 {
            vec![[0, 0], [0, x], [z[1] - lower, x], [z[0] - lower, 0]]
        } else {
            vec![[0, 0], [y, 0], [y, z[3] - lower], [0, z[0] - lower]]
        };
        let i = rows.len() + 1;
        let k = format!("roof-col-{i}");
        let id = crate::agent_loop::hash(
            &serde_json::to_vec(&json!([
                "source-roof-terminating-column",
                c["component_candidate_id"],
                scope["sheet_grid_candidate_id"],
                lower,
                lo,
                hi,
                z
            ]))
            .unwrap(),
        );
        protos.push(json!({"key":k,"extent_mm":[x,y,top_z-lower],"parts":[{"key":"column","role":"pilotis","material":"nominal","basis":"explicit_concept_assumption","photo_region_note":"Actual source closed column cross-section and source lower structure datum; nominal roof receiving top from native source slope at corners.","repeats":[],"shape":{"kind":"simple_profile_prism","origin_mm":[0,0,0],"axis":axis,"outline_mm":ring,"depth_mm":if axis==1{y}else{x}}}],"protected_voids":[]}));
        instances.push(json!({"key":k,"prototype":k,"group":"roof-column-level","origin_mm":[lo[0],lo[1],lower]}));
        rows.push(json!({"component_id":id,"class":"column","source_id":req.structure.source_id,"source_scope_id":scope["sheet_grid_candidate_id"],"source_segment_references":c["source_segment_references"],"geometry_basis":"actual_source_column_closed_cross_section_and_source_roof_plane_at_corners","source_component_candidate_id":c["component_candidate_id"],"native_instance_key":k,"native_prototype_key":k,"nominal_world_bounds_mm":[[lo[0],lo[1],lower],[hi[0],hi[1],top_z]],"actual_material_boxes_mm":[],"native_part_count":1,"ifc_geometry_profile":"planar_facets","level_group":"roof-column-level","nominal_level_elevation_mm":req.owner_nominal_level_mm,"vertical_dimension_basis":receiving_basis,"actual_receiving_upstand_evidence":valid,"actual_lower_structural_datum":row,"actual_roof_corner_heights_mm":elevations,"nominal_roof_corner_heights_mm":elevations.iter().map(|v|v.round() as i64).collect::<Vec<_>>(),"nominal_receiving_corner_heights_mm":z,"roof_receiving_joint_assumption":if receiving_top.is_some(){"column_to_actual_source_receiving_upstand_beam_top_not_load_certified"}else{"column_to_source_roof_slab_top_receiving_overlap_not_load_certified"},"actual_source_roof_planes":source_planes,"semantic_verified":false}));
    }
    fs::create_dir(&req.out).map_err(|_| bad("fresh roof columns output"))?;
    let col = req.out.join("source-roof-column-binding.json");
    save(
        &col,
        &json!({"structure":req.structure,"registration_sha256":req.registration_sha256,"level_table_sha256":req.level_table_sha256,"roof_draft_sha256":req.roof_draft_sha256,"receiving_beam_drafts":req.receiving_beam_drafts,"actual_scope_title":title,"actual_source_candidates":candidates,"nominal_columns":rows,"pending":pending}),
    )?;
    let pin = digest_file(&col, 128 * 1024 * 1024)?;
    let mut result = json!({"schema":"tomoai.dxf-component-draft/1","source_collection":"source-roof-column-binding.json","source_collection_sha256":pin,"source_inventories":[req.structure],"level_elevations_mm":[{"level_group":"roof-column-level","elevation_mm":req.owner_nominal_level_mm,"basis":"explicit_owner_nominal_level"}],"accepted_component_candidates":rows,"unresolved_component_candidates":pending,"native_geometry_written":false,"measurement_verified":false,"physical_registration_verified":false,"provider_calls":0});
    if rows.is_empty() {
        save(&req.out.join("component-draft.json"), &result)?;
        return Ok(result);
    }
    let layout = json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":format!("rc-{}",&pin[..10]),"evidence":{"kind":"explicit_concept"},"materials":[{"key":"nominal","rgb":[190,190,190]}],"prototypes":protos,"instances":instances});
    save(&req.out.join("source-bound-layout.json"), &layout)?;
    let plan = prepare_analytic_component_layout(&serde_json::to_vec(&layout).unwrap())?;
    let native = run_agent_draft(
        &plan,
        &json!({"kind":"source_bound_roof_terminating_columns","source_evidence":{"source_collection_sha256":pin}}),
        &req.native,
        &req.native_sha256,
        &req.out.join("native"),
    )?;
    let cp_path = req.out.join("native/document/master.checkpoint.json");
    let cp_pin = digest_file(
        &cp_path,
        crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
    )?;
    let cp = read_checkpoint(&cp_path, &cp_pin)?;
    let graph = cp["edits"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .rev()
                .find_map(|e| e.get("document").filter(|d| d.is_object()))
        })
        .ok_or_else(|| bad("roof columns native graph"))?;
    if native["native_document"]["native_graph_verified"] != true
        || native["native_document"]["native_checkpoint_sha256"] != cp_pin
        || native["actual_occurrence_bounds_checked"] != rows.len()
    {
        return Err(bad("roof columns native count"));
    }
    for c in &mut rows {
        let i = arr(&graph["instances"])
            .find(|i| i["name"] == c["native_instance_key"])
            .ok_or_else(|| bad("roof column instance"))?;
        let d = arr(&graph["definitions"])
            .find(|d| d["id"] == i["definition"])
            .ok_or_else(|| bad("roof column definition"))?;
        let mut occ = vec![];
        for m in arr(&d["members"]) {
            let o = arr(&graph["objects"])
                .find(|o| o["id"] == *m)
                .ok_or_else(|| bad("roof column object"))?;
            let e = &o["geometry"]["entity"];
            let a: Value =
                serde_json::from_str(st(&e["archive"])?).map_err(|_| bad("column archive"))?;
            if e["kind"] != "body" || a["schema"] != "tomo.brep/2" {
                return Err(bad("actual roof column native body"));
            }
            occ.push(json!({"source_body_id":a["id"],"object_id":o["id"],"instance_path":[i["id"]],"definition_id":d["id"],"metre_transform":i["metre_transform"],"logical_part_role":"material_part"}));
        }
        if occ.len() != 1 {
            return Err(bad("roof column parts"));
        }
        c["native_occurrences"] = json!(occ);
        c["native_binding_verified"] = json!(true)
    }
    result["accepted_component_candidates"] = json!(rows);
    result["native_geometry_written"] = json!(true);
    result["native_checkpoint_sha256"] = json!(cp_pin);
    result["native_result"] = native;
    save(&req.out.join("component-draft.json"), &result)?;
    Ok(result)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoofBeamRequest {
    schema: String,
    structure: InventoryPin,
    registration: PathBuf,
    registration_sha256: String,
    roof_draft: PathBuf,
    roof_draft_sha256: String,
    native: PathBuf,
    native_sha256: String,
    out: PathBuf,
    #[serde(default)]
    allow_nominal_slope_top: bool,
}
pub fn run_roof_beams_request(raw: &[u8]) -> Result<Value> {
    let req: RoofBeamRequest = serde_json::from_slice(raw).map_err(|_| bad("roof beam request"))?;
    if req.schema != "tomoai.dxf-roof-beam-draft-request/1" {
        return Err(bad("roof beam schema"));
    }
    let inv = load_inventory(&req.structure, &req.native, &req.native_sha256)?;
    let reg = read(&req.registration, &req.registration_sha256)?;
    let rr: Vec<_> = arr(&reg["source_sheet_comparisons"])
        .filter(|r| {
            r["source_id"] == req.structure.source_id
                && r["inventory_sha256"] == req.structure.inventory_sha256
                && r["source_sha256"] == req.structure.source_sha256
                && !r["comparison"]["nominal_mapping"].is_null()
                && arr(&r["title_candidates"]).any(|t| {
                    let s = t["raw_text"].as_str().unwrap_or("");
                    let l = s.to_ascii_lowercase();
                    (s.contains("屋面") && s.contains("梁配筋"))
                        || (l.contains("roof") && l.contains("beam") && l.contains("plan"))
                })
        })
        .collect();
    if rr.len() != 1 {
        return Err(bad("unique actual registered roof beam plan absent"));
    }
    let scope = rr[0];
    let chart = Chart::new(scope)?;
    let evidence = crate::dxf_component_draft::scoped_roof_beam_evidence(
        &inv,
        scope,
        &scope["comparison"]["nominal_mapping"],
    )?;
    let roof = read(&req.roof_draft, &req.roof_draft_sha256)?;
    let cp = req
        .roof_draft
        .parent()
        .ok_or_else(|| bad("roof owner"))?
        .join("native/document/master.checkpoint.json");
    if roof["native_result"]["native_document"]["native_graph_verified"] != true
        || digest_file(
            &cp,
            crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
        )? != st(&roof["native_checkpoint_sha256"])?
    {
        return Err(bad("roof native support pin"));
    }
    let mut planes = vec![];
    for w in arr(&roof["native_result"]["analytic_occurrence_proof"]["actual_world_components"]) {
        let s = &w["shape"];
        if s["kind"] != "planar_plate_prism" {
            continue;
        }
        let o: [i64; 3] =
            serde_json::from_value(s["origin_mm"].clone()).map_err(|_| bad("roof world origin"))?;
        let ring: Vec<Q> = serde_json::from_value(s["profile"]["outer_mm"].clone())
            .map_err(|_| bad("roof world ring"))?;
        let q: [[i64; 3]; 3] =
            serde_json::from_value(s["top_plane_mm"].clone()).map_err(|_| bad("roof plane"))?;
        planes.push((
            ring.iter()
                .map(|p| [p[0] + o[0], p[1] + o[1]])
                .collect::<Vec<_>>(),
            q.map(|p| [p[0] + o[0], p[1] + o[1]]),
            q.map(|p| (p[2] + o[2]) as f64),
            w.clone(),
        ));
    }
    let mut slope_notes = vec![];
    for l in arr(&inv["native_label_evidence"]["labels"]) {
        let row = &l["native_row"];
        let text = row["display_text"].as_str().unwrap_or("");
        let ltext = text.to_ascii_lowercase();
        if !(text.contains("高度随坡") || ltext.contains("height follows slope")) {
            continue;
        }
        if let Some(x) = label_xy(&row["nominal_world_anchor_metres"]) {
            if chart.inside(x) {
                slope_notes.push((chart.world(x), l.clone()))
            }
        }
    }
    let mut rows = vec![];
    for c in arr(&evidence["source_beam_plan_candidates"]) {
        let r: [[i64; 2]; 2] = serde_json::from_value(c["nominal_rectangle_mm"].clone())
            .map_err(|_| bad("beam footprint"))?;
        let corners = [
            [r[0][0], r[0][1]],
            [r[1][0], r[0][1]],
            [r[1][0], r[1][1]],
            [r[0][0], r[1][1]],
        ];
        let mut zs = vec![];
        let mut support = vec![];
        let mut missing = false;
        for p in corners {
            let mut at = vec![];
            for (ring, b, z, w) in &planes {
                if point_on_or_in(ring, p) {
                    if let Some(q) = bary(b[0], b[1], b[2], p) {
                        at.push(q.iter().zip(z).map(|(a, b)| a * b).sum::<f64>());
                        support.push(w.clone())
                    }
                }
            }
            if at.is_empty()
                || at.iter().copied().fold(f64::NEG_INFINITY, f64::max)
                    - at.iter().copied().fold(f64::INFINITY, f64::min)
                    > 0.001
            {
                missing = true;
                break;
            }
            zs.push(at[0]);
        }
        let axial = if zs.len() == 4 {
            let z = zs.iter().map(|x| x.round() as i64).collect::<Vec<_>>();
            if z[0] == z[3] && z[1] == z[2] {
                Some(1)
            } else if z[0] == z[1] && z[3] == z[2] {
                Some(0)
            } else {
                None
            }
        } else {
            None
        };
        rows.push(json!({"source_beam_evidence":c,"actual_roof_corner_heights_mm":zs,"actual_roof_support_planes":support,"roof_corner_coverage_complete":!missing,"nominal_cardinal_extrusion_axis":axial,"nominal_slope_top_admitted":req.allow_nominal_slope_top,"explicit_upstand_verified":false}));
    }
    fs::create_dir(&req.out).map_err(|_| bad("fresh roof beam output"))?;
    let result = json!({"schema":"tomoai.dxf-roof-beam-source-evidence/1","source":req.structure,"registration_sha256":req.registration_sha256,"roof_draft_sha256":req.roof_draft_sha256,"source_roof_level_elevations_mm":roof["level_elevations_mm"],"source_scope_id":scope["sheet_grid_candidate_id"],"source_title_evidence":scope["title_candidates"],"source_slope_notes":slope_notes,"actual_candidates":rows,"native_geometry_written":false,"measurement_verified":false,"provider_calls":0});
    save(&req.out.join("roof-beam-source-evidence.json"), &result)?;
    Ok(result)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoofBeamMaterialRequest {
    schema: String,
    source_evidence: PathBuf,
    source_evidence_sha256: String,
    native: PathBuf,
    native_sha256: String,
    out: PathBuf,
}
fn convex_covers(r: &[Q], corners: &[Q; 4]) -> bool {
    r.len() >= 3
        && r.iter()
            .zip(r.iter().cycle().skip(1))
            .zip(r.iter().cycle().skip(2))
            .take(r.len())
            .all(|((a, b), c)| cross(*a, *b, *c) >= 0)
        && corners.iter().all(|p| {
            r.iter()
                .zip(r.iter().cycle().skip(1))
                .all(|(a, b)| cross(*a, *b, *p) >= 0)
        })
}
pub fn run_roof_beam_material_request(raw: &[u8]) -> Result<Value> {
    let req: RoofBeamMaterialRequest =
        serde_json::from_slice(raw).map_err(|_| bad("roof beam material request"))?;
    if req.schema != "tomoai.dxf-roof-beam-material-request/1"
        || digest_file(&req.native, 256 * 1024 * 1024)? != req.native_sha256
    {
        return Err(bad("roof beam material carrier"));
    }
    let evidence = read(&req.source_evidence, &req.source_evidence_sha256)?;
    if evidence["schema"] != "tomoai.dxf-roof-beam-source-evidence/1"
        || evidence["native_geometry_written"] != false
    {
        return Err(bad("roof beam source evidence schema"));
    }
    let p: InventoryPin = serde_json::from_value(evidence["source"].clone())
        .map_err(|_| bad("roof beam source identity"))?;
    let _ = load_inventory(&p, &req.native, &req.native_sha256)?;
    let mut rows = vec![];
    let mut pending = vec![];
    let mut prototypes = vec![];
    let mut instances = vec![];
    let mut placed = Vec::<[Q; 2]>::new();
    let levels = evidence["source_roof_level_elevations_mm"]
        .as_array()
        .ok_or_else(|| bad("pinned source roof level datum unavailable"))?;
    let level_values: BTreeSet<_> = levels
        .iter()
        .filter_map(|r| r["elevation_mm"].as_i64())
        .collect();
    if level_values.len() != 1 {
        return Err(bad("unique source roof logical level unresolved"));
    }
    let eave = *level_values.first().unwrap();
    for c in arr(&evidence["actual_candidates"]) {
        let s = &c["source_beam_evidence"];
        let src = &s["source_candidate"];
        let Some(depth) = s["source_section_depth_mm"].as_i64().filter(|x| *x > 0) else {
            pending.push(
                json!({"source_candidate":c,"reason":"local_source_section_depth_unresolved"}),
            );
            continue;
        };
        if c["roof_corner_coverage_complete"] != true || c["nominal_slope_top_admitted"] != true {
            pending.push(json!({"source_candidate":c,"reason":"actual_roof_support_or_explicit_nominal_top_unavailable"}));
            continue;
        }
        let rect: [Q; 2] = serde_json::from_value(s["nominal_rectangle_mm"].clone())
            .map_err(|_| bad("roof beam nominal footprint"))?;
        let corners = [
            rect[0],
            [rect[1][0], rect[0][1]],
            rect[1],
            [rect[0][0], rect[1][1]],
        ];
        let mut supporting = Vec::new();
        for w in arr(&c["actual_roof_support_planes"]) {
            let q = &w["shape"];
            let o: [i64; 3] = serde_json::from_value(q["origin_mm"].clone())
                .map_err(|_| bad("roof beam plane origin"))?;
            let ring: Vec<Q> = serde_json::from_value(q["profile"]["outer_mm"].clone())
                .map_err(|_| bad("roof beam plane ring"))?;
            let ring = ring
                .iter()
                .map(|p| [p[0] + o[0], p[1] + o[1]])
                .collect::<Vec<_>>();
            if convex_covers(&ring, &corners)
                && !supporting.iter().any(|x: &Value| {
                    x["definition_body"] == w["definition_body"] && x["instance"] == w["instance"]
                })
            {
                supporting.push(w.clone())
            }
        }
        if supporting.len() != 1 {
            pending.push(json!({"source_candidate":c,"reason":"full_footprint_single_convex_roof_plane_not_proven_crossing_requires_partition"}));
            continue;
        }
        let Some(axis) = c["nominal_cardinal_extrusion_axis"]
            .as_u64()
            .filter(|a| *a < 2)
            .map(|a| a as usize)
        else {
            pending.push(json!({"source_candidate":c,"reason":"noncardinal_roof_beam_top_requires_general_native_plane_cut"}));
            continue;
        };
        if placed
            .iter()
            .any(|a| (0..2).all(|i| a[0][i].max(rect[0][i]) < a[1][i].min(rect[1][i])))
        {
            pending.push(json!({"source_candidate":c,"reason":"intersecting_source_beams_require_explicit_receiving_join"}));
            continue;
        }
        let z: Vec<f64> = serde_json::from_value(c["actual_roof_corner_heights_mm"].clone())
            .map_err(|_| bad("roof beam source top"))?;
        if z.len() != 4 {
            continue;
        }
        let zi = z.iter().map(|x| x.round() as i64).collect::<Vec<_>>();
        let min = zi.iter().min().unwrap() - depth;
        let max = *zi.iter().max().unwrap();
        let x = rect[1][0] - rect[0][0];
        let y = rect[1][1] - rect[0][1];
        // Vertical depth is a nominal concept; source roof top remains the actual support observation.
        let ring = if axis == 1 {
            vec![
                [zi[0] - depth - min, 0],
                [zi[1] - depth - min, x],
                [zi[1] - min, x],
                [zi[0] - min, 0],
            ]
        } else {
            vec![
                [0, zi[0] - depth - min],
                [y, zi[3] - depth - min],
                [y, zi[3] - min],
                [0, zi[0] - min],
            ]
        };
        let key = format!("roof-beam-{}", rows.len() + 1);
        let id = crate::agent_loop::hash(
            &serde_json::to_vec(&json!([
                "source-roof-beam",
                p.source_sha256,
                evidence["source_scope_id"],
                src["component_candidate_id"],
                rect,
                zi,
                depth
            ]))
            .unwrap(),
        );
        prototypes.push(json!({"key":key,"extent_mm":[x,y,max-min],"parts":[{"key":"beam","role":"other","material":"nominal","basis":"explicit_concept_assumption","photo_region_note":"Actual source plan beam span and localized section depth, nominal vertical-depth beam following verified source roof top; upstand not inferred.","repeats":[],"shape":{"kind":"simple_profile_prism","origin_mm":[0,0,0],"axis":axis,"outline_mm":ring,"depth_mm":if axis==1{y}else{x}}}],"protected_voids":[]}));
        instances.push(json!({"key":key,"prototype":key,"group":"roof-beams","origin_mm":[rect[0][0],rect[0][1],min]}));

        placed.push(rect);
        rows.push(json!({"component_id":id,"class":"beam","source_id":p.source_id,"source_scope_id":evidence["source_scope_id"],"source_segment_references":src["source_segment_references"],"source_component_candidate_id":src["component_candidate_id"],"source_width_evidence":src["source_width_evidence"],"vertical_dimension_evidence":s["source_section_evidence"],"geometry_basis":"actual_observed_width_source_beam_and_local_section_depth_on_single_native_roof_plane","native_instance_key":key,"native_prototype_key":key,"nominal_world_bounds_mm":[[rect[0][0],rect[0][1],min],[rect[1][0],rect[1][1],max]],"actual_material_boxes_mm":[],"native_part_count":1,"ifc_geometry_profile":"planar_facets","level_group":"roof-beams","vertical_dimension_basis":"actual_source_section_depth_nominal_vertical_and_roof_slope_top","source_section_depth_mm":depth,"actual_roof_corner_heights_mm":z,"nominal_roof_corner_heights_mm":zi,"actual_roof_support_plane":supporting[0],"source_scope_height_follows_slope_notes":evidence["source_slope_notes"],"local_upstand_verified":false,"receiving_joint_assumption":"source_roof_top_overlap_receiving_plate_not_measured_or_load_certified","semantic_verified":false}));
    }
    // Keep the source roof logical layer datum separate from each actual beam top.
    for c in &mut rows {
        c["nominal_level_elevation_mm"] = json!(eave)
    }
    fs::create_dir(&req.out).map_err(|_| bad("fresh roof beam material output"))?;
    let col = req.out.join("source-roof-beam-binding.json");
    save(
        &col,
        &json!({"source_evidence_path":req.source_evidence,"source_evidence_sha256":req.source_evidence_sha256,"accepted_nominal_beams":rows,"pending":pending}),
    )?;
    let pin = digest_file(&col, 128 * 1024 * 1024)?;
    let mut result = json!({"schema":"tomoai.dxf-component-draft/1","source_collection":"source-roof-beam-binding.json","source_collection_sha256":pin,"source_inventories":[p],"level_elevations_mm":if rows.is_empty(){json!([])}else{json!([{"level_group":"roof-beams","elevation_mm":eave,"basis":"actual_pinned_source_roof_logical_level_datum"}])},"accepted_component_candidates":rows,"unresolved_component_candidates":pending,"native_geometry_written":false,"measurement_verified":false,"physical_registration_verified":false,"provider_calls":0});
    if rows.is_empty() {
        save(&req.out.join("component-draft.json"), &result)?;
        return Ok(result);
    }
    let layout = json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":format!("rb-{}",&pin[..10]),"evidence":{"kind":"explicit_concept"},"materials":[{"key":"nominal","rgb":[190,190,190]}],"prototypes":prototypes,"instances":instances});
    save(&req.out.join("source-bound-layout.json"), &layout)?;
    let plan = prepare_analytic_component_layout(&serde_json::to_vec(&layout).unwrap())?;
    let native = run_agent_draft(
        &plan,
        &json!({"kind":"source_bound_roof_beam_material","source_evidence":{"source_collection_sha256":pin}}),
        &req.native,
        &req.native_sha256,
        &req.out.join("native"),
    )?;
    let cp_path = req.out.join("native/document/master.checkpoint.json");
    let cp_pin = digest_file(
        &cp_path,
        crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
    )?;
    let cp = read_checkpoint(&cp_path, &cp_pin)?;
    let graph = cp["edits"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .rev()
                .find_map(|e| e.get("document").filter(|d| d.is_object()))
        })
        .ok_or_else(|| bad("roof beam native graph"))?;
    if native["native_document"]["native_graph_verified"] != true
        || native["native_document"]["native_checkpoint_sha256"] != cp_pin
        || native["actual_occurrence_bounds_checked"] != rows.len()
    {
        return Err(bad("roof beam actual native count"));
    }
    for c in &mut rows {
        let i = arr(&graph["instances"])
            .find(|i| i["name"] == c["native_instance_key"])
            .ok_or_else(|| bad("roof beam instance"))?;
        let d = arr(&graph["definitions"])
            .find(|d| d["id"] == i["definition"])
            .ok_or_else(|| bad("roof beam definition"))?;
        let mut occ = vec![];
        for m in arr(&d["members"]) {
            let o = arr(&graph["objects"])
                .find(|o| o["id"] == *m)
                .ok_or_else(|| bad("roof beam object"))?;
            let e = &o["geometry"]["entity"];
            let a: Value = serde_json::from_str(st(&e["archive"])?)
                .map_err(|_| bad("roof beam body archive"))?;
            if e["kind"] != "body" || a["schema"] != "tomo.brep/2" {
                return Err(bad("roof beam actual body"));
            }
            occ.push(json!({"source_body_id":a["id"],"object_id":o["id"],"instance_path":[i["id"]],"definition_id":d["id"],"metre_transform":i["metre_transform"],"logical_part_role":"material_part"}));
        }
        if occ.len() != 1 {
            return Err(bad("roof beam actual native part"));
        }
        c["native_occurrences"] = json!(occ);
        c["native_binding_verified"] = json!(true)
    }
    result["accepted_component_candidates"] = json!(rows);
    result["native_geometry_written"] = json!(true);
    result["native_checkpoint_sha256"] = json!(cp_pin);
    result["native_result"] = native;
    save(&req.out.join("component-draft.json"), &result)?;
    Ok(result)
}
