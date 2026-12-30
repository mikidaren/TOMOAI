//! Generic orthogonal component instances and protected voids. The compiler
//! emits a planning-only native assembly and a document metadata template.
use crate::{
    architectural_assembly::prepare_assembly,
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
#[path = "component_layout_identifiers.rs"]
mod identifiers;
#[path = "component_layout_variants.rs"]
mod variants;
#[path = "component_layout_wall_junctions.rs"]
mod wall_junctions;
pub(crate) use identifiers::normalize_identifiers;
pub(crate) use wall_junctions::normalize as normalize_wall_endpoint_junctions;
pub(crate) fn expand_prototype_variants(v: &mut Value) -> Result<()> {
    variants::expand(v)
}
// Layout size follows the available request; native physical transaction limits
// are enforced by the document carrier, not by a total logical-record budget.
pub const MAX_INPUT: usize = usize::MAX;
const LIMIT: i64 = 1_000_000_000;
type V3 = [i64; 3];
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Rect {
    origin_mm: V3,
    size_mm: V3,
}
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Repeat {
    axis: usize,
    count: u8,
    pitch_mm: i64,
}
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Role {
    Pilotis,
    Floor,
    Core,
    Wall,
    FacadeFrame,
    BalconyRail,
    Glazing,
    ColorPanel,
    Roof,
    Other,
}
#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Basis {
    ReferenceImageEstimate,
    ExplicitConceptAssumption,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Evidence {
    ExplicitConcept,
    DeclaredPhoto { source_id: String, sha256: String },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    key: String,
    role: Role,
    rect: Rect,
    repeats: Vec<Repeat>,
    material: String,
    basis: Basis,
    photo_region_note: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prototype {
    key: String,
    /// Lower corner in prototype coordinates; instance origin still places local zero.
    #[serde(default)]
    local_min_mm: V3,
    extent_mm: V3,
    parts: Vec<Part>,
    protected_voids: Vec<Rect>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Instance {
    key: String,
    prototype: String,
    group: String,
    origin_mm: V3,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PatternGroup {
    Fixed,
    Indexed,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InstancePattern {
    key_prefix: String,
    prototype: String,
    group_key: String,
    group_mode: PatternGroup,
    origin_mm: V3,
    axis: usize,
    count: u8,
    pitch_mm: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModuleRepeat {
    key: String,
    root_key_prefix: String,
    slot_patterns: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Material {
    key: String,
    rgb: [u8; 3],
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    destination: String,
    units: String,
    building_key: String,
    evidence: Evidence,
    materials: Vec<Material>,
    prototypes: Vec<Prototype>,
    instances: Vec<Instance>,
    #[serde(default)]
    instance_patterns: Option<Vec<InstancePattern>>,
    #[serde(default)]
    module_repeat: Option<ModuleRepeat>,
    #[serde(default)]
    support_graph: Option<SupportGraph>,
    #[serde(default)]
    spatial_scope: Option<SpatialScope>,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Coverage {
    Partial,
    WholeNominalEnvelope,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PrivateVoid {
    instance: String,
    void_index: usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupSpan {
    key: String,
    z_mm: [i64; 2],
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpatialScope {
    basis: Basis,
    coverage: Coverage,
    envelope_mm: Rect,
    exclusive_private_voids: Vec<PrivateVoid>,
    group_z_spans: Vec<GroupSpan>,
    #[serde(default)]
    physical_levels: Option<Vec<i64>>,
}

const SUPPORT_SCHEMA: &str = "tomoai.component-support-graph/1";
const SUPPORT_SCHEMA_V2: &str = "tomoai.component-support-graph/2";
const SUPPORT_BODIES: usize = 128;
const SUPPORT_EDGES: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SupportLeaf {
    instance: String,
    part: String,
    repeat_index: usize,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum SupportKind {
    VerticalBearing,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SupportEdge {
    kind: SupportKind,
    support: SupportLeaf,
    supported: SupportLeaf,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum ContactAxis {
    X,
    Y,
}
impl ContactAxis {
    fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LateralContact {
    axis: ContactAxis,
    a: SupportLeaf,
    b: SupportLeaf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SupportGraph {
    schema: String,
    anchors: Vec<SupportLeaf>,
    relations: Vec<SupportEdge>,
    #[serde(default)]
    lateral_contacts: Vec<LateralContact>,
}

struct SupportBody {
    body: String,
    low: V3,
    high: V3,
}

fn support_pair(a: &SupportLeaf, b: &SupportLeaf) -> (SupportLeaf, SupportLeaf) {
    if a < b {
        (a.clone(), b.clone())
    } else {
        (b.clone(), a.clone())
    }
}

// Model-declared only. Uses planned integer-mm boxes, not kernel archives.
fn compile_support(g: &SupportGraph, bodies: &BTreeMap<SupportLeaf, SupportBody>) -> Result<Value> {
    let v2 = g.schema == SUPPORT_SCHEMA_V2;
    let edge_count = g.relations.len().saturating_add(g.lateral_contacts.len());
    if (!v2 && (g.schema != SUPPORT_SCHEMA || !g.lateral_contacts.is_empty()))
        || !(2..=SUPPORT_BODIES).contains(&bodies.len())
        || g.anchors.is_empty()
        || g.anchors.len() > bodies.len()
        || !(1..=SUPPORT_EDGES).contains(&edge_count)
    {
        return Err(bad(
            "support_scope: expected bounded complete rectangular graph",
        ));
    }
    let anchors: BTreeSet<_> = g.anchors.iter().cloned().collect();
    if anchors.len() != g.anchors.len() || anchors.iter().any(|k| !bodies.contains_key(k)) {
        return Err(bad(
            "support_anchor: duplicate or unknown occurrence selector",
        ));
    }
    let mut degree: BTreeMap<_, usize> = bodies.keys().cloned().map(|k| (k, 0)).collect();
    let mut next: BTreeMap<_, Vec<_>> = BTreeMap::new();
    let mut declared = BTreeSet::new();
    let mut edges: Vec<_> = g.relations.iter().collect();
    edges.sort_by(|a, b| (&a.support, &a.supported).cmp(&(&b.support, &b.supported)));
    for e in &edges {
        if e.support == e.supported
            || !bodies.contains_key(&e.support)
            || !bodies.contains_key(&e.supported)
            || !declared.insert(support_pair(&e.support, &e.supported))
        {
            return Err(bad(
                "support_edge: foreign, self, duplicate or reversed edge",
            ));
        }
        *degree.get_mut(&e.supported).expect("known endpoint") += 1;
        next.entry(e.support.clone())
            .or_default()
            .push(e.supported.clone());
    }
    let roots: BTreeSet<_> = degree
        .iter()
        .filter(|(_, d)| **d == 0)
        .map(|(k, _)| k.clone())
        .collect();
    let mut work: Vec<_> = roots.iter().cloned().collect();
    let mut visited = 0;
    while let Some(k) = work.pop() {
        visited += 1;
        for to in next.get(&k).into_iter().flatten() {
            let n = degree.get_mut(to).expect("known endpoint");
            *n -= 1;
            if *n == 0 {
                work.push(to.clone());
            }
        }
    }
    if visited != bodies.len() {
        return Err(bad("support_cycle: declared bearing graph is cyclic"));
    }
    if roots != anchors {
        let missing = roots.difference(&anchors).collect::<Vec<_>>();
        let extra = anchors.difference(&roots).collect::<Vec<_>>();
        let label = |v: &[&SupportLeaf]| {
            v.first()
                .map(|k| format!("{}.{}[{}]", k.instance, k.part, k.repeat_index))
                .unwrap_or_else(|| "-".to_owned())
        };
        return Err(bad(format!(
            "support_anchor: missing roots {} first {}; extra anchors {} first {}; only actual founded roots, otherwise declare actual bearing",
            missing.len(), label(&missing), extra.len(), label(&extra)
        )));
    }
    let resolve = |k: &SupportLeaf| json!({"selector":k,"definition_body":bodies[k].body});
    let mut contacts = Vec::new();
    for e in edges {
        let (a, b) = (&bodies[&e.support], &bodies[&e.supported]);
        let gap = b.low[2] - a.high[2];
        if gap != 0 {
            return Err(bad(format!(
                "support_level: {}.{} -> {}.{} signed gap {gap} mm",
                e.support.instance, e.support.part, e.supported.instance, e.supported.part
            )));
        }
        let lo = [a.low[0].max(b.low[0]), a.low[1].max(b.low[1])];
        let hi = [a.high[0].min(b.high[0]), a.high[1].min(b.high[1])];
        if (0..2).any(|axis| hi[axis] <= lo[axis]) {
            return Err(bad("support_area: disjoint or point/line contact only"));
        }
        let area = i128::from(hi[0] - lo[0]) * i128::from(hi[1] - lo[1]);
        contacts.push(json!({"kind":e.kind,"support":resolve(&e.support),"supported":resolve(&e.supported),
            "nominal_contact_z_mm": a.high[2],"nominal_clip_mm":[lo[0],lo[1],hi[0],hi[1]],"nominal_area_mm2":area.to_string()}));
    }
    let mut lateral = Vec::new();
    for e in &g.lateral_contacts {
        let j = e.axis.index();
        if e.a == e.b || !declared.insert(support_pair(&e.a, &e.b)) {
            return Err(bad(
                "support_lateral_edge: self, duplicate or conflicting pair",
            ));
        }
        let u = bodies
            .get(&e.a)
            .ok_or_else(|| bad("support_lateral_edge: unknown endpoint"))?;
        let v = bodies
            .get(&e.b)
            .ok_or_else(|| bad("support_lateral_edge: unknown endpoint"))?;
        let ((ak, a), (bk, b)) = if u.high[j] == v.low[j] {
            ((&e.a, u), (&e.b, v))
        } else if v.high[j] == u.low[j] {
            ((&e.b, v), (&e.a, u))
        } else {
            return Err(bad("support_lateral_plane: intended opposing faces are not coincident on the declared axis"));
        };
        let k = 1 - j;
        let lo = [a.low[k].max(b.low[k]), a.low[2].max(b.low[2])];
        let hi = [a.high[k].min(b.high[k]), a.high[2].min(b.high[2])];
        if hi[0] <= lo[0] || hi[1] <= lo[1] {
            return Err(bad(
                "support_lateral_area: edge, point or disjoint, not a face contact",
            ));
        }
        let area = i128::from(hi[0] - lo[0]) * i128::from(hi[1] - lo[1]);
        lateral.push((
            j,
            ak,
            bk,
            json!({"axis":e.axis,
            "negative_side":resolve(ak),"positive_side":resolve(bk),
            "nominal_contact_mm":a.high[j],
            "nominal_clip_mm":[lo[0],lo[1],hi[0],hi[1]],
            "nominal_area_mm2":area.to_string()}),
        ));
    }
    lateral.sort_by(|a, b| (a.0, a.1, a.2).cmp(&(b.0, b.1, b.2)));
    let keys: Vec<_> = bodies.keys().collect();
    for (i, &a) in keys.iter().enumerate() {
        for &b in &keys[i + 1..] {
            if declared.contains(&support_pair(a, b)) {
                continue;
            }
            let (u, v) = (&bodies[a], &bodies[b]);
            let spans: [i64; 3] =
                std::array::from_fn(|j| u.high[j].min(v.high[j]) - u.low[j].max(v.low[j]));
            if spans.iter().all(|&n| n >= 0) && spans.iter().filter(|&&n| n == 0).count() == 1 {
                let axis = spans
                    .iter()
                    .position(|&n| n == 0)
                    .expect("one contact axis");
                let action = if axis == 2 {
                    "declare intended vertical bearing"
                } else if v2 {
                    "declare intended lateral_contact on this axis or choose clearance explicitly"
                } else {
                    "lateral contact unsupported; clearance only if design allows"
                };
                return Err(bad(format!(
                    "support_undeclared_contact: axis {} {}; {}.{}[{}] with {}.{}[{}]",
                    ["x", "y", "z"][axis],
                    action,
                    a.instance,
                    a.part,
                    a.repeat_index,
                    b.instance,
                    b.part,
                    b.repeat_index
                )));
            }
        }
    }
    let mut out = json!({"schema":g.schema,"state":"declared_nominal_geometry_checked",
        "coverage":"complete_bounded_rectangular_layout","anchors":anchors.iter().map(resolve).collect::<Vec<_>>(),
        "relations":contacts,"raw_geometry_verified":false,"structural_safety_assessed":false});
    if v2 {
        out["lateral_contacts"] = json!(lateral.into_iter().map(|row| row.3).collect::<Vec<_>>());
    }
    Ok(out)
}

fn bad(s: impl Into<String>) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 16
        && s.bytes()
            .all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == b'-')
}
fn bounded(v: i64) -> bool {
    (-LIMIT..=LIMIT).contains(&v)
}
fn positive(v: i64) -> bool {
    (1..=LIMIT).contains(&v)
}
const AXES: [&str; 3] = ["x", "y", "z"];
const WORLD_MIN: V3 = [-LIMIT; 3];
const WORLD_MAX: V3 = [LIMIT; 3];

impl Rect {
    fn checked_in(&self, low: V3, high: V3, context: &str) -> Result<V3> {
        let mut ends = [0; 3];
        for (i, axis) in AXES.iter().enumerate() {
            let start = self.origin_mm[i];
            let size = self.size_mm[i];
            if !positive(size) {
                return Err(bad(format!(
                    "{context}: axis {axis} size {size} mm, expected [1, {LIMIT}] mm"
                )));
            }
            let end = i128::from(start) + i128::from(size);
            if start < low[i] || end > i128::from(high[i]) {
                return Err(bad(format!(
                    "{context}: axis {axis} actual [{start}, {end}] mm, expected within [{}, {}] mm",
                    low[i], high[i]
                )));
            }
            ends[i] = end as i64;
        }
        Ok(ends)
    }

    fn moved(self, by: V3) -> Self {
        // All callers translate previously validated bounded coordinates. Deliberately
        // retain out-of-budget results until the contextual whole-rectangle check.
        Self {
            origin_mm: std::array::from_fn(|i| self.origin_mm[i] + by[i]),
            size_mm: self.size_mm,
        }
    }
}

fn check_translation(t: V3, context: &str) -> Result<()> {
    for (i, axis) in AXES.iter().enumerate() {
        if !bounded(t[i]) {
            return Err(bad(format!(
                "{context}: axis {axis} translation {} mm, expected within [{}, {LIMIT}] mm",
                t[i], -LIMIT
            )));
        }
    }
    Ok(())
}
struct Solid {
    name: String,
    rect: Rect,
    hi: V3,
}
impl Solid {
    fn new(name: String, rect: Rect) -> Result<Self> {
        Ok(Self {
            hi: rect.checked_in(WORLD_MIN, WORLD_MAX, &name)?,
            name,
            rect,
        })
    }
    fn intersects(&self, other: &Self) -> bool {
        (0..3).all(|k| {
            self.rect.origin_mm[k].max(other.rect.origin_mm[k]) < self.hi[k].min(other.hi[k])
        })
    }
}
/// Broad phase for exact orthogonal box predicates. Select the axis with
/// fewest overlapping open intervals; enumerate only pairs that could have
/// positive volume. The caller's original integer/metric predicate decides.
pub(crate) fn visit_rect_candidates<T: Copy + PartialOrd>(
    bounds: &[([T; 3], [T; 3])],
    mut visit: impl FnMut(usize, usize),
) {
    if bounds.len() < 2 {
        return;
    }
    // Ordinary source/native rectangles are finite. Preserve the caller's
    // predicate even if an unusual non-orderable value reaches this helper.
    if bounds.iter().any(|(lo, hi)| {
        (0..3).any(|k| lo[k].partial_cmp(&lo[k]).is_none() || hi[k].partial_cmp(&hi[k]).is_none())
    }) {
        for i in 0..bounds.len() {
            for j in i + 1..bounds.len() {
                visit(i, j);
            }
        }
        return;
    }
    let mut best = (u128::MAX, 0, Vec::new());
    for axis in 0..3 {
        let mut order = (0..bounds.len()).collect::<Vec<_>>();
        order.sort_by(|&a, &b| {
            bounds[a].0[axis]
                .partial_cmp(&bounds[b].0[axis])
                .unwrap()
                .then(a.cmp(&b))
        });
        let mut ends = bounds.iter().map(|(_, hi)| hi[axis]).collect::<Vec<_>>();
        ends.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let mut ended = 0usize;
        let mut pairs = 0u128;
        for (i, &row) in order.iter().enumerate() {
            while ended < ends.len() && ends[ended] <= bounds[row].0[axis] {
                ended += 1;
            }
            pairs += i.saturating_sub(ended) as u128;
        }
        if pairs < best.0 {
            best = (pairs, axis, order);
        }
    }
    let (_, axis, order) = best;
    let mut active = Vec::<usize>::new();
    for row in order {
        let lo = bounds[row].0[axis];
        active.retain(|&prior| bounds[prior].1[axis] > lo);
        for &prior in &active {
            visit(prior.min(row), prior.max(row));
        }
        active.push(row);
    }
}
fn named_rows(a: &Value, k: &str) -> bool {
    a[k].as_array()
        .is_some_and(|r| r.iter().all(Value::is_object))
}
struct Seed {
    stage: V3,
    members: Vec<String>,
    parts: Vec<(String, String, usize, Rect)>,
    local_min: V3,
    voids: Vec<Rect>,
}
/// Explain a failed explicit local part array without changing its geometry.
/// Axis, count and signed pitch are already validated; all arithmetic is bounded.
pub(crate) fn repeat_repair_hint(
    low: V3,
    high: V3,
    domain_low: V3,
    domain_high: V3,
    axis: usize,
    count: u8,
    pitch: i64,
) -> Option<String> {
    if axis > 2 || count < 2 || pitch == 0 {
        return None;
    }
    let k = axis;
    let last = i128::from(pitch) * i128::from(count - 1);
    let array_low = i128::from(low[k]) + last.min(0);
    let array_high = i128::from(high[k]) + last.max(0);
    if array_low >= i128::from(domain_low[k]) && array_high <= i128::from(domain_high[k]) {
        return None;
    }
    let travel = if pitch > 0 {
        i128::from(domain_high[k]) - i128::from(high[k])
    } else {
        i128::from(low[k]) - i128::from(domain_low[k])
    };
    let max_count = 1 + travel.max(0) / i128::from(pitch).abs();
    let max_pitch = travel.max(0) / i128::from(count - 1);
    let shift_lo = i128::from(domain_low[k]) - array_low;
    let shift_hi = i128::from(domain_high[k]) - array_high;
    let shift = if shift_lo <= shift_hi {
        format!("keeping count/pitch, translate the base by [{shift_lo},{shift_hi}] mm")
    } else {
        "keeping count/pitch cannot fit by translation alone".to_owned()
    };
    Some(format!("axis {} whole local repeat [{}..{}] mm (base [{}..{}], count {count}, signed pitch {pitch}); keeping base/pitch max count {} (one copy means omit repeat); keeping base/count max |pitch| {} mm; {shift}. Local = world - instance.origin_mm; no dimensions changed.",AXES[k],array_low,array_high,low[k],high[k],max_count.min(32),max_pitch))
}

fn repeat_origins(part: &Part, context: &str) -> Result<Vec<V3>> {
    let mut rr = part.repeats.clone();
    rr.sort_by_key(|r| r.axis);
    if rr.len() > 2
        || rr.windows(2).any(|w| w[0].axis == w[1].axis)
        || rr.iter().any(|r| {
            r.axis > 2 || !(2..=32).contains(&r.count) || (!bounded(r.pitch_mm) || r.pitch_mm == 0)
        })
    {
        return Err(bad(format!(
            "{context}: only bounded independent signed nonzero orthogonal repeats"
        )));
    }
    let mut out = vec![part.rect.origin_mm];
    for r in rr {
        let mut next = Vec::with_capacity(out.len() * usize::from(r.count));
        for prev in out {
            for i in 0..r.count {
                let mut station = prev;
                // Validated pitch <= LIMIT, count <= 32, and each axis is used once.
                station[r.axis] += r.pitch_mm * i64::from(i);
                next.push(station);
            }
        }
        out = next;
    }
    Ok(out)
}
// Explain only a rejected request, using the same public tool schema. Never
// replace serde or geometric validation, and never echo untrusted values/keys.
fn layout_schema_expected(schema: &Value) -> String {
    if let Some(t) = schema["type"].as_str() {
        return t.to_owned();
    }
    if let Some(v) = schema["const"].as_str() {
        return format!("the literal {v}");
    }
    if let Some(values) = schema["enum"].as_array() {
        return format!(
            "one of {}",
            values
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    if schema["oneOf"].is_array() {
        return "a named schema variant".into();
    }
    "the offered schema type".into()
}

pub(crate) fn layout_schema_issue(
    value: &Value,
    schema: &Value,
    path: &str,
    depth: usize,
    fuel: &mut usize,
) -> Option<String> {
    if depth > 24 || *fuel == 0 {
        return None;
    }
    *fuel -= 1;
    if let Some(branches) = schema["oneOf"].as_array() {
        // All current unions have a public string discriminator. Select only
        // the matching known branch, so a missing member is not obscured by
        // errors from an unrelated union variant.
        if let Some(discriminator) = ["kind", "schema"].into_iter().find(|key| {
            !branches.is_empty()
                && branches
                    .iter()
                    .all(|b| b["properties"][*key]["const"].is_string())
        }) {
            if value.is_object() {
                let next = format!("{path}.{discriminator}");
                if let Some(branch) = branches
                    .iter()
                    .find(|b| value[discriminator] == b["properties"][discriminator]["const"])
                {
                    return layout_schema_issue(value, branch, path, depth + 1, fuel);
                }
                let expected = branches
                    .iter()
                    .filter_map(|b| b["properties"][discriminator]["const"].as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                return Some(format!("{next}: expected one of {expected}"));
            }
            return Some(format!("{path}: expected object"));
        }
        return Some(format!("{path}: expected named schema variant"));
    }
    if let Some(t) = schema["type"].as_str() {
        let matches = match t {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
            "number" => value.is_number(),
            "boolean" => value.is_boolean(),
            _ => true,
        };
        if !matches {
            return Some(format!("{path}: expected {t}"));
        }
    }
    if let Some(expected) = schema.get("const") {
        if value != expected {
            return Some(format!(
                "{path}: expected {}",
                layout_schema_expected(schema)
            ));
        }
    }
    if let Some(values) = schema["enum"].as_array() {
        if !values.contains(value) {
            return Some(format!(
                "{path}: expected {}",
                layout_schema_expected(schema)
            ));
        }
    }
    if let Some(properties) = schema["properties"].as_object() {
        if let Some(object) = value.as_object() {
            if let Some(required) = schema["required"].as_array() {
                for key in required.iter().filter_map(Value::as_str) {
                    if !object.contains_key(key) {
                        return Some(format!(
                            "{path}.{key}: missing, expected {}",
                            layout_schema_expected(&schema["properties"][key])
                        ));
                    }
                }
            }
            if schema["additionalProperties"] == false
                && object.keys().any(|key| !properties.contains_key(key))
            {
                return Some(format!(
                    "{path}: unexpected field; allowed fields: {}",
                    properties
                        .keys()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            for (key, child) in properties {
                if let Some(v) = object.get(key) {
                    if let Some(issue) =
                        layout_schema_issue(v, child, &format!("{path}.{key}"), depth + 1, fuel)
                    {
                        return Some(issue);
                    }
                }
            }
        }
    }
    if let Some(array) = value.as_array() {
        if schema["minItems"]
            .as_u64()
            .is_some_and(|n| (array.len() as u64) < n)
            || schema["maxItems"]
                .as_u64()
                .is_some_and(|n| (array.len() as u64) > n)
        {
            return Some(format!(
                "{path}: expected array length {}..{}",
                schema["minItems"].as_u64().unwrap_or(0),
                schema["maxItems"].as_u64().unwrap_or(u64::MAX)
            ));
        }
        if let Some(items) = schema.get("items") {
            for (i, item) in array.iter().enumerate() {
                if let Some(issue) =
                    layout_schema_issue(item, items, &format!("{path}[{i}]"), depth + 1, fuel)
                {
                    return Some(issue);
                }
                if *fuel == 0 {
                    break;
                }
            }
        }
    }
    if let Some(n) = value.as_f64() {
        let lo = schema["minimum"].as_f64();
        let hi = schema["maximum"].as_f64();
        if lo.is_some_and(|v| n < v) || hi.is_some_and(|v| n > v) {
            return Some(format!(
                "{path}: expected number in schema range {}..{}",
                schema["minimum"], schema["maximum"]
            ));
        }
    }
    None
}

fn layout_parse_fault(value: &Value, prefix: &str) -> Fault {
    let mut fuel = 16_384;
    match layout_schema_issue(value, &layout_schema(), "$", 0, &mut fuel) {
        Some(issue) => bad(format!("{prefix}: {issue}")),
        None => bad(prefix),
    }
}

pub fn prepare_component_layout(bytes: &[u8]) -> Result<Value> {
    let mut v = strict_json_bounded(bytes, MAX_INPUT)
        .map_err(|_| bad("strict component layout JSON required"))?;
    normalize_identifiers(&mut v)?;
    expand_prototype_variants(&mut v)?;
    let window_families = crate::window_family::expand(&mut v)?;
    let door_families = crate::door_family::expand(&mut v, false)?;
    let curtain_families = crate::curtain_wall_family::expand(&mut v, false)?;
    let railing_families = crate::railing_family::expand(&mut v, false)?;
    let stair_families = crate::stair_family::expand(&mut v)?;
    let room_families = crate::room_enclosure_family::expand(&mut v)?;
    if !v.is_object()
        || !v["evidence"].is_object()
        || !["materials", "prototypes", "instances"]
            .iter()
            .all(|k| named_rows(&v, k))
        || v["prototypes"].as_array().unwrap().iter().any(|p| {
            !named_rows(p, "parts")
                || !named_rows(p, "protected_voids")
                || p["parts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|part| !part["rect"].is_object() || !named_rows(part, "repeats"))
        })
    {
        return Err(layout_parse_fault(
            &v,
            "named component layout records required",
        ));
    }
    if v.get("instance_patterns").is_some() && !named_rows(&v, "instance_patterns") {
        return Err(layout_parse_fault(&v, "named instance patterns required"));
    }
    if v.get("module_repeat").is_some_and(|x| !x.is_object()) {
        return Err(layout_parse_fault(&v, "named repeated module required"));
    }
    if let Some(scope) = v.get("spatial_scope") {
        if !scope.is_object()
            || !scope["envelope_mm"].is_object()
            || !named_rows(scope, "exclusive_private_voids")
            || !named_rows(scope, "group_z_spans")
            || scope.get("physical_levels").is_some_and(|v| !v.is_array())
        {
            return Err(layout_parse_fault(
                &v,
                "named spatial scope and reference records required",
            ));
        }
    }
    if let Some(g) = v.get("support_graph") {
        if !g.is_object()
            || !named_rows(g, "anchors")
            || !named_rows(g, "relations")
            || g.get("lateral_contacts").is_some_and(|_| {
                g["schema"] != SUPPORT_SCHEMA_V2
                    || !named_rows(g, "lateral_contacts")
                    || g["lateral_contacts"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|r| !r["a"].is_object() || !r["b"].is_object())
            })
            || g["relations"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| !r["support"].is_object() || !r["supported"].is_object())
        {
            return Err(layout_parse_fault(
                &v,
                "named support graph records required",
            ));
        }
    }
    let mut r: Request = serde_json::from_value(v.clone())
        .map_err(|_| layout_parse_fault(&v, "invalid component layout fields"))?;
    if r.schema != "tomoai.component-layout/1"
        || r.destination != "new_isolated_checkpoint"
        || r.units != "mm"
        || !key(&r.building_key)
    {
        return Err(layout_parse_fault(
            &v,
            "unsupported schema, destination or unit",
        ));
    }
    let (source_ref, evidence, photo_declared) = match &r.evidence {
        Evidence::ExplicitConcept => (
            "explicit-concept-assumption".to_owned(),
            json!({"state":"explicit_concept"}),
            false,
        ),
        Evidence::DeclaredPhoto { source_id, sha256 } => {
            if source_id.is_empty()
                || source_id.len() > 96
                || !source_id
                    .bytes()
                    .all(|x| x.is_ascii_alphanumeric() || x == b'_' || x == b'-')
                || sha256.len() != 64
                || !sha256
                    .bytes()
                    .all(|x| x.is_ascii_digit() || (b'a'..=b'f').contains(&x))
            {
                return Err(bad("invalid source reference or digest"));
            }
            (
                format!("declared-photo:{source_id}:{sha256}"),
                json!({"state":"declared_only","source_id":source_id,"sha256":sha256}),
                true,
            )
        }
    };
    let nested = derive_module_repeat(&r, photo_declared)?;
    expand_instance_patterns(&mut r)?;
    if r.prototypes.is_empty() || r.instances.is_empty() || r.materials.is_empty() {
        return Err(bad("prototype, instance or material count out of bounds"));
    }
    r.materials.sort_by(|a, b| a.key.cmp(&b.key));
    r.prototypes.sort_by(|a, b| a.key.cmp(&b.key));
    r.instances.sort_by(|a, b| a.key.cmp(&b.key));
    let mut materials = BTreeSet::new();
    for m in &r.materials {
        if !key(&m.key) || !materials.insert(m.key.as_str()) {
            return Err(bad("invalid or repeated material key"));
        }
    }
    let material_rows = r
        .materials
        .iter()
        .map(|m| json!({"key":m.key,"rgb":m.rgb}))
        .collect::<Vec<_>>();
    let mut families = Vec::new();
    let mut claims = Vec::new();
    let mut bindings = Vec::new();
    let mut seeds: BTreeMap<String, Seed> = BTreeMap::new();
    let mut staging_x = 0;
    let mut body_ids = BTreeSet::new();
    let mut body_roles = BTreeMap::<String, Role>::new();
    for p in &mut r.prototypes {
        if !key(&p.key) || seeds.contains_key(&p.key) || p.parts.is_empty() {
            return Err(bad(format!("invalid prototype geometry for '{}'", p.key)));
        }
        let proto_context = format!("prototype '{}'", p.key);
        let local_hi = Rect {
            origin_mm: p.local_min_mm,
            size_mm: p.extent_mm,
        }
        .checked_in(
            WORLD_MIN,
            WORLD_MAX,
            &format!("{proto_context} local domain"),
        )?;
        let mut seed = Seed {
            stage: [staging_x, 0, 0],
            members: Vec::new(),
            parts: Vec::new(),
            voids: p.protected_voids.clone(),
            local_min: p.local_min_mm,
        };
        staging_x = Rect {
            origin_mm: seed.stage,
            size_mm: p.extent_mm,
        }
        .checked_in(
            WORLD_MIN,
            WORLD_MAX,
            &format!("{proto_context} native staging domain"),
        )?[0];
        for (idx, rect) in seed.voids.iter().enumerate() {
            rect.checked_in(p.local_min_mm,local_hi,&format!("{proto_context} protected void {idx}"))
                .map_err(|e|Fault::new(e.code,format!("{}; protected_voids are prototype-local, transformed once per instance (world = local + instance.origin_mm). For a cross-Block clear volume split it into the appropriate prototypes' local segments; do not paste a whole world shaft into one Block.",e.message)))?;
        }
        p.parts.sort_by(|a, b| a.key.cmp(&b.key));
        let mut seen = BTreeSet::new();
        for part in &p.parts {
            if !key(&part.key)
                || !seen.insert(part.key.as_str())
                || !materials.contains(part.material.as_str())
                || part.photo_region_note.trim().is_empty()
                || part.photo_region_note.len() > 256
                || part.photo_region_note.chars().any(char::is_control)
                || (!photo_declared && part.basis != Basis::ExplicitConceptAssumption)
            {
                return Err(bad(
                    "invalid part key, material, source basis or region note",
                ));
            }
            let part_context = format!("{proto_context} part '{}'", part.key);
            let base_hi = part
                .rect
                .checked_in(p.local_min_mm, local_hi, &part_context)?;
            let c = format!("p{}-{}-{}", p.key.len(), p.key, part.key);
            claims.push(json!({"id":c,"basis":part.basis,"reference":source_ref,"statement":part.photo_region_note}));
            for (idx, origin_mm) in repeat_origins(part, &part_context)?.into_iter().enumerate() {
                let rect = Rect {
                    origin_mm,
                    size_mm: part.rect.size_mm,
                };
                let context = format!("{part_context} repeat {idx}");
                rect.checked_in(p.local_min_mm, local_hi, &context)
                    .map_err(|e| {
                        let hints = part
                            .repeats
                            .iter()
                            .filter_map(|r| {
                                repeat_repair_hint(
                                    part.rect.origin_mm,
                                    base_hi,
                                    p.local_min_mm,
                                    local_hi,
                                    r.axis,
                                    r.count,
                                    r.pitch_mm,
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("; ");
                        Fault::new(e.code, format!("{}; {}", e.message, hints))
                    })?;
                let staged = rect.moved(std::array::from_fn(|i| seed.stage[i] - p.local_min_mm[i]));
                staged.checked_in(WORLD_MIN, WORLD_MAX, &format!("{context} native staging"))?;
                let f = format!("{c}-{idx:03}");
                let body = format!("{f}-000-000");
                if !body_ids.insert(body.clone()) {
                    return Err(bad("duplicate derived body id"));
                }
                body_roles.insert(body.clone(), part.role);
                families.push(json!({"key":f,"role":part.role,"origin_mm":staged.origin_mm,"shape":{"kind":"box","size_mm":staged.size_mm},"repeats":[],"claims":[c],"appearance_hint":"neutral"}));
                bindings.push(json!({"body":body,"material":part.material}));
                seed.parts.push((body.clone(), part.key.clone(), idx, rect));
                seed.members.push(body);
            }
        }
        seeds.insert(p.key.clone(), seed);
    }
    let mut groups: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut occurrences: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut solids: Vec<Solid> = Vec::new();
    let mut voids: Vec<Solid> = Vec::new();
    let mut world = Vec::new();
    let mut world_voids = Vec::new();
    let mut void_keys = Vec::<(String, usize)>::new();
    let mut support_bodies = BTreeMap::new();
    for i in &r.instances {
        if !key(&i.key)
            || !key(&i.group)
            || !seen.insert(i.key.as_str())
            || body_ids.contains(&i.key)
        {
            return Err(bad("invalid instance or membership"));
        }
        let instance_context = format!("instance '{}' prototype '{}'", i.key, i.prototype);
        check_translation(i.origin_mm, &format!("{instance_context} origin"))?;
        let a = seeds
            .get(&i.prototype)
            .ok_or_else(|| bad(format!("{instance_context}: unknown prototype")))?;
        // A world point is local + instance origin. In the native staged
        // definition the same point is local - local_min + stage.
        let t = std::array::from_fn(|k| i.origin_mm[k] + a.local_min[k] - a.stage[k]);
        check_translation(t, &format!("{instance_context} native occurrence"))?;
        occurrences
            .entry(&i.prototype)
            .or_default()
            .push(json!({"key":i.key,"translation_mm":t}));
        groups.entry(&i.group).or_default().push(&i.key);
        for (idx, rect) in a.voids.iter().enumerate() {
            let placed = rect.moved(i.origin_mm);
            let solid = Solid::new(format!("{instance_context} protected void {idx}"), placed)?;
            world_voids.push(json!({"instance":i.key,"bounds_mm":placed}));
            void_keys.push((i.key.clone(), idx));
            voids.push(solid);
        }
        for (id, part, repeat_index, rect) in &a.parts {
            let rect = rect.moved(i.origin_mm);
            let solid = Solid::new(format!("{instance_context} part '{part}' ({id})"), rect)?;
            if r.support_graph.is_some() {
                let k = SupportLeaf {
                    instance: i.key.clone(),
                    part: part.clone(),
                    repeat_index: *repeat_index,
                };
                let b = SupportBody {
                    body: id.clone(),
                    low: rect.origin_mm,
                    high: solid.hi,
                };
                if support_bodies.insert(k, b).is_some() {
                    return Err(bad("support_scope: duplicate realized leaf"));
                }
            }
            world.push(
                json!({"instance":i.key,"definition_body":id,"bounds_mm":rect,"group":i.group}),
            );
            solids.push(solid);
        }
    }
    let bounds = solids
        .iter()
        .chain(&voids)
        .map(|solid| (solid.rect.origin_mm, solid.hi))
        .collect::<Vec<_>>();
    let mut overlap = None;
    let mut intrusion = None;
    visit_rect_candidates(&bounds, |i, j| {
        if j < solids.len() && solids[i].intersects(&solids[j]) {
            // The old incremental scan reported the first later row, then
            // its first earlier conflicting row. Retain that ordering.
            let pair = (j, i);
            overlap = Some(overlap.map_or(pair, |old: (usize, usize)| old.min(pair)));
        } else if i < solids.len() && j >= solids.len() {
            let k = j - solids.len();
            if solids[i].intersects(&voids[k]) {
                let pair = (i, k);
                intrusion = Some(intrusion.map_or(pair, |old: (usize, usize)| old.min(pair)));
            }
        }
    });
    if let Some((j, i)) = overlap {
        return Err(bad(format!(
            "positive volume overlap: {} with {}",
            solids[j].name, solids[i].name
        )));
    }
    if let Some((i, j)) = intrusion {
        return Err(bad(format!(
            "protected void intrusion: {} into {}",
            solids[i].name, voids[j].name
        )));
    }
    let scope_receipt = if let Some(scope) = &r.spatial_scope {
        if photo_declared || scope.basis != Basis::ExplicitConceptAssumption {
            return Err(bad("spatial scope is explicit concept only"));
        }
        let lo = scope.envelope_mm.origin_mm;
        let hi = scope
            .envelope_mm
            .checked_in(WORLD_MIN, WORLD_MAX, "declared concept envelope")?;
        for solid in solids.iter().chain(voids.iter()) {
            solid.rect.checked_in(lo, hi, &solid.name)?;
        }
        if matches!(scope.coverage, Coverage::WholeNominalEnvelope) {
            let overall_lo: V3 = std::array::from_fn(|k| {
                solids
                    .iter()
                    .map(|s| s.rect.origin_mm[k])
                    .min()
                    .unwrap_or(i64::MAX)
            });
            let overall_hi: V3 =
                std::array::from_fn(|k| solids.iter().map(|s| s.hi[k]).max().unwrap_or(i64::MIN));
            if overall_lo != lo || overall_hi != hi {
                return Err(bad(
                    "whole conceptual envelope differs from actual material bounds",
                ));
            }
        }
        let mut private = BTreeSet::new();
        for v in &scope.exclusive_private_voids {
            let k = (v.instance.clone(), v.void_index);
            if !void_keys.contains(&k) || !private.insert(k) {
                return Err(bad("unknown or duplicate declared private void"));
            }
        }
        let mut private_counts = BTreeMap::<&str, (usize, usize)>::new();
        let is_private = void_keys
            .iter()
            .map(|key| private.contains(key))
            .collect::<Vec<_>>();
        for ((instance, _), &declared) in void_keys.iter().zip(&is_private) {
            let (n, p) = private_counts.entry(instance.as_str()).or_default();
            *n += 1;
            *p += if declared { 1 } else { 0 };
        }
        // Count all eligible cross-instance pairs exactly, including pairs
        // the broad phase can prove disjoint. Preserve the existing receipt.
        let (mut prior, mut prior_private, mut checked) = (0usize, 0usize, 0usize);
        for (n, p) in private_counts.into_values() {
            checked = p
                .checked_mul(prior)
                .and_then(|x| {
                    (n - p)
                        .checked_mul(prior_private)
                        .and_then(|y| x.checked_add(y))
                })
                .and_then(|x| checked.checked_add(x))
                .ok_or_else(|| bad("private void pair count overflow"))?;
            prior += n;
            prior_private += p;
        }
        let mut conflict = false;
        visit_rect_candidates(&bounds[solids.len()..], |i, j| {
            if void_keys[i].0 != void_keys[j].0
                && (is_private[i] || is_private[j])
                && voids[i].intersects(&voids[j])
            {
                conflict = true;
            }
        });
        if conflict {
            return Err(bad(
                "declared private void overlaps a different instance's protected space",
            ));
        }
        let mut spans = BTreeMap::new();
        for g in &scope.group_z_spans {
            if !groups.contains_key(g.key.as_str())
                || spans.insert(g.key.as_str(), g.z_mm).is_some()
                || g.z_mm[0] < lo[2]
                || g.z_mm[1] > hi[2]
                || g.z_mm[0] >= g.z_mm[1]
            {
                return Err(bad("invalid or repeated group vertical span"));
            }
        }
        if !spans.is_empty() && spans.len() != groups.len() {
            return Err(bad("all realized groups must be covered by declared spans"));
        }
        if !spans.is_empty() {
            let group_for = r
                .instances
                .iter()
                .map(|i| (i.key.as_str(), i.group.as_str()))
                .collect::<BTreeMap<_, _>>();
            for (row, solid) in world.iter().zip(&solids) {
                let group = row["group"]
                    .as_str()
                    .ok_or_else(|| bad("world group missing"))?;
                let [low, high] = spans[group];
                if solid.rect.origin_mm[2] < low || solid.hi[2] > high {
                    return Err(bad("material outside group vertical span"));
                }
            }
            for (k, solid) in void_keys.iter().zip(&voids) {
                let group = group_for[k.0.as_str()];
                let [low, high] = spans[group];
                if solid.rect.origin_mm[2] < low || solid.hi[2] > high {
                    return Err(bad("protected void outside group vertical span"));
                }
            }
        }
        let mut receipt = json!({"schema":"tomoai.component-spatial-scope/1","basis":"explicit_concept_assumption","coverage":match scope.coverage{Coverage::Partial=>"partial",Coverage::WholeNominalEnvelope=>"whole_nominal_envelope"},"envelope_min_mm":lo,"envelope_max_mm":hi,"world_material_count":solids.len(),"world_protected_void_count":voids.len(),"declared_private_void_count":private.len(),"exclusive_private_voids":private.iter().map(|(instance,void_index)|json!({"instance":instance,"void_index":void_index})).collect::<Vec<_>>(),"group_z_spans":spans.iter().map(|(key,z)|json!({"key":key,"z_mm":z})).collect::<Vec<_>>(),"private_cross_instance_pairs_checked":checked,"all_voids_declared_private":private.len()==voids.len(),"declared_group_span_count":spans.len(),"all_group_spans_checked":spans.len()==groups.len(),"nominal_only":true,"survey_verified":false,"structural_verified":false,"execution_authorized":false});
        if let Some(z) = &scope.physical_levels {
            receipt["physical_levels"] = physical_level_receipt(
                z,
                lo,
                hi,
                &solids,
                &world,
                &voids,
                &void_keys,
                &body_roles,
            )?;
        }
        Some(receipt)
    } else {
        None
    };
    if occurrences.len() != seeds.len() {
        return Err(bad("unused prototype has no actual occurrence"));
    }
    let prototype_rows = seeds
        .iter()
        .map(|(k, s)| json!({"key":k,"members":s.members,"instances":occurrences[k.as_str()]}))
        .collect::<Vec<_>>();
    let group_rows = groups
        .into_iter()
        .map(|(k, members)| json!({"key":k,"members":members}))
        .collect::<Vec<_>>();
    let declared_support = r
        .support_graph
        .as_ref()
        .map(|g| compile_support(g, &support_bodies))
        .transpose()?;
    let req = json!({"schema":"tomoai.arch-assembly/2","coordinate_policy":"integer_mm_to_binary64_m","destination":"new_isolated_checkpoint","claims":claims,"families":families});
    let assembly = prepare_assembly(req.to_string().as_bytes())?;
    let compiled = assembly["components"]
        .as_array()
        .ok_or_else(|| bad("assembly did not return component identities"))?
        .iter()
        .map(|row| {
            row["id"]
                .as_str()
                .ok_or_else(|| bad("missing compiler body id"))
        })
        .collect::<Result<BTreeSet<_>>>()?;
    if compiled != body_ids.iter().map(String::as_str).collect::<BTreeSet<_>>() {
        return Err(bad("assembly body mapping differs"));
    }
    let mut plan = json!({"schema":"tomoai.component-layout-plan/1","evidence":evidence,"survey_verified":false,"scope":"orthogonal_component_concept","assembly_plan":assembly,"world_components":world,"world_protected_voids":world_voids,"document_manifest_template":{"schema":"tomoai.reference-document-assembly/1","building_key":r.building_key,"checkpoint_sha256":null,"materials":material_rows,"bindings":bindings,"prototypes":prototype_rows,"groups":group_rows},"native_document_written":false,"actual_geometry_generated":false,"execution_authorized":false});
    if let Some(module) = nested {
        plan["document_manifest_template"]["schema"] =
            json!("tomoai.reference-document-assembly/2");
        plan["document_manifest_template"]["module"] = module;
    }
    if let Some(s) = declared_support {
        plan["declared_support"] = s;
    }
    if let Some(s) = scope_receipt {
        plan["spatial_scope_receipt"] = s;
    }
    if let Some(s) = door_families {
        plan["single_leaf_door_families"] = s;
    }
    if let Some(s) = curtain_families {
        plan["rectangular_curtain_wall_families"] = s;
    }
    if let Some(s) = railing_families {
        plan["rectangular_railing_families"] = s;
    }
    if let Some(s) = window_families {
        plan["fixed_window_families"] = s;
    }
    if let Some(s) = stair_families {
        plan["stair_families"] = s;
    }
    if let Some(s) = room_families {
        plan["room_enclosure_families"] = s;
    }
    Ok(plan)
}
fn derive_module_repeat(r: &Request, photo: bool) -> Result<Option<Value>> {
    let Some(m) = &r.module_repeat else {
        return Ok(None);
    };
    let p = r
        .instance_patterns
        .as_ref()
        .ok_or_else(|| bad("module_repeat needs instance_patterns"))?;
    if photo
        || r.support_graph.is_some()
        || !r.instances.is_empty()
        || !key(&m.key)
        || !key(&m.root_key_prefix)
        || !(2..=32).contains(&p.len())
        || m.slot_patterns.len() != p.len()
        || r.prototypes.iter().any(|p| p.key == m.key)
    {
        return Err(bad("unsupported repeated module scope"));
    }
    let mut by = BTreeMap::new();
    for x in p {
        if !key(&x.key_prefix) || by.insert(x.key_prefix.as_str(), x).is_some() {
            return Err(bad("duplicate module pattern prefix"));
        }
    }
    let mut order = Vec::new();
    let mut known = BTreeSet::new();
    for x in &m.slot_patterns {
        if !known.insert(x.as_str()) {
            return Err(bad("duplicate module slot pattern"));
        }
        order.push(
            *by.get(x.as_str())
                .ok_or_else(|| bad("unknown module slot pattern"))?,
        );
    }
    let first = order[0];
    if first.axis > 2
        || !(2..=32).contains(&first.count)
        || !positive(first.pitch_mm)
        || order.iter().any(|p| {
            !matches!(p.group_mode, PatternGroup::Indexed)
                || p.group_key != first.group_key
                || p.axis != first.axis
                || p.count != first.count
                || p.pitch_mm != first.pitch_mm
        })
    {
        return Err(bad(
            "module patterns must share indexed groups and one repeat axis/count/pitch",
        ));
    }
    let mut flat_keys = BTreeSet::new();
    for p in &order {
        for i in 0..p.count {
            let k = format!("{}{}", p.key_prefix, i);
            if !key(&k) || !flat_keys.insert(k) {
                return Err(bad("generated module member key"));
            }
        }
    }
    let mut roots = Vec::new();
    for i in 0..first.count {
        let k = format!("{}{}", m.root_key_prefix, i);
        let group = format!("{}{}", first.group_key, i);
        if !key(&k) || !key(&group) || known.contains(k.as_str()) || flat_keys.contains(&k) {
            return Err(bad("module root name collides or exceeds key bound"));
        }
        let mut t = first.origin_mm;
        check_translation(t, "module anchor")?;
        let z = i128::from(t[first.axis]) + i128::from(first.pitch_mm) * i128::from(i);
        if z < -i128::from(LIMIT) || z > i128::from(LIMIT) {
            return Err(bad("module root origin bound"));
        }
        t[first.axis] = z as i64;
        let children = order
            .iter()
            .map(|p| format!("{}{}", p.key_prefix, i))
            .collect::<Vec<_>>();
        roots.push(json!({"key":k,"group":group,"translation_mm":t,"flat_instances":children}));
    }
    Ok(Some(
        json!({"key":m.key,"slots":m.slot_patterns,"roots":roots}),
    ))
}

fn expand_instance_patterns(r: &mut Request) -> Result<()> {
    let Some(patterns) = r.instance_patterns.as_ref() else {
        return Ok(());
    };
    if patterns.is_empty() {
        return Err(bad("instance pattern count budget"));
    }
    let mut total = r.instances.len();
    for p in patterns {
        if !key(&p.key_prefix)
            || !key(&p.prototype)
            || !key(&p.group_key)
            || p.axis > 2
            || !(2..=32).contains(&p.count)
            || !positive(p.pitch_mm)
        {
            return Err(bad("invalid instance pattern"));
        }
        check_translation(p.origin_mm, "instance pattern origin")?;
        total = total
            .checked_add(usize::from(p.count))
            .ok_or_else(|| bad("expanded instance count overflow"))?;
    }
    let mut seen = BTreeSet::<String>::new();
    for i in &r.instances {
        if !key(&i.key) || !seen.insert(i.key.clone()) {
            return Err(bad("duplicate or invalid explicit instance key"));
        }
    }
    let mut expanded = Vec::with_capacity(total - r.instances.len());
    for p in patterns {
        for ordinal in 0..p.count {
            let id = format!("{}{}", p.key_prefix, ordinal);
            let group = match p.group_mode {
                PatternGroup::Fixed => p.group_key.clone(),
                PatternGroup::Indexed => format!("{}{}", p.group_key, ordinal),
            };
            if !key(&id) || !key(&group) || !seen.insert(id.clone()) {
                return Err(bad("invalid or colliding generated instance key or group"));
            }
            let mut pos = p.origin_mm;
            let endpoint = i128::from(pos[p.axis]) + i128::from(p.pitch_mm) * i128::from(ordinal);
            if endpoint < -i128::from(LIMIT) || endpoint > i128::from(LIMIT) {
                return Err(bad("instance pattern translation outside bounded world"));
            }
            pos[p.axis] = endpoint as i64;
            expanded.push(Instance {
                key: id,
                prototype: p.prototype.clone(),
                group,
                origin_mm: pos,
            });
        }
    }
    r.instances.extend(expanded);
    Ok(())
}
fn physical_level_receipt(
    z: &[i64],
    lo: V3,
    hi: V3,
    solids: &[Solid],
    world: &[Value],
    voids: &[Solid],
    void_keys: &[(String, usize)],
    roles: &BTreeMap<String, Role>,
) -> Result<Value> {
    if z.len() < 2
        || z[0] != lo[2]
        || z[z.len() - 1] != hi[2]
        || z.windows(2).any(|w| w[0] >= w[1])
        || solids.len() != world.len()
        || voids.len() != void_keys.len()
    {
        return Err(bad(
            "physical levels must be strictly increasing boundaries covering envelope Z",
        ));
    }
    let n = z.len() - 1;
    let range = |s: &Solid| -> Result<[usize; 2]> {
        let a = s.rect.origin_mm[2];
        let b = s.hi[2];
        if a < z[0] || b > z[n] || a >= b {
            return Err(bad("physical level unmapped or outside envelope"));
        }
        let first = z
            .windows(2)
            .position(|w| a < w[1] && b > w[0])
            .ok_or_else(|| bad("physical level start absent"))?;
        let last = z
            .windows(2)
            .rposition(|w| a < w[1] && b > w[0])
            .ok_or_else(|| bad("physical level end absent"))?;
        Ok([first, last])
    };
    let mut material_counts = vec![0usize; n];
    let mut void_counts = vec![0usize; n];
    let mut material_ranges = Vec::with_capacity(solids.len());
    let mut void_ranges = Vec::with_capacity(voids.len());
    let mut instance_bands = BTreeMap::<String, BTreeSet<usize>>::new();
    let mut floor_bottom = Vec::<[usize; 2]>::new();
    let mut floor_top = Vec::<[usize; 2]>::new();
    let mut whole_floor_bottom = Vec::<[usize; 2]>::new();
    let mut whole_floor_top = Vec::<[usize; 2]>::new();
    for (idx, (s, row)) in solids.iter().zip(world).enumerate() {
        let key = row["instance"]
            .as_str()
            .ok_or_else(|| bad("physical level missing instance"))?;
        let body = row["definition_body"]
            .as_str()
            .ok_or_else(|| bad("physical level missing body"))?;
        let role = roles
            .get(body)
            .ok_or_else(|| bad("physical level missing role"))?;
        let [a, b] = range(s)?;
        material_ranges.push([a, b]);
        for j in a..=b {
            material_counts[j] += 1;
            instance_bands.entry(key.to_owned()).or_default().insert(j);
        }
        if matches!(role, Role::Floor) {
            let whole = (0..2).all(|k| s.rect.origin_mm[k] == lo[k] && s.hi[k] == hi[k]);
            if let Ok(k) = z.binary_search(&s.rect.origin_mm[2]) {
                floor_bottom.push([idx, k]);
                if whole {
                    whole_floor_bottom.push([idx, k]);
                }
            }
            if let Ok(k) = z.binary_search(&s.hi[2]) {
                floor_top.push([idx, k]);
                if whole {
                    whole_floor_top.push([idx, k]);
                }
            }
        }
    }
    for (s, (instance, _)) in voids.iter().zip(void_keys) {
        let [a, b] = range(s)?;
        void_ranges.push([a, b]);
        for j in a..=b {
            void_counts[j] += 1;
            instance_bands
                .entry(instance.clone())
                .or_default()
                .insert(j);
        }
    }
    if material_counts.contains(&0) {
        return Err(bad(
            "physical level has no material; omit unsupported empty bands",
        ));
    }
    let instance_levels = instance_bands
        .iter()
        .map(|(key, bands)| json!({"instance":key,"levels":bands}))
        .collect::<Vec<_>>();
    Ok(
        json!({"schema":"tomoai.physical-level-review/1","boundaries_mm":z,"material_range_indexing":"world_components_order_inclusive_level_indices","void_range_indexing":"world_protected_voids_order_inclusive_level_indices","material_level_ranges":material_ranges,"void_level_ranges":void_ranges,"material_counts":material_counts,"protected_void_counts":void_counts,"instances":instance_levels,"cross_level_material_count":material_ranges.iter().filter(|r|r[0]!=r[1]).count(),"cross_level_void_count":void_ranges.iter().filter(|r|r[0]!=r[1]).count(),"floor_bottom_boundaries":floor_bottom,"floor_top_boundaries":floor_top,"single_rect_full_envelope_xy_bottom_boundaries":whole_floor_bottom,"single_rect_full_envelope_xy_top_boundaries":whole_floor_top,"boundary_face_indexing":"world component row index, z boundary index; nominal only","nominal_only":true,"native_group_rebinding_performed":false,"structural_contact_verified":false,"circulation_verified":false,"survey_verified":false,"execution_authorized":false}),
    )
}

pub fn layout_schema() -> Value {
    fn obj(p: Value) -> Value {
        let r = p.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        json!({"type":"object","properties":p,"required":r,"additionalProperties":false})
    }
    fn arr(s: Value, min: usize, max: usize) -> Value {
        json!({"type":"array","items":s,"minItems":min,"maxItems":max})
    }
    fn int(min: i64, max: i64) -> Value {
        json!({"type":"integer","minimum":min,"maximum":max})
    }
    let key = json!({"type":"string","pattern":"^[a-zA-Z0-9_-]{1,64}$"});
    let axis = arr(int(-LIMIT, LIMIT), 3, 3);
    let size = arr(int(1, LIMIT), 3, 3);
    let rect = obj(json!({"origin_mm":axis,"size_mm":size}));
    let signed_pitch = json!({"oneOf":[int(-LIMIT,-1),int(1,LIMIT)],"description":"Signed nonzero step in local mm; negative walks toward lower coordinates. Base is repeat 0; last=base+(count-1)*pitch."});
    let repeat = obj(json!({"axis":int(0,2),"count":int(2,32),"pitch_mm":signed_pitch}));
    let part = obj(
        json!({"key":key,"role":{"enum":["pilotis","floor","core","wall","facade_frame","balcony_rail","glazing","color_panel","roof","other"]},"rect":rect,"repeats":arr(repeat,0,2),"material":key,"basis":{"enum":["reference_image_estimate","explicit_concept_assumption"]},"photo_region_note":{"type":"string","minLength":1,"maxLength":256}}),
    );
    let mut proto = obj(
        json!({"key":key,"extent_mm":size,"parts":{"type":"array","items":part,"minItems":1},"protected_voids":{"type":"array","items":rect.clone()}}),
    );
    proto["properties"]["local_min_mm"] = json!({
        "type":"array","items":int(-LIMIT,LIMIT),"minItems":3,"maxItems":3,
        "description":"Optional lower corner in prototype-local coordinates, default [0,0,0]. Bounds = local_min_mm..local_min_mm+extent_mm, including all repeats and voids. Instance origin_mm places local zero, not lower bound; world = local + origin_mm."
    });
    proto["properties"]["extent_mm"]["description"]=json!("Positive local envelope SIZE, not maximum world coordinate. Envelope high=local_min_mm+extent_mm.");
    proto["properties"]["protected_voids"]["description"]=json!("Local clear regions copied by instance; split world shafts into relevant prototype-local segments. Do not enter world coordinates here.");
    let mut placed = obj(json!({"key":key,"prototype":key,"group":key,"origin_mm":axis}));
    placed["properties"]["origin_mm"]["description"]=json!("World position of prototype LOCAL ZERO. world=local+origin_mm; does not position local_min_mm at origin.");
    let material = obj(json!({"key":key,"rgb":arr(int(0,255),3,3)}));
    let source = obj(
        json!({"kind":{"const":"declared_photo"},"source_id":{"type":"string","pattern":"^[a-zA-Z0-9_-]{1,96}$"},"sha256":{"type":"string","pattern":"^[0-9a-f]{64}$"}}),
    );
    let concept = obj(json!({"kind":{"const":"explicit_concept"}}));
    let leaf = obj(json!({"instance":key.clone(),"part":key.clone(),"repeat_index":int(0,1023)}));
    let mut r = obj(
        json!({"schema":{"const":"tomoai.component-layout/1"},"destination":{"const":"new_isolated_checkpoint"},"units":{"const":"mm"},"building_key":key,"evidence":{"oneOf":[source,concept]},"materials":{"type":"array","items":material,"minItems":1},"prototypes":{"type":"array","items":proto,"minItems":1},"instances":{"type":"array","items":placed,"minItems":0}}),
    );
    r["properties"]["instances"]["minItems"] = json!(0);
    r["properties"]["instance_patterns"] = json!({"type":"array","minItems":1,"items":obj(json!({"key_prefix":key.clone(),"prototype":key.clone(),"group_key":key.clone(),"group_mode":{"enum":["fixed","indexed"]},"origin_mm":arr(int(-LIMIT,LIMIT),3,3),"axis":int(0,2),"count":int(2,32),"pitch_mm":int(1,LIMIT)}))});
    r["properties"]["hosted_window_families"] = crate::window_family::schema();
    r["properties"]["hosted_door_families"] = crate::door_family::schema();
    r["properties"]["curtain_wall_families"] = crate::curtain_wall_family::schema();
    r["properties"]["railing_families"] = crate::railing_family::schema();
    r["properties"]["stair_families"] = crate::stair_family::schema();
    r["properties"]["prototypes"]["minItems"] = json!(0);
    r["allOf"] = json!([{"if":{"not":{"anyOf":[{"required":["instance_patterns"]},{"required":["hosted_window_families"]},{"required":["hosted_door_families"]},{"required":["curtain_wall_families"]},{"required":["railing_families"]},{"required":["stair_families"]}]}},"then":{"properties":{"instances":{"minItems":1}}}},{"if":{"not":{"anyOf":[{"required":["hosted_window_families"]},{"required":["hosted_door_families"]},{"required":["curtain_wall_families"]},{"required":["railing_families"]},{"required":["stair_families"]}]}},"then":{"properties":{"prototypes":{"minItems":1}}}}]);
    let mut override_part = obj(json!({"key":key.clone()}));
    override_part["properties"]["origin_mm"] = arr(int(-LIMIT, LIMIT), 3, 3);
    override_part["properties"]["size_mm"] = arr(int(1, LIMIT), 3, 3);
    override_part["properties"]["repeats"] = arr(
        obj(json!({"axis":int(0,2),"count":int(2,32),"pitch_mm":signed_pitch})),
        0,
        2,
    );
    override_part["properties"]["material"] = key.clone();
    override_part["properties"]["photo_region_note"] =
        json!({"type":"string","minLength":1,"maxLength":256});
    override_part["minProperties"] = json!(2);
    let mut variant = obj(
        json!({"key":key.clone(),"base":key.clone(),"extent_mm":arr(int(1,LIMIT),3,3),"part_overrides":arr(override_part,0,256)}),
    );
    variant["properties"]["local_min_mm"] = arr(int(-LIMIT, LIMIT), 3, 3);
    variant["properties"]["protected_voids"] = arr(rect.clone(), 0, 32);
    r["properties"]["prototype_variants"] = arr(variant, 1, 15);
    r["properties"]["room_enclosure_families"] = crate::room_enclosure_family::schema();
    r["properties"]["prototype_variants"]["description"]=json!("Explicit concept only. Clone an original full placed prototype (not another variant); new independent Block key and explicit extent. Each named part override changes only supplied origin_mm, size_mm, repeats, material or note; all other fields inherited literally. Optional local_min_mm/protected_voids replace the base values. No scaling, guessed dimensions or live linkage. Total full+variant prototypes <=16; normal expanded geometry/ID budgets apply.");
    r["properties"]["instance_patterns"]["description"]=json!("Flat occurrences: zero-based decimal ordinal appends to key_prefix and indexed group_key. For multistorey repeated bays, use separate axis=2 station patterns with unique key_prefix, common indexed floor group_key, and identical level count/pitch. Ordinary base/core/roof instances may coexist; logical occurrences are not capped by a native transaction command count. Native assembly observes actual physical carrier limits.");
    r["properties"]["module_repeat"] = obj(
        json!({"key":key.clone(),"root_key_prefix":key.clone(),"slot_patterns":arr(key.clone(),2,32)}),
    );
    r["properties"]["module_repeat"]["description"]=json!("Shared nested module: all patterns share indexed groups, axis/count/pitch. No explicit instances/photo/support graph. Requires native occurrence checks; no nested preview yet.");
    let vertical = obj(json!({"kind":{"const":"vertical_bearing"},
        "support":leaf.clone(),"supported":leaf.clone()}));
    let v1 = obj(json!({"schema":{"const":SUPPORT_SCHEMA},
        "anchors":arr(leaf.clone(),1,SUPPORT_BODIES),
        "relations":arr(vertical.clone(),1,SUPPORT_EDGES)}));
    let mut v2 = obj(json!({"schema":{"const":SUPPORT_SCHEMA_V2},
        "anchors":arr(leaf.clone(),1,SUPPORT_BODIES),
        "relations":arr(vertical,0,SUPPORT_EDGES)}));
    v2["properties"]["lateral_contacts"] = arr(
        obj(json!({"axis":{"enum":["x","y"]},
        "a":leaf.clone(),"b":leaf})),
        0,
        SUPPORT_EDGES,
    );
    // Preserve the pre-existing top-level schema marker for v1 readers;
    // oneOf enforces each version's constants, required fields and extras.
    r["properties"]["spatial_scope"] = obj(
        json!({"basis":{"const":"explicit_concept_assumption"},"coverage":{"enum":["partial","whole_nominal_envelope"]},"envelope_mm":rect,"exclusive_private_voids":{"type":"array","items":obj(json!({"instance":key.clone(),"void_index":{"type":"integer","minimum":0}}))},"group_z_spans":{"type":"array","items":obj(json!({"key":key,"z_mm":arr(int(-LIMIT,LIMIT),2,2)}))}}),
    );
    r["properties"]["spatial_scope"]["properties"]["physical_levels"] = json!({"type":"array","minItems":2,"items":int(-LIMIT,LIMIT),"description":"Optional strictly increasing nominal Z boundaries covering envelope height; derives physical level associations without changing native groups."});
    r["properties"]["spatial_scope"]["description"] = json!("Concept-only: partial for incomplete scope; whole_nominal_envelope requires matching material extrema, not completeness. Private voids use instance and zero-based prototype void index; spans cover all groups or remain empty.");
    r["properties"]["support_graph"] = json!({"type":"object","additionalProperties":false,
        "properties":{"schema":{},"anchors":{},"relations":{},"lateral_contacts":{}},
        "oneOf":[v1,v2]});
    r
}

#[cfg(test)]
mod parse_diagnostics_tests {
    use super::*;

    fn request() -> Value {
        json!({
            "schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint",
            "units":"mm","building_key":"parse-test","evidence":{"kind":"explicit_concept"},
            "materials":[{"key":"m","rgb":[1,2,3]}],
            "prototypes":[{"key":"p","extent_mm":[1000,1000,1000],
                "parts":[{"key":"leaf","role":"wall","rect":{"origin_mm":[0,0,0],"size_mm":[1000,100,1000]},
                    "repeats":[],"material":"m","basis":"explicit_concept_assumption",
                    "photo_region_note":"assumption"}],"protected_voids":[]}],
            "instances":[{"key":"i","prototype":"p","group":"g","origin_mm":[0,0,0]}]
        })
    }
    fn refused(v: &Value) -> String {
        let f = prepare_component_layout(&serde_json::to_vec(v).unwrap()).unwrap_err();
        assert_eq!(f.code, ErrorCode::InvalidIntent);
        f.message
    }
    #[test]
    fn exact_known_missing_and_invalid_field_types() {
        let mut v = request();
        assert!(prepare_component_layout(&serde_json::to_vec(&v).unwrap()).is_ok());
        v["prototypes"][0]["parts"][0]
            .as_object_mut()
            .unwrap()
            .remove("material");
        let msg = refused(&v);
        assert!(
            msg.contains("$.prototypes[0].parts[0].material: missing, expected string"),
            "{msg}"
        );
        let mut v = request();
        v["prototypes"][0]["parts"][0]["rect"]["size_mm"][1] = json!("private-value");
        let msg = refused(&v);
        assert!(
            msg.contains("$.prototypes[0].parts[0].rect.size_mm[1]: expected integer"),
            "{msg}"
        );
        assert!(!msg.contains("private-value"));
    }

    #[test]
    fn wrong_enum_unknown_key_and_discriminator_do_not_echo_input() {
        let mut v = request();
        v["prototypes"][0]["parts"][0]["role"] = json!("private-value");
        let msg = refused(&v);
        assert!(
            msg.contains("$.prototypes[0].parts[0].role: expected one of"),
            "{msg}"
        );
        assert!(!msg.contains("private-value"));
        let mut v = request();
        v["instances"][0]["private-unknown-key"] = json!("private-value");
        let msg = refused(&v);
        assert!(
            msg.contains("$.instances[0]: unexpected field; allowed fields:"),
            "{msg}"
        );
        assert!(!msg.contains("private-unknown-key") && !msg.contains("private-value"));
        let mut v = request();
        v["evidence"]["kind"] = json!("private-value");
        let msg = refused(&v);
        assert!(msg.contains("$.evidence.kind: expected one of"), "{msg}");
        assert!(!msg.contains("private-value"));
    }

    #[test]
    fn strict_named_record_rejection_reports_the_schema_field() {
        let mut v = request();
        v["prototypes"][0]["parts"][0]["rect"] = json!([]);
        let msg = refused(&v);
        assert!(
            msg.contains("$.prototypes[0].parts[0].rect: expected object"),
            "{msg}"
        );
    }
    #[test]
    fn broad_phase_preserves_exact_positive_intersection_and_touching() {
        let boxes = (0..64)
            .map(|i| {
                let a = [(i % 8) * 10 - 30, (i / 8) * 10 - 30, 0];
                (a, [a[0] + if i % 7 == 0 { 11 } else { 10 }, a[1] + 10, 20])
            })
            .collect::<Vec<_>>();
        let exact = |i: usize, j: usize| {
            (0..3).all(|k| boxes[i].0[k].max(boxes[j].0[k]) < boxes[i].1[k].min(boxes[j].1[k]))
        };
        let brute = (0..boxes.len())
            .flat_map(|i| (i + 1..boxes.len()).map(move |j| (i, j)))
            .filter(|&(i, j)| exact(i, j))
            .collect::<BTreeSet<_>>();
        let mut swept = BTreeSet::new();
        visit_rect_candidates(&boxes, |i, j| {
            if exact(i, j) {
                swept.insert((i, j));
            }
        });
        assert_eq!(swept, brute);
        assert!(!swept.is_empty());
        let metric = [
            ([0., 0., 0.], [1., 1., 1.]),
            ([1., 0., 0.], [2., 1., 1.]),
            ([1. - 1e-9, 0., 0.], [2., 1., 1.]),
            ([1. - 1e-6, 0., 0.], [2., 1., 1.]),
        ];
        let mut exact_metric = BTreeSet::new();
        visit_rect_candidates(&metric, |i, j| {
            if (0..3).all(|k| {
                f64::min(metric[i].1[k], metric[j].1[k]) - f64::max(metric[i].0[k], metric[j].0[k])
                    > 1e-8
            }) {
                exact_metric.insert((i, j));
            }
        });
        assert!(!exact_metric.contains(&(0, 1)));
        assert!(!exact_metric.contains(&(0, 2)));
        assert!(exact_metric.contains(&(0, 3)));
    }
    fn large_orthogonal_layout(count: usize) -> Value {
        let mut v = request();
        v["building_key"] = json!("large-source-layout");
        v["instances"] = json!((0..count)
            .map(|i| json!({"key":format!("column-{i}"),"prototype":"p","group":format!("floor-{}",i/1000),
                "origin_mm":[(i%100)*2000,(i/100)*1000,0]}))
            .collect::<Vec<_>>());
        v
    }
    #[test]
    fn orthogonal_logical_layout_is_not_a_native_command_budget() {
        let request = large_orthogonal_layout(1100);
        let plan = prepare_component_layout(&serde_json::to_vec(&request).unwrap()).unwrap();
        assert_eq!(plan["world_components"].as_array().unwrap().len(), 1100);
        assert_eq!(plan["assembly_plan"]["component_count"], 1);
        assert_eq!(
            plan["document_manifest_template"]["prototypes"][0]["instances"]
                .as_array()
                .unwrap()
                .len(),
            1100
        );
    }
    #[test]
    #[ignore = "actual native large logical source layout, host-provided executable and isolated output"]
    fn actual_large_source_layout_uses_native_compact_carrier() {
        use std::path::PathBuf;
        // Two genuinely different reusable wall sections, each below the
        // native per-command aggregate, together exceeding one aggregate.
        let count = 17_000usize;
        let mut request = large_orthogonal_layout(count);
        let mut second = request["prototypes"][0].clone();
        second["key"] = json!("p2");
        second["parts"][0]["rect"]["size_mm"][0] = json!(900);
        request["prototypes"].as_array_mut().unwrap().push(second);
        for (i, instance) in request["instances"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            if i % 2 == 0 {
                instance["prototype"] = json!("p2");
            }
        }
        let mut protected = request["prototypes"][0].clone();
        protected["key"] = json!("protected-wall");
        // A source-declared clear local region, deliberately distinct from
        // the wall material; the actual native occurrence check must preserve it.
        protected["protected_voids"] = json!([{"origin_mm":[0,200,0],"size_mm":[1000,300,1000]}]);
        request["prototypes"]
            .as_array_mut()
            .unwrap()
            .push(protected);
        request["instances"][0]["prototype"] = json!("protected-wall");
        let raw = serde_json::to_vec(&request).unwrap();
        assert!(raw.len() > 512 * 1024);
        let plan = prepare_component_layout(&raw).unwrap();
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let out = PathBuf::from(std::env::var_os("TOMOAI_ORTHO_CAPACITY_OUT").unwrap());
        let result = crate::reference_runner::run_agent_draft(
            &plan,
            &json!({"source_evidence":{"state":"explicit_concept"}}),
            &native,
            &pin,
            &out,
        )
        .unwrap();
        assert_eq!(result["state"], "isolated_native_document_verified");
        assert_eq!(result["actual_occurrence_bounds_checked"], count);
        assert_eq!(result["native_document"]["native_instance_count"], count);
        assert_eq!(result["native_document"]["native_group_count"], 17);
        assert_eq!(result["protected_voids_checked"], 1);
        assert_eq!(
            result["native_document"]["atomic_assembly"]["atomic_assembly_history_steps"],
            2
        );
        let proof = &result["native_document"]["atomic_assembly"];
        assert_eq!(
            proof["atomic_assembly_undo_reinstates_attached_source_roots"],
            false
        );
        assert_eq!(
            proof["assembly_undo_scope"],
            "one_undo_per_physical_assembly_edit"
        );
        assert_eq!(proof["native_batch_publication_atomic"], true);
        assert_eq!(result["native_document"]["native_graph_verified"], true);
        assert_eq!(result["project_write_authorized"], false);
    }
    #[test]
    #[ignore = "actual generic same-request orthogonal MCP to native document; no external model"]
    fn actual_orthogonal_document_over_256_commands() {
        use std::{
            path::PathBuf,
            time::{Duration, Instant},
        };
        let request_path =
            PathBuf::from(std::env::var_os("TOMOAI_ORTHO_CAPACITY_REQUEST").unwrap());
        let raw = std::fs::read(&request_path).unwrap();
        let request: Value = serde_json::from_slice(&raw).unwrap();
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let out = PathBuf::from(std::env::var_os("TOMOAI_ORTHO_CAPACITY_OUT").unwrap());
        let mut mcp = crate::mcp::LocalAgentMcp::default();
        let deadline = Instant::now() + Duration::from_secs(120);
        let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"capacity-fixture","version":"1"}}});
        assert!(mcp
            .exchange(&serde_json::to_vec(&init).unwrap(), deadline)
            .unwrap()
            .is_some());
        mcp.exchange(
            br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            deadline,
        )
        .unwrap();
        let msg = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_prepare_component_layout","arguments":request}});
        let reply = mcp
            .exchange(&serde_json::to_vec(&msg).unwrap(), deadline)
            .unwrap()
            .unwrap();
        let envelope: Value = serde_json::from_slice(&reply).unwrap();
        assert_ne!(envelope["result"]["isError"], true, "{envelope}");
        let candidate = envelope["result"]["structuredContent"].clone();
        assert_eq!(candidate["schema"], "tomoai.component-layout-plan/1");
        assert_eq!(candidate["world_components"].as_array().unwrap().len(), 128);
        let manifest = &candidate["document_manifest_template"];
        assert_eq!(manifest["groups"].as_array().unwrap().len(), 128);
        let binding = json!({"tool":"component_layout","plan_sha256":crate::agent_loop::hash(&serde_json::to_vec(&candidate).unwrap()),"source_evidence":{"state":"explicit_concept"}});
        let result =
            crate::reference_runner::run_agent_draft(&candidate, &binding, &native, &pin, &out)
                .unwrap();
        assert_eq!(result["state"], "isolated_native_document_verified");
        assert_eq!(result["actual_occurrence_bounds_checked"], 128);
        assert_eq!(result["native_document"]["native_instance_count"], 128);
        assert_eq!(result["native_document"]["native_group_count"], 128);
        assert_eq!(result["native_document"]["native_graph_verified"], true);
        assert_eq!(result["project_write_authorized"], false);
        assert_eq!(std::fs::read(request_path).unwrap(), raw);
    }
}
