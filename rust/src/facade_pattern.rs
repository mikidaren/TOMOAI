//! Compact, non-executing facade split proposal.  Expands only explicitly
//! selected existing rectangular logical members; a later native batch owner
//! must recheck the head and actual boxes and prove the resulting graph.
use crate::types::{ErrorCode, Fault, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;

type Mm = [i64; 3];
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Target {
    prototype: String,
    part: String,
    role: String,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Axis {
    X,
    Y,
    Z,
}
impl Axis {
    fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Repeat {
    axis: Axis,
    count: usize,
    step_mm: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Series {
    key_prefix: String,
    origin_mm: Mm,
    size_mm: Mm,
    repeat: Vec<Repeat>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pattern {
    targets: Vec<Target>,
    series: Vec<Series>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    r#type: String,
    patterns: Vec<Pattern>,
}
#[derive(Clone, Serialize)]
struct Part {
    key: String,
    origin_mm: Mm,
    size_mm: Mm,
}

fn bad(msg: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, msg)
}
fn limit(msg: &str) -> Fault {
    Fault::new(ErrorCode::LimitExceeded, msg)
}
fn rows(v: &Value) -> Result<&Vec<Value>> {
    v.as_array()
        .ok_or_else(|| bad("facade current controls missing"))
}
fn expand(series: &[Series], size: Mm) -> Result<Vec<Part>> {
    let mut result = Vec::<Part>::new();
    let mut keys = BTreeSet::new();
    let mut bounds = Vec::<(Mm, Mm)>::new();
    for s in series {
        if !(1..=12).contains(&s.key_prefix.len())
            || !s
                .key_prefix
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(bad(
                "facade series key prefix must be 1..12 lowercase ASCII characters",
            ));
        }
        if s.repeat.len() > 3 {
            return Err(bad("at most one repetition per axis"));
        }
        let mut counts = [1usize; 3];
        let mut steps = [0i64; 3];
        let mut axes = BTreeSet::new();
        for r in &s.repeat {
            let k = r.axis.index();
            if !axes.insert(k) || !(2..=64).contains(&r.count) || r.step_mm <= 0 {
                return Err(bad("facade repeat requires a unique axis, positive spacing, and 2..64 copies including first"));
            }
            counts[k] = r.count;
            steps[k] = r.step_mm;
        }
        let n = counts.into_iter().product::<usize>();
        if n > 64 || result.len() + n > 64 {
            return Err(limit("at most 64 replacement parts per selected member"));
        }
        for i in 0..counts[0] {
            for j in 0..counts[1] {
                for k in 0..counts[2] {
                    let mut lo = s.origin_mm;
                    let mut hi = [0; 3];
                    for (a, index) in [i, j, k].into_iter().enumerate() {
                        lo[a] = steps[a]
                            .checked_mul(index as i64)
                            .and_then(|d| lo[a].checked_add(d))
                            .ok_or_else(|| bad("facade repeat offset overflow"))?;
                        hi[a] = lo[a]
                            .checked_add(s.size_mm[a])
                            .ok_or_else(|| bad("facade endpoint overflow"))?;
                        if lo[a] < 0 || s.size_mm[a] <= 0 || hi[a] > size[a] {
                            return Err(bad("facade pattern outside selected source box"));
                        }
                    }
                    if bounds
                        .iter()
                        .any(|(a, b)| (0..3).all(|k| lo[k].max(a[k]) < hi[k].min(b[k])))
                    {
                        return Err(bad("facade replacement parts have positive overlap"));
                    }
                    let ordinal = (i * counts[1] + j) * counts[2] + k;
                    let key = format!("{}-{:02}", s.key_prefix, ordinal);
                    if !keys.insert(key.clone()) {
                        return Err(bad("facade replacement key collision"));
                    }
                    bounds.push((lo, hi));
                    result.push(Part {
                        key,
                        origin_mm: lo,
                        size_mm: s.size_mm,
                    });
                }
            }
        }
    }
    if result.len() < 2 {
        return Err(bad("facade pattern needs at least two replacement parts"));
    }
    Ok(result)
}

/// `current` is the host's freshly read component_split inspection, not a
/// model argument. `current_occurrences` is supplied from the verified Head.
/// Returned JSON is a nominal preflight only; never a native receipt or grant.
/// A native caller must rebind explicit logical targets to current identities,
/// validate source-local exact endpoint charts, and commit atomically.
pub fn prepare_facade_pattern(
    raw: &[u8],
    current: &Value,
    current_occurrences: usize,
) -> Result<Value> {
    let req: Request = serde_json::from_value(
        crate::request::strict_json_bounded(raw, 32768)
            .map_err(|_| bad("strict facade pattern JSON"))?,
    )
    .map_err(|_| bad("facade pattern request fields"))?;
    if req.r#type != "refine_facade_pattern" || req.patterns.is_empty() {
        return Err(bad("refine_facade_pattern with explicit patterns required"));
    }
    if current_occurrences == 0 || current_occurrences > 1024 {
        return Err(limit(
            "current occurrence inventory outside admitted budget",
        ));
    }
    let controls = rows(&current["controls"])?;
    let mut selected = BTreeSet::new();
    let mut selected_objects = BTreeSet::new();
    let mut total = current_occurrences;
    let mut targets = Vec::new();
    for pattern in req.patterns {
        if pattern.targets.is_empty() || pattern.series.is_empty() {
            return Err(bad("facade pattern requires targets and series"));
        }
        for t in pattern.targets {
            if !matches!(t.role.as_str(), "facade_frame" | "glazing") {
                return Err(bad(
                    "select an explicit facade frame or glazing logical member",
                ));
            }
            if !selected.insert((t.prototype.clone(), t.part.clone())) {
                return Err(bad("facade target selected twice"));
            }
            let mut matched = controls
                .iter()
                .filter(|c| c["prototype"] == t.prototype && c["part"] == t.part);
            let c = matched
                .next()
                .ok_or_else(|| bad("selected rectangular facade member absent"))?;
            if matched.next().is_some() || c["role"] != t.role {
                return Err(bad("facade target ambiguous or role differs"));
            }
            let object = c["object_id"]
                .as_str()
                .ok_or_else(|| bad("host facade identity missing"))?;
            if !selected_objects.insert(object) {
                return Err(bad("same native facade member selected twice"));
            }
            let size: Mm = serde_json::from_value(c["size_mm"].clone())
                .map_err(|_| bad("facade source size must be integer mm"))?;
            let copies: usize = serde_json::from_value(c["occurrence_count"].clone())
                .map_err(|_| bad("facade source occurrence count missing"))?;
            if copies == 0 || copies > current_occurrences {
                return Err(bad("facade source occurrence count invalid"));
            }
            let parts = expand(&pattern.series, size)?;
            total = total
                .checked_add(
                    (parts.len() - 1)
                        .checked_mul(copies)
                        .ok_or_else(|| limit("facade occurrence overflow"))?,
                )
                .filter(|n| *n <= 1024)
                .ok_or_else(|| limit("facade replacement exceeds admitted occurrence budget"))?;
            targets.push(json!({"prototype":t.prototype,"part":t.part,"role":t.role,"source_size_mm":size,"affected_occurrences":copies,"parts":parts}));
        }
    }
    Ok(
        json!({"schema":"tomoai.facade-pattern-preflight/1","state":"nominal_subset_prepared","targets":targets,"source_receipt_sha256":current["receipt_sha256"],"source_checkpoint_sha256":current["checkpoint_sha256"],"source_revision":current["revision"],"current_occurrences":current_occurrences,"nominal_result_occurrences":total,"native_execution_performed":false,"native_exact_verified":false,"project_write_authorized":false,"visibility_verified":false}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn controls() -> Value {
        json!({"checkpoint_sha256":"a".repeat(64),"receipt_sha256":"b".repeat(64),"revision":10,"controls":[
            {"prototype":"floor-a","part":"east","role":"facade_frame","size_mm":[200,4000,6000],"object_id":"host-a","occurrence_count":2},
            {"prototype":"floor-b","part":"east","role":"facade_frame","size_mm":[200,4000,6000],"object_id":"host-b","occurrence_count":1}
        ]})
    }
    fn request() -> Value {
        json!({"type":"refine_facade_pattern","patterns":[{"targets":[{"prototype":"floor-a","part":"east","role":"facade_frame"},{"prototype":"floor-b","part":"east","role":"facade_frame"}],"series":[
           {"key_prefix":"rib","origin_mm":[0,0,0],"size_mm":[200,200,6000],"repeat":[{"axis":"y","count":3,"step_mm":1900}]},
           {"key_prefix":"rail","origin_mm":[0,200,1000],"size_mm":[200,1700,100],"repeat":[{"axis":"z","count":3,"step_mm":1500},{"axis":"y","count":2,"step_mm":1900}]}
        ]}]})
    }
    fn run(v: &Value) -> Result<Value> {
        prepare_facade_pattern(&serde_json::to_vec(v).unwrap(), &controls(), 20)
    }
    #[test]
    fn real_expansion_and_shared_world_count() {
        let r = run(&request()).unwrap();
        let ts = rows(&r["targets"]).unwrap();
        assert_eq!(ts.len(), 2);
        assert_eq!(r["nominal_result_occurrences"], 44);
        assert_eq!(ts[0]["parts"], ts[1]["parts"]);
        let p = rows(&ts[0]["parts"]).unwrap();
        assert_eq!(p.len(), 9);
        assert_eq!(p[0]["origin_mm"], json!([0, 0, 0]));
        assert_eq!(p[2]["origin_mm"], json!([0, 3800, 0]));
        assert_eq!(p[8]["origin_mm"], json!([0, 2100, 4000]));
        assert_eq!(r["native_exact_verified"], false);
        assert_eq!(r["project_write_authorized"], false);
        let text = serde_json::to_string(&r).unwrap();
        assert!(!text.contains("host-a"));
    }
    #[test]
    fn rejects_wrong_target_role_overlap_overrun_and_duplicate_axis() {
        let mut q = request();
        q["patterns"][0]["targets"][0]["role"] = json!("glazing");
        assert!(run(&q).is_err());
        let mut q = request();
        q["patterns"][0]["targets"][1] = q["patterns"][0]["targets"][0].clone();
        assert!(run(&q).is_err());
        let mut q = request();
        q["patterns"][0]["series"][0]["repeat"][0]["step_mm"] = json!(100);
        assert!(run(&q).is_err());
        let mut q = request();
        q["patterns"][0]["series"][0]["repeat"][0]["step_mm"] = json!(2000);
        assert!(run(&q).is_err());
        let mut q = request();
        q["patterns"][0]["series"][1]["repeat"][1]["axis"] = json!("z");
        assert!(run(&q).is_err());
        let mut q = request();
        q["patterns"][0]["targets"][0]["object_id"] = json!("model-id");
        assert!(run(&q).is_err());
        assert!(prepare_facade_pattern(
            &serde_json::to_vec(&request()).unwrap(),
            &controls(),
            1010
        )
        .is_err());
    }
}
