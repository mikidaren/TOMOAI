//! Pure feedback and task metrics. No geometry authority, model/host calls,
//! confirmation tokens, document IDs, raw prompts or raw provider logs.
use crate::types::{
    ArrayIntent, ArraySummary, ErrorCode, Fault, Result, Vec3, INTENT_SCHEMA, MAX_SAFE_INTEGER,
    PILOT_MAX_NEW,
};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeSet;

fn invalid(reason: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, reason)
}
fn limit(reason: &str) -> Fault {
    Fault::new(ErrorCode::LimitExceeded, reason)
}
fn finite_vec(v: Vec3) -> bool {
    v.iter().all(|x| x.is_finite())
}
fn canonical_zero(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}
fn signed(v: f64) -> String {
    if v > 0.0 {
        format!("+{v}")
    } else if v < 0.0 {
        format!("−{}", -v)
    } else {
        "0".into()
    }
}
fn displacement(v: Vec3) -> String {
    let nonzero: Vec<_> = v.iter().enumerate().filter(|(_, x)| **x != 0.0).collect();
    if nonzero.len() == 1 {
        let (i, x) = nonzero[0];
        format!("{} {} m", ["X", "Y", "Z"][i], signed(*x))
    } else {
        format!(
            "XYZ [{}, {}, {}] m",
            signed(v[0]),
            signed(v[1]),
            signed(v[2])
        )
    }
}

/// A descriptive local proposal, not a geometry or commit receipt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArrayPreview {
    pub new_count: u64,
    pub total_including_source: u64,
    pub keep_source: bool,
    pub step_m: Vec3,
    pub last_offset_m: Vec3,
    pub step_distance_m: f64,
    pub last_distance_m: f64,
    pub text: String,
}

/// Validate the locally supplied summary against the typed intent. An exact
/// host has its own stricter admission, visible preview and commit boundary.
pub fn describe_array(intent: &ArrayIntent, summary: &ArraySummary) -> Result<ArrayPreview> {
    if intent.schema != INTENT_SCHEMA
        || intent.operation != "array_linear"
        || intent.source != "single_selected_body"
        || intent.frame != "world"
        || intent.total_including_source < 2
        || !finite_vec(intent.step_mm)
        || intent.step_mm.iter().all(|x| *x == 0.0)
    {
        return Err(invalid("无效的阵列预览意图。"));
    }
    let count = intent.total_including_source - 1;
    if count > PILOT_MAX_NEW
        || intent
            .step_mm
            .iter()
            .any(|x| x.abs() > MAX_SAFE_INTEGER as f64 / count as f64)
    {
        return Err(limit("阵列数量或累计偏移超出安全范围。"));
    }
    let step = intent.step_mm.map(|x| canonical_zero(x / 1000.0));
    let last = step.map(|x| canonical_zero(x * count as f64));
    if !finite_vec(step)
        || !finite_vec(last)
        || intent
            .step_mm
            .iter()
            .zip(step)
            .any(|(a, b)| *a != 0.0 && b == 0.0)
        || summary.new_count != count
        || !finite_vec(summary.step_m)
        || !finite_vec(summary.last_offset_m)
        || summary.step_m != step
        || summary.last_offset_m != last
    {
        return Err(invalid("阵列预览摘要与意图不一致。"));
    }
    let step_distance_m = step[0].hypot(step[1]).hypot(step[2]);
    let last_distance_m = last[0].hypot(last[1]).hypot(last[2]);
    if !step_distance_m.is_finite() || !last_distance_m.is_finite() {
        return Err(limit("阵列预览距离超出有限范围。"));
    }
    let text = format!(
        "预览：保留原对象，新增 {count} 个（含原对象共 {} 个）；世界 {}/步，末个偏移 {}。尚未提交。",
        intent.total_including_source, displacement(step), displacement(last)
    );
    Ok(ArrayPreview {
        new_count: count,
        total_including_source: intent.total_including_source,
        keep_source: true,
        step_m: step,
        last_offset_m: last,
        step_distance_m,
        last_distance_m,
        text,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskPhase {
    Local,
    Remote,
    Host,
    UserWait,
}
impl TaskPhase {
    fn index(self) -> usize {
        match self {
            Self::Local => 0,
            Self::Remote => 1,
            Self::Host => 2,
            Self::UserWait => 3,
        }
    }
}
/// Millisecond readings from one monotonic clock, not wall-clock dates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PhaseSpan {
    pub phase: TaskPhase,
    pub start_ms: f64,
    pub end_ms: f64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelOutcome {
    Success,
    Failed,
    Cancelled,
    Timeout,
    Unknown,
}

/// Do not let absent provider counts silently masquerade as explicit null.
fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Option<T>, D::Error> {
    Option::<T>::deserialize(d)
}
/// Adapter-normalized inclusive input tokens: cache/image counts can overlap
/// and must never be added again. Missing measurement remains null.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelCallUsage {
    /// Ephemeral request key for duplicate detection, never returned in metrics.
    pub request_id: String,
    pub outcome: ModelOutcome,
    #[serde(deserialize_with = "nullable")]
    pub input_tokens: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    pub output_tokens: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    pub cache_read_input_tokens: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    pub cache_write_input_tokens: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    pub image_input_tokens: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    pub cost_usd: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskMetricInput {
    pub start_ms: f64,
    pub end_ms: f64,
    pub spans: Vec<PhaseSpan>,
    pub model_calls: Vec<ModelCallUsage>,
}
/// No span is unmeasured (null), except observed zero model requests imply
/// zero remote duration. A recorded zero-length span is explicitly zero.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhaseDurations {
    pub local: Option<f64>,
    pub remote: Option<f64>,
    pub host: Option<f64>,
    pub user_wait: Option<f64>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskUsage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
    pub cache_read_input_tokens: Option<u64>,
    pub cache_write_input_tokens: Option<u64>,
    pub image_input_tokens: Option<u64>,
    pub cost_usd: Option<f64>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskMetrics {
    pub duration_ms: f64,
    pub phase_ms: PhaseDurations,
    pub covered_ms: f64,
    pub unattributed_ms: f64,
    pub model_calls: usize,
    pub successful_model_calls: usize,
    pub unsuccessful_model_calls: usize,
    pub usage: TaskUsage,
}

fn timestamp(t: f64) -> bool {
    t.is_finite() && t >= 0.0
}
fn union_ms(intervals: &[(f64, f64)]) -> f64 {
    let mut sorted = intervals.to_vec();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let Some(&(mut a, mut b)) = sorted.first() else {
        return 0.0;
    };
    let mut total = 0.0;
    for &(start, end) in sorted.iter().skip(1) {
        if start > b {
            total += b - a;
            a = start;
            b = end;
        } else {
            b = b.max(end);
        }
    }
    total + (b - a)
}
fn sum_tokens(values: impl IntoIterator<Item = Option<u64>>) -> Result<Option<u64>> {
    let mut total = 0u64;
    let mut missing = false;
    for v in values {
        match v {
            None => missing = true,
            Some(n) => {
                total = total
                    .checked_add(n)
                    .filter(|&x| x <= MAX_SAFE_INTEGER)
                    .ok_or_else(|| limit("任务 token 总量超出安全整数范围。"))?;
            }
        }
    }
    Ok((!missing).then_some(total))
}
fn sum_cost(values: impl IntoIterator<Item = Option<f64>>) -> Result<Option<f64>> {
    let mut total = 0.0;
    let mut missing = false;
    for v in values {
        match v {
            None => missing = true,
            Some(n) => {
                total += n;
                if !total.is_finite() {
                    return Err(limit("任务费用超出有限范围。"));
                }
            }
        }
    }
    Ok((!missing).then_some(total))
}
fn valid_request_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

/// Aggregate observed intervals without summing overlapping local/remote/host
/// times as though sequential. No raw input is returned; all error messages
/// contain only generic descriptions.
pub fn aggregate_task_metrics(input: &TaskMetricInput) -> Result<TaskMetrics> {
    if !timestamp(input.start_ms)
        || !timestamp(input.end_ms)
        || input.start_ms > input.end_ms
        || input.spans.len() > 4096
        || input.model_calls.len() > 512
    {
        return Err(invalid("无效的任务计量。"));
    }

    let mut phases: [Vec<(f64, f64)>; 4] = std::array::from_fn(|_| Vec::new());
    let mut all = Vec::with_capacity(input.spans.len());
    for span in &input.spans {
        if !timestamp(span.start_ms)
            || !timestamp(span.end_ms)
            || span.start_ms < input.start_ms
            || span.end_ms > input.end_ms
            || span.start_ms > span.end_ms
        {
            return Err(invalid("无效的阶段时间区间。"));
        }
        let row = (span.start_ms, span.end_ms);
        phases[span.phase.index()].push(row);
        all.push(row);
    }
    // A measured remote interval with zero recorded actual calls is
    // contradictory. A call lacking an observed interval is unknown, not zero.
    if input.model_calls.is_empty() && !phases[TaskPhase::Remote.index()].is_empty() {
        return Err(invalid("远程阶段与实际调用次数不一致。"));
    }

    let mut ids = BTreeSet::new();
    let mut successful = 0usize;
    for call in &input.model_calls {
        let subsets = [
            call.cache_read_input_tokens,
            call.cache_write_input_tokens,
            call.image_input_tokens,
        ];
        let counts = [
            call.input_tokens,
            call.output_tokens,
            subsets[0],
            subsets[1],
            subsets[2],
        ];
        if !valid_request_id(&call.request_id)
            || !ids.insert(call.request_id.as_str())
            || counts.into_iter().flatten().any(|x| x > MAX_SAFE_INTEGER)
            || call.cost_usd.is_some_and(|x| !timestamp(x))
            || call
                .input_tokens
                .is_some_and(|n| subsets.into_iter().flatten().any(|x| x > n))
        {
            return Err(invalid("无效或重复的模型调用计量。"));
        }
        if call.outcome == ModelOutcome::Success {
            successful += 1;
        }
    }

    let duration_ms = input.end_ms - input.start_ms;
    let covered_ms = union_ms(&all);
    if !covered_ms.is_finite() || covered_ms > duration_ms {
        return Err(invalid("阶段时间与任务总耗时不一致。"));
    }
    let observed = |phase: TaskPhase| {
        let rows = &phases[phase.index()];
        (!rows.is_empty()).then(|| union_ms(rows))
    };
    let phase_ms = PhaseDurations {
        local: observed(TaskPhase::Local),
        remote: if input.model_calls.is_empty() {
            Some(0.0)
        } else {
            observed(TaskPhase::Remote)
        },
        host: observed(TaskPhase::Host),
        user_wait: observed(TaskPhase::UserWait),
    };
    let input_tokens = sum_tokens(input.model_calls.iter().map(|c| c.input_tokens))?;
    let output_tokens = sum_tokens(input.model_calls.iter().map(|c| c.output_tokens))?;
    // Inclusive input already accounts for any cache and image subcounts.
    let total_tokens = sum_tokens([input_tokens, output_tokens])?;
    Ok(TaskMetrics {
        duration_ms,
        phase_ms,
        covered_ms,
        unattributed_ms: duration_ms - covered_ms,
        model_calls: input.model_calls.len(),
        successful_model_calls: successful,
        unsuccessful_model_calls: input.model_calls.len() - successful,
        usage: TaskUsage {
            input_tokens,
            output_tokens,
            total_tokens,
            cache_read_input_tokens: sum_tokens(
                input.model_calls.iter().map(|c| c.cache_read_input_tokens),
            )?,
            cache_write_input_tokens: sum_tokens(
                input.model_calls.iter().map(|c| c.cache_write_input_tokens),
            )?,
            image_input_tokens: sum_tokens(input.model_calls.iter().map(|c| c.image_input_tokens))?,
            cost_usd: sum_cost(input.model_calls.iter().map(|c| c.cost_usd))?,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::time::Instant;

    fn summary(new_count: u64, step_m: Vec3, last_offset_m: Vec3) -> ArraySummary {
        ArraySummary {
            new_count,
            step_m,
            last_offset_m,
        }
    }
    fn call() -> ModelCallUsage {
        ModelCallUsage {
            request_id: "ephemeral-1".into(),
            outcome: ModelOutcome::Success,
            input_tokens: Some(100),
            output_tokens: Some(20),
            cache_read_input_tokens: Some(80),
            cache_write_input_tokens: Some(10),
            image_input_tokens: Some(50),
            cost_usd: Some(0.01),
        }
    }
    fn span(phase: TaskPhase, a: f64, b: f64) -> PhaseSpan {
        PhaseSpan {
            phase,
            start_ms: a,
            end_ms: b,
        }
    }
    fn input() -> TaskMetricInput {
        TaskMetricInput {
            start_ms: 100.0,
            end_ms: 200.0,
            spans: vec![
                span(TaskPhase::Local, 100.0, 110.0),
                span(TaskPhase::Remote, 110.0, 140.0),
                span(TaskPhase::Remote, 125.0, 150.0),
                span(TaskPhase::Host, 140.0, 160.0),
                span(TaskPhase::UserWait, 160.0, 180.0),
            ],
            model_calls: vec![call()],
        }
    }

    #[test]
    fn c1_c2_local_preview_without_model_host_or_commit() {
        let clock = Instant::now();
        let c1 = describe_array(
            &ArrayIntent::new([8000., 0., 0.], 8),
            &summary(7, [8., 0., 0.], [56., 0., 0.]),
        )
        .unwrap();
        let c2 = describe_array(
            &ArrayIntent::new([6000., 0., 0.], 8),
            &summary(7, [6., 0., 0.], [42., 0., 0.]),
        )
        .unwrap();
        let end = clock.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(c1.new_count, 7);
        assert_eq!(c1.total_including_source, 8);
        assert!(c1.keep_source);
        assert_eq!(c1.last_offset_m, [56., 0., 0.]);
        assert!(c1.text.contains("X +8 m") && c1.text.contains("X +56 m"));
        assert!(c1.text.contains("新增 7 个") && c1.text.contains("尚未提交"));
        assert_eq!(c2.last_offset_m, [42., 0., 0.]);
        assert!(c2.text.contains("X +6 m") && c2.text.contains("X +42 m"));
        let value = serde_json::to_value(&c1).unwrap();
        assert_eq!(value["newCount"], 7);
        assert_eq!(value["keepSource"], true);
        let metrics = aggregate_task_metrics(&TaskMetricInput {
            start_ms: 0.,
            end_ms: end,
            spans: vec![span(TaskPhase::Local, 0., end)],
            model_calls: vec![],
        })
        .unwrap();
        assert_eq!(metrics.duration_ms, end);
        assert_eq!(metrics.phase_ms.local, Some(end));
        assert_eq!(metrics.phase_ms.remote, Some(0.));
        assert_eq!(metrics.phase_ms.host, None);
        assert_eq!(metrics.phase_ms.user_wait, None);
        assert_eq!(metrics.model_calls, 0);
        assert_eq!(metrics.usage.total_tokens, Some(0));
    }

    #[test]
    fn negative_and_vector_offsets_remain_signed() {
        let c3 = describe_array(
            &ArrayIntent::new([-7500., 0., 0.], 5),
            &summary(4, [-7.5, 0., 0.], [-30., 0., 0.]),
        )
        .unwrap();
        assert_eq!(c3.new_count, 4);
        assert_eq!(c3.step_distance_m, 7.5);
        assert_eq!(c3.last_distance_m, 30.);
        assert!(c3.text.contains("X −7.5 m") && c3.text.contains("X −30 m"));
        let vector = describe_array(
            &ArrayIntent::new([3000., -4000., -0.], 3),
            &summary(2, [3., -4., -0.], [6., -8., -0.]),
        )
        .unwrap();
        assert_eq!(vector.last_distance_m, 10.);
        assert_eq!(vector.last_offset_m[2].to_bits(), 0.0f64.to_bits());
        assert!(vector.text.contains("XYZ [+6, −8, 0] m"));
    }

    #[test]
    fn invalid_or_stale_summary_and_unsupported_intents_refuse() {
        let base = ArrayIntent::new([8000., 0., 0.], 8);
        let correct = summary(7, [8., 0., 0.], [56., 0., 0.]);
        for bad in [
            summary(8, [8., 0., 0.], [56., 0., 0.]),
            summary(7, [8000., 0., 0.], [56., 0., 0.]),
            summary(7, [8., 0., 0.], [-56., 0., 0.]),
            summary(7, [8., 0., 0.], [f64::NAN, 0., 0.]),
        ] {
            assert!(describe_array(&base, &bad).is_err());
        }
        for bad in [
            ArrayIntent::new([8000., 0., 0.], 258),
            ArrayIntent::new([8000., 0., 0.], 1),
            ArrayIntent::new([0., 0., 0.], 8),
            ArrayIntent::new([f64::INFINITY, 0., 0.], 8),
            ArrayIntent::new([f64::from_bits(1), 0., 0.], 8),
            ArrayIntent::new([MAX_SAFE_INTEGER as f64, 0., 0.], 8),
        ] {
            assert!(describe_array(&bad, &correct).is_err());
        }
        let mut malformed = base;
        malformed.frame = "local".into();
        assert!(describe_array(&malformed, &correct).is_err());
        // The typed wire rejects raw IDs and geometry rather than echoing.
        let mut raw = serde_json::to_value(correct).unwrap();
        raw["rawGeometry"] = json!([1, 2, 3]);
        assert!(serde_json::from_value::<ArraySummary>(raw).is_err());
        let mut raw_intent = serde_json::to_value(ArrayIntent::new([8000., 0., 0.], 8)).unwrap();
        raw_intent["objectId"] = json!("not-a-slot");
        assert!(serde_json::from_value::<ArrayIntent>(raw_intent).is_err());
    }

    #[test]
    fn task_wall_and_phase_union_cache_image_are_not_double_counted() {
        let x = input();
        let m = aggregate_task_metrics(&x).unwrap();
        assert_eq!(m.duration_ms, 100.);
        assert_eq!(
            m.phase_ms,
            PhaseDurations {
                local: Some(10.),
                remote: Some(40.),
                host: Some(20.),
                user_wait: Some(20.)
            }
        );
        assert_eq!(m.covered_ms, 80.);
        assert_eq!(m.unattributed_ms, 20.);
        assert_eq!(m.usage.total_tokens, Some(120));
        assert_eq!(m.usage.cache_read_input_tokens, Some(80));
        assert_eq!(m.usage.image_input_tokens, Some(50));
        let j = serde_json::to_value(&m).unwrap();
        assert_eq!(j["phaseMs"]["user_wait"], 20.);
        assert_eq!(j["modelCalls"], 1);
        assert!(!j.to_string().contains("ephemeral-1"));
        let mut reordered = x.clone();
        reordered.spans.reverse();
        reordered.spans.push(x.spans[0].clone());
        assert_eq!(aggregate_task_metrics(&reordered).unwrap(), m);
    }

    #[test]
    fn unknown_usage_retry_and_unmeasured_phase_remain_null() {
        let mut x = input();
        let mut failed = call();
        failed.request_id = "timeout-1".into();
        failed.outcome = ModelOutcome::Timeout;
        failed.input_tokens = None;
        failed.output_tokens = None;
        failed.cost_usd = None;
        failed.cache_read_input_tokens = None;
        failed.cache_write_input_tokens = None;
        failed.image_input_tokens = None;
        x.model_calls.insert(0, failed);
        let m = aggregate_task_metrics(&x).unwrap();
        assert_eq!(
            (
                m.model_calls,
                m.successful_model_calls,
                m.unsuccessful_model_calls
            ),
            (2, 1, 1)
        );
        assert_eq!(
            m.usage,
            TaskUsage {
                input_tokens: None,
                output_tokens: None,
                total_tokens: None,
                cache_read_input_tokens: None,
                cache_write_input_tokens: None,
                image_input_tokens: None,
                cost_usd: None
            }
        );
        let mut partial = call();
        partial.request_id = "retry".into();
        partial.outcome = ModelOutcome::Failed;
        partial.output_tokens = None;
        partial.cost_usd = Some(0.02);
        x.model_calls = vec![call(), partial];
        x.spans.clear();
        let m = aggregate_task_metrics(&x).unwrap();
        assert_eq!(
            m.phase_ms,
            PhaseDurations {
                local: None,
                remote: None,
                host: None,
                user_wait: None
            }
        );
        assert_eq!(m.usage.input_tokens, Some(200));
        assert_eq!(m.usage.output_tokens, None);
        assert_eq!(m.usage.total_tokens, None);
        assert_eq!(m.usage.cost_usd, Some(0.03));
        assert_eq!(m.covered_ms, 0.);
        assert_eq!(m.unattributed_ms, 100.);
        let wire = serde_json::to_value(m).unwrap();
        assert_eq!(wire["phaseMs"]["remote"], Value::Null);
        assert_eq!(wire["usage"]["totalTokens"], Value::Null);
    }

    #[test]
    fn zero_requests_is_known_zero_but_other_unobserved_phases_are_not() {
        let m = aggregate_task_metrics(&TaskMetricInput {
            start_ms: 10.,
            end_ms: 10.,
            spans: vec![],
            model_calls: vec![],
        })
        .unwrap();
        assert_eq!(
            m.phase_ms,
            PhaseDurations {
                local: None,
                remote: Some(0.),
                host: None,
                user_wait: None
            }
        );
        assert_eq!(
            m.usage,
            TaskUsage {
                input_tokens: Some(0),
                output_tokens: Some(0),
                total_tokens: Some(0),
                cache_read_input_tokens: Some(0),
                cache_write_input_tokens: Some(0),
                image_input_tokens: Some(0),
                cost_usd: Some(0.)
            }
        );
        let observed = aggregate_task_metrics(&TaskMetricInput {
            start_ms: 10.,
            end_ms: 10.,
            spans: vec![span(TaskPhase::Local, 10., 10.)],
            model_calls: vec![],
        })
        .unwrap();
        assert_eq!(observed.phase_ms.local, Some(0.));
    }

    #[test]
    fn malformed_metrics_duplicate_request_and_unsafe_counts_refuse() {
        let original = input();
        let mut invalids = vec![];
        let mut x = original.clone();
        x.start_ms = -1.;
        invalids.push(x);
        let mut x = original.clone();
        x.end_ms = f64::NAN;
        invalids.push(x);
        let mut x = original.clone();
        x.end_ms = 99.;
        invalids.push(x);
        let mut x = original.clone();
        x.spans.push(span(TaskPhase::Local, 99., 150.));
        invalids.push(x);
        let mut x = original.clone();
        x.spans.push(span(TaskPhase::Host, 150., 149.));
        invalids.push(x);
        let mut x = original.clone();
        x.model_calls.clear();
        invalids.push(x);
        let mut x = original.clone();
        x.model_calls.push(call());
        invalids.push(x);
        let mut x = original.clone();
        x.model_calls[0].request_id = "private text".into();
        invalids.push(x);
        let mut x = original.clone();
        x.model_calls[0].input_tokens = Some(MAX_SAFE_INTEGER + 1);
        invalids.push(x);
        let mut x = original.clone();
        x.model_calls[0].image_input_tokens = Some(101);
        invalids.push(x);
        let mut x = original.clone();
        x.model_calls[0].cost_usd = Some(f64::INFINITY);
        invalids.push(x);
        let mut x = original.clone();
        x.model_calls[0].input_tokens = Some(MAX_SAFE_INTEGER);
        invalids.push(x); // input+output overflow
        for x in invalids {
            let err = aggregate_task_metrics(&x).unwrap_err();
            assert!(!err.message.contains("private text"));
        }
        let mut raw = serde_json::to_value(&original).unwrap();
        raw["rawPrompt"] = json!("private");
        assert!(serde_json::from_value::<TaskMetricInput>(raw).is_err());
        let mut raw = serde_json::to_value(call()).unwrap();
        raw.as_object_mut().unwrap().remove("cacheReadInputTokens");
        assert!(serde_json::from_value::<ModelCallUsage>(raw).is_err());
        let mut raw = serde_json::to_value(call()).unwrap();
        raw["outputTokens"] = json!(1.5);
        assert!(serde_json::from_value::<ModelCallUsage>(raw).is_err());
        assert!(serde_json::from_str::<TaskMetricInput>(
            r#"{"startMs":0,"endMs":1,"spans":[],"modelCalls":[],"geometry":[1]}"#
        )
        .is_err());
    }
}
