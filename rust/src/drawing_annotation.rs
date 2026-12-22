//! Bounded drawing text observations from source-bound layout extraction.
//! Repeated printed levels carry their rounding intervals; stacked dimension
//! tags are door-sized hypotheses, not unique host, position or door identity.
use crate::{
    ask::{ask, AskOutcome},
    goal::GoalKind,
    request::strict_json_bounded,
    source_receipt::{
        parse_derivation_receipt, parse_source_receipt, verify_supplied_bytes, AcquisitionReceipt,
        ByteCheck,
    },
    types::{ErrorCode, Fault, Result},
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
pub const MAX_DRAWING_ANNOTATION_BYTES: usize = 1024 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    schema: String,
    prompt: String,
    sources: Vec<Source>,
    #[serde(default)]
    type_witness: Option<TypeWitness>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    receipt_json: String,
    parent_receipt_json: String,
    derivation_receipt_json: String,
    text: String,
    role: SourceRole,
}
#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum SourceRole {
    Section,
    PlanJoinery,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TypeWitness {
    mode: String,
    wall_depth_mm: i64,
    jamb_margin_mm: i64,
    lintel_margin_mm: i64,
}
#[derive(Clone, Serialize)]
struct Token {
    number_byte_span: [usize; 2],
    column: usize,
    value_mm: i64,
    printed_granularity_mm: i64,
    raw_number: String,
}
#[derive(Serialize)]
struct Level {
    source_id: String,
    source_sha256: String,
    label: String,
    label_byte_span: [usize; 2],
    role: &'static str,
    token: Token,
    rounded_interval_twice_mm: [i64; 2],
}
#[derive(Serialize)]
struct Pair {
    source_id: String,
    source_sha256: String,
    upper: Token,
    lower: Token,
    view_hint: &'static str,
}
fn mm(s: &str) -> Option<(i64, i64)> {
    let neg = s.starts_with('-') || s.starts_with('−');
    let raw = s.trim_start_matches(['-', '−', '+']);
    let mut q = raw.split('.');
    let a = q.next()?;
    let b = q.next().unwrap_or("");
    if a.is_empty()
        || a.len() > 6
        || b.len() > 3
        || q.next().is_some()
        || raw.ends_with('.')
        || !a.bytes().chain(b.bytes()).all(|x| x.is_ascii_digit())
    {
        return None;
    }
    let factor = 10_i64.pow(3 - b.len() as u32);
    let mm = a
        .parse::<i64>()
        .ok()?
        .checked_mul(1000)?
        .checked_add(if b.is_empty() {
            0
        } else {
            b.parse::<i64>().ok()?.checked_mul(factor)?
        })?;
    if mm > 1_000_000 {
        return None;
    }
    Some((if neg { -mm } else { mm }, factor))
}
fn lines(text: &str) -> Vec<(usize, &str)> {
    let mut start = 0;
    let mut v = Vec::new();
    for l in text.split_inclusive('\n') {
        v.push((start, l));
        start += l.len();
    }
    v
}
fn tokens(l: &str, off: usize, re: &Regex) -> Vec<Token> {
    let mut out = Vec::new();
    for c in re.captures_iter(l) {
        let n = c.name("number").unwrap();
        let unit = c.name("unit").unwrap();
        let trailing = &l[unit.end()..];
        if trailing
            .chars()
            .next()
            .is_some_and(|c| matches!(c, '²' | '³' | '^' | '2' | '3'))
            || trailing.trim_start().starts_with(['²', '³', '^'])
        {
            continue;
        }
        if let Some((value_mm, printed_granularity_mm)) = mm(n.as_str()) {
            out.push(Token {
                number_byte_span: [off + n.start(), off + n.end()],
                column: l[..n.start()].chars().count(),
                value_mm,
                printed_granularity_mm,
                raw_number: n.as_str().into(),
            })
        }
    }
    out
}
pub fn review_drawing_annotations(bytes: &[u8]) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_DRAWING_ANNOTATION_BYTES)
        .map_err(|_| bad("strict drawing annotation input"))?;
    if !v.is_object()
        || !v["sources"]
            .as_array()
            .is_some_and(|a| a.iter().all(Value::is_object))
    {
        return Err(bad("named drawing annotation request"));
    }
    let r: Input =
        serde_json::from_value(v).map_err(|_| bad("invalid drawing annotation request"))?;
    if r.schema != "tomoai.drawing-annotation-review/1"
        || r.sources.is_empty()
        || r.sources.len() > 8
    {
        return Err(bad("drawing annotation bounds"));
    }
    if !matches!(ask(&r.prompt).outcome,AskOutcome::GoalIntake{goal,..} if goal.goal_kind==GoalKind::CadReconstruction)
    {
        return Err(bad("drawing reconstruction goal required"));
    }
    let token_re=Regex::new(r"(?:^|[^0-9A-Za-z.,])(?P<number>[+\-−]?[0-9]{1,6}(?:\.[0-9]{1,3})?)\s*(?P<unit>m)(?:\b|$|[^0-9A-Za-z])").unwrap();
    let label_re = [
        (
            "attic_level",
            Regex::new(r"(?i)\b(?:andana|attic|grenier|ático)\b|阁楼").unwrap(),
        ),
        (
            "ground_level",
            Regex::new(r"(?i)\b(?:planta baixa|planta baja|ground floor|rez-de-chaussée)\b|首层")
                .unwrap(),
        ),
        (
            "foundation_level",
            Regex::new(r"(?i)\b(?:fonaments|foundations?|fondations?|cimentación)\b|基础").unwrap(),
        ),
    ];
    let ground_view =
        Regex::new(r"(?i)planta baixa obra|planta baja obra|ground floor plan|首层平面").unwrap();
    let attic_view = Regex::new(r"(?i)andana obra|attic plan|阁楼平面").unwrap();
    let mut levels = Vec::new();
    let mut pairs = Vec::new();
    let mut unpaired = 0usize;
    let mut source_ids = BTreeSet::new();
    for s in r.sources {
        if s.text.is_empty() || s.text.len() > 128 * 1024 {
            return Err(bad("drawing derived text bounds"));
        }
        let receipt = parse_source_receipt(&s.receipt_json)?;
        let parent = parse_source_receipt(&s.parent_receipt_json)?;
        if !source_ids.insert(receipt.source_id.clone())
            || !matches!(&receipt.acquisition,AcquisitionReceipt::Bytes{media_type,..} if media_type=="text/plain")
            || !matches!(&parent.acquisition,AcquisitionReceipt::Bytes{media_type,..} if media_type=="application/pdf")
        {
            return Err(bad("unique derived text and PDF receipts required"));
        }
        if verify_supplied_bytes(&receipt, Some(s.text.as_bytes()))?
            != ByteCheck::ByteIdentityMatches
        {
            return Err(bad("drawing text digest mismatch"));
        }
        let hash = sha(s.text.as_bytes());
        let derivation = parse_derivation_receipt(&s.derivation_receipt_json, &parent)?;
        if derivation.output_sha256 != hash {
            return Err(bad("drawing derivation output hash mismatch"));
        }
        let rows = lines(&s.text);
        let all = rows
            .iter()
            .map(|(off, l)| tokens(l, *off, &token_re))
            .collect::<Vec<_>>();
        match s.role {
            SourceRole::Section => {
                for (i, (off, l)) in rows.iter().enumerate() {
                    for (role, re) in &label_re {
                        for m in re.find_iter(l) {
                            let col = l[..m.start()].chars().count();
                            let candidates = (i + 1..=(i + 2).min(rows.len() - 1))
                                .flat_map(|j| all[j].iter().filter(|t| t.column.abs_diff(col) <= 3))
                                .collect::<Vec<_>>();
                            if candidates.len() != 1 {
                                unpaired += 1;
                                continue;
                            }
                            let t = candidates[0].clone();
                            levels.push(Level {
                                source_id: receipt.source_id.clone(),
                                source_sha256: hash.clone(),
                                label: m.as_str().into(),
                                label_byte_span: [off + m.start(), off + m.end()],
                                role,
                                rounded_interval_twice_mm: [
                                    2 * t.value_mm - t.printed_granularity_mm,
                                    2 * t.value_mm + t.printed_granularity_mm,
                                ],
                                token: t,
                            });
                        }
                    }
                }
            }
            SourceRole::PlanJoinery => {
                // Layout column bands derived from explicit view headings, not coordinates
                // of hidden IFC elements. Labels are lexical view hints only.
                let mut headers = Vec::new();
                for (_, l) in &rows {
                    for m in ground_view.find_iter(l) {
                        headers.push((l[..m.start()].chars().count(), "ground_plan_lexical_view"))
                    }
                    for m in attic_view.find_iter(l) {
                        headers.push((l[..m.start()].chars().count(), "attic_plan_lexical_view"))
                    }
                }
                headers.sort();
                headers.dedup();
                for i in 0..all.len().saturating_sub(1) {
                    for upper in &all[i] {
                        if !(600..=1800).contains(&upper.value_mm) {
                            continue;
                        }
                        let next = all[i + 1]
                            .iter()
                            .filter(|t| {
                                t.column.abs_diff(upper.column) <= 1
                                    && (1800..=2800).contains(&t.value_mm)
                            })
                            .collect::<Vec<_>>();
                        if next.len() != 1 {
                            continue;
                        }
                        let view = headers
                            .iter()
                            .filter(|(c, _)| *c <= upper.column)
                            .next_back()
                            .map_or("unbound_view", |(_, v)| *v);
                        pairs.push(Pair {
                            source_id: receipt.source_id.clone(),
                            source_sha256: hash.clone(),
                            upper: upper.clone(),
                            lower: next[0].clone(),
                            view_hint: view,
                        });
                    }
                }
            }
        }
        if levels.len() + pairs.len() > 512 {
            return Err(bad("drawing observation cap"));
        }
    }
    let mut grouped: BTreeMap<&str, BTreeSet<i64>> = BTreeMap::new();
    for l in &levels {
        grouped.entry(l.role).or_default().insert(l.token.value_mm);
    }
    let decisions=grouped.iter().map(|(role,v)|json!({"role":role,"reported_values_mm":v,"state":if v.len()==1{"reported_level_candidate"}else{"conflicting_level_values"}})).collect::<Vec<_>>();
    let mut batch = None;
    let mut type_report = None;
    if let Some(w) = r.type_witness {
        if w.mode != "conceptual_reusable_door_type_not_actual_host"
            || !(20..=500).contains(&w.wall_depth_mm)
            || !(100..=1000).contains(&w.jamb_margin_mm)
            || !(100..=1000).contains(&w.lintel_margin_mm)
        {
            return Err(bad(
                "explicit bounded door-type witness assumptions required",
            ));
        }
        let ground = grouped
            .get("ground_level")
            .filter(|v| v.len() == 1)
            .and_then(|v| v.iter().next())
            .copied()
            .ok_or_else(|| bad("unique ground level evidence required"))?;
        let visible = pairs
            .iter()
            .filter(|p| p.view_hint == "ground_plan_lexical_view")
            .collect::<Vec<_>>();
        let dims = visible
            .iter()
            .map(|p| (p.upper.value_mm, p.lower.value_mm))
            .collect::<BTreeSet<_>>();
        if dims.len() != 1 || visible.is_empty() {
            return Err(bad(
                "unique repeated door-sized type absent; do not choose instance",
            ));
        }
        let (width, height) = *dims.iter().next().unwrap();
        let total = width + 2 * w.jamb_margin_mm;
        let top = height + w.lintel_margin_mm;
        let q = [
            [0, 0],
            [w.jamb_margin_mm, 0],
            [w.jamb_margin_mm, height],
            [w.jamb_margin_mm + width, height],
            [w.jamb_margin_mm + width, 0],
            [total, 0],
            [total, top],
            [0, top],
        ];
        let p = q.map(|p| p.map(|x| x as f64 / 1000.));
        let edges = (0..p.len())
            .map(|i| json!({"kind":"line","start":p[i],"end":p[(i+1)%p.len()]}))
            .collect::<Vec<_>>();
        let depth = w.wall_depth_mm as f64 / 1000.;
        batch = Some(
            json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":[{"type":"extrude_profile_options","id":"drawing-door-type-witness","profile":{"frame":{"origin":{"x":0.,"y":depth,"z":ground as f64/1000.},"x_axis":{"x":1.,"y":0.,"z":0.},"y_axis":{"x":0.,"y":0.,"z":1.},"normal":{"x":0.,"y":-1.,"z":0.}},"outer":edges,"holes":[]},"direction":{"x":0.,"y":-1.,"z":0.},"distance":depth,"both_sides":false}]}),
        );
        type_report = Some(
            json!({"width_mm":width,"height_mm":height,"ground_level_mm":ground,"matching_tag_count":visible.len(),"actual_instance_identity_bound":false,"actual_host_wall_bound":false,"assumed_wall_depth_mm":w.wall_depth_mm,"assumed_jamb_margin_mm":w.jamb_margin_mm,"assumed_lintel_margin_mm":w.lintel_margin_mm,"concept_body_size_mm":[total,w.wall_depth_mm,top],"expected_concept_volume_m3":((total*top-width*height)*w.wall_depth_mm)as f64/1e9,"scope":"one_reusable_type_witness_not_reconstructed_host"}),
        );
    }
    Ok(
        json!({"schema":"tomoai.drawing-annotation-report/1","level_observations":levels,"level_decisions":decisions,"unpaired_label_count":unpaired,"stacked_door_sized_pairs":pairs,"type_witness":type_report,"candidate_native_batch":batch,"source_text_bytes_verified":true,"source_pdf_content_and_layout_extraction_not_verified_by_core":true,"cross_view_instance_and_host_unverified":true,"geometry_generated":false,"execution_authorized":false,"actual_model_calls":0,"actual_network_calls":0}),
    )
}
