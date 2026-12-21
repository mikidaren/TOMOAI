//! Independent integer interval oracle for one-axis conceptual optimization.
use serde_json::{json, Value};
use tomoai_core::{
    optimization::{optimize_column_grid, OptimizationDisposition},
    optimization_evidence::{
        parse_optimization, BaselineEvidence, ColumnGridBaseline, ComparisonScope, GridConstraints,
        OptimizationObjective, OptimizationRequest, WorldAxis, OPTIMIZATION_SCHEMA,
    },
};
fn req(n: u64, w: u64, p: u64, g: u64, cap: Option<u64>, axis: WorldAxis) -> OptimizationRequest {
    OptimizationRequest {
        schema: OPTIMIZATION_SCHEMA.into(),
        objective: OptimizationObjective::CompressSpan,
        baseline: ColumnGridBaseline {
            source: "single_selected_column".into(),
            evidence: BaselineEvidence::CallerDeclared,
            count_including_source: n,
            axis,
            spacing_mm: p,
            column_width_mm: w,
        },
        constraints: GridConstraints {
            min_clear_gap_mm: g,
            max_span_mm: cap,
            preserve_source: true,
            preserve_count: true,
            preserve_column_width: true,
            protect_unselected: true,
        },
    }
}
// Independent row occupancy: measure intervals rather than repeat solver formula.
fn intervals(n: u64, w: u64, p: u64) -> (u64, u64) {
    let bounds: Vec<_> = (0..n).map(|i| (i * p, i * p + w)).collect();
    let span =
        bounds.iter().map(|x| x.1).max().unwrap() - bounds.iter().map(|x| x.0).min().unwrap();
    let gap = bounds.windows(2).map(|x| x[1].0 - x[0].1).min().unwrap();
    (span, gap)
}
fn axis_vec(axis: &WorldAxis, p: u64) -> [f64; 3] {
    let q = p as f64;
    match axis {
        WorldAxis::PositiveX => [q, 0., 0.],
        WorldAxis::NegativeX => [-q, 0., 0.],
        WorldAxis::PositiveY => [0., q, 0.],
        WorldAxis::NegativeY => [0., -q, 0.],
    }
}
fn pilot_case(id: &str) -> Value {
    let v: Value =
        serde_json::from_str(include_str!("../benchmarks/pilot/TOMO-AI-pilot.json")).unwrap();
    v["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == id)
        .unwrap()
        .clone()
}
fn pilot_intent(i: &tomoai_core::types::ArrayIntent, id: &str) {
    let c = pilot_case(id);
    let pts = c["copy_min_mm"].as_array().unwrap();
    assert_eq!(i.total_including_source, pts.len() as u64 + 1);
    for (k, p) in pts.iter().enumerate() {
        for a in 0..3 {
            assert_eq!(i.step_mm[a] * (k + 1) as f64, p[a].as_f64().unwrap());
        }
    }
}
#[test]
fn original_pilot_c1_c2_concept_only() {
    let r = optimize_column_grid(&req(8, 500, 8000, 5500, None, WorldAxis::PositiveX)).unwrap();
    assert_eq!(
        r.comparison.scope,
        ComparisonScope::ConditionalConceptualOnly
    );
    assert_eq!(
        (
            r.comparison.baseline.span_mm,
            r.comparison.baseline.clear_gap_mm
        ),
        (56500, 7500)
    );
    assert_eq!(
        (
            r.comparison.candidate.span_mm,
            r.comparison.candidate.clear_gap_mm
        ),
        (42500, 5500)
    );
    assert_eq!(r.comparison.span_reduction_mm, 14000);
    assert_eq!(r.disposition, OptimizationDisposition::Compressed);
    assert!(r.baseline_assessment.feasible && r.candidate_assessment.feasible);
    assert_eq!(r.baseline_assessment.max_span_excess_mm, None);
    assert!(
        r.isolated_new_source_only && !r.existing_array_edit_supported && !r.execution_authorized
    );
    pilot_intent(&r.baseline_intent, "C1");
    pilot_intent(r.candidate_intent.as_ref().unwrap(), "C2");
}
#[test]
fn independent_small_interval_enumeration_signed_axes_and_caps() {
    for n in 2..=8 {
        for w in 1..=5 {
            for g in 1..=7 {
                for b in w..=w + g + 3 {
                    let (base_span, base_gap) = intervals(n, w, b);
                    let first = (w..=20).find(|p| intervals(n, w, *p).1 >= g).unwrap();
                    let (candidate_span, candidate_gap) = intervals(n, w, first);
                    for cap in [None, Some(candidate_span), Some(candidate_span - 1)] {
                        let axis = if (n + w + g + b) % 2 == 0 {
                            WorldAxis::NegativeY
                        } else {
                            WorldAxis::PositiveX
                        };
                        let r = optimize_column_grid(&req(n, w, b, g, cap, axis)).unwrap();
                        assert_eq!(
                            (
                                r.comparison.baseline.span_mm,
                                r.comparison.baseline.clear_gap_mm
                            ),
                            (base_span, base_gap)
                        );
                        assert_eq!(
                            (
                                r.comparison.candidate.spacing_mm,
                                r.comparison.candidate.span_mm,
                                r.comparison.candidate.clear_gap_mm
                            ),
                            (first, candidate_span, candidate_gap)
                        );
                        assert_eq!(
                            r.comparison.span_reduction_mm,
                            base_span as i64 - candidate_span as i64
                        );
                        let feasible = (w..=20).find(|p| {
                            let (span, gap) = intervals(n, w, *p);
                            gap >= g && cap.map_or(true, |c| span <= c)
                        });
                        assert_eq!(r.candidate_assessment.feasible, feasible.is_some());
                        assert_eq!(
                            r.baseline_assessment.clear_gap_shortfall_mm,
                            g.saturating_sub(base_gap)
                        );
                        assert_eq!(
                            r.baseline_assessment.max_span_excess_mm,
                            cap.map(|max| base_span.saturating_sub(max))
                        );
                        assert_eq!(
                            r.candidate_assessment.max_span_excess_mm,
                            cap.map(|max| candidate_span.saturating_sub(max))
                        );
                        assert_eq!(
                            r.baseline_assessment.feasible,
                            base_gap >= g && cap.map_or(true, |c| base_span <= c)
                        );
                        assert_eq!(r.baseline_intent.total_including_source, n);
                        assert_eq!(r.baseline_intent.step_mm, axis_vec(&axis, b));
                        match feasible {
                            None => {
                                assert_eq!(r.disposition, OptimizationDisposition::Conflict);
                                assert!(r.candidate_intent.is_none());
                            }
                            Some(p) => {
                                let c = r.candidate_intent.unwrap();
                                assert_eq!(c.total_including_source, n);
                                assert_eq!(c.step_mm, axis_vec(&axis, p));
                                assert_eq!(
                                    r.disposition,
                                    match base_span.cmp(&candidate_span) {
                                        std::cmp::Ordering::Greater =>
                                            OptimizationDisposition::Compressed,
                                        std::cmp::Ordering::Equal =>
                                            OptimizationDisposition::AlreadyOptimal,
                                        std::cmp::Ordering::Less =>
                                            OptimizationDisposition::CorrectedGrowingSpan,
                                    }
                                );
                            }
                        }
                        assert!(!r.execution_authorized && !r.existing_array_edit_supported);
                    }
                }
            }
        }
    }
}
#[test]
fn explicit_conflict_and_boundary_counts() {
    let r =
        optimize_column_grid(&req(8, 500, 8000, 5500, Some(42500), WorldAxis::NegativeX)).unwrap();
    assert!(!r.baseline_assessment.feasible);
    assert_eq!(r.baseline_assessment.max_span_excess_mm, Some(14000));
    assert!(r.candidate_assessment.feasible);
    assert_eq!(r.candidate_intent.unwrap().step_mm, [-6000., 0., 0.]);
    let r =
        optimize_column_grid(&req(8, 500, 8000, 5500, Some(42499), WorldAxis::PositiveY)).unwrap();
    assert_eq!(r.disposition, OptimizationDisposition::Conflict);
    assert_eq!(r.candidate_assessment.max_span_excess_mm, Some(1));
    assert!(r.candidate_intent.is_none());
    let r = optimize_column_grid(&req(257, 500, 8000, 1, None, WorldAxis::PositiveY)).unwrap();
    assert_eq!(
        (
            r.comparison.candidate.spacing_mm,
            r.comparison.candidate.span_mm
        ),
        (501, 128756)
    );
    assert_eq!(r.candidate_intent.unwrap().total_including_source, 257);
    assert!(optimize_column_grid(&req(258, 500, 8000, 1, None, WorldAxis::PositiveX)).is_err());
    assert!(optimize_column_grid(&req(1, 500, 8000, 1, None, WorldAxis::PositiveX)).is_err());
    assert!(optimize_column_grid(&req(8, 0, 8000, 1, None, WorldAxis::PositiveX)).is_err());
    assert!(optimize_column_grid(&req(8, 500, 499, 1, None, WorldAxis::PositiveX)).is_err());
    let r = optimize_column_grid(&req(
        257,
        1_000_000_000,
        1_000_000_000,
        1,
        None,
        WorldAxis::PositiveX,
    ));
    if let Ok(r) = r {
        assert!(!r.candidate_assessment.feasible);
        assert!(r.candidate_intent.is_none());
    }
    let mut q = req(8, 500, 8000, 5500, None, WorldAxis::PositiveX);
    q.constraints.preserve_source = false;
    assert!(optimize_column_grid(&q).is_err());
    q.constraints.preserve_source = true;
    q.constraints.protect_unselected = false;
    assert!(optimize_column_grid(&q).is_err());
    let mut raw =
        serde_json::to_value(req(8, 500, 8000, 5500, None, WorldAxis::PositiveX)).unwrap();
    raw["constraints"]
        .as_object_mut()
        .unwrap()
        .remove("maxSpanMm");
    assert!(parse_optimization(&raw.to_string()).is_err());
    raw["constraints"]["maxSpanMm"] = Value::Null;
    raw["executionAuthorized"] = json!(true);
    assert!(parse_optimization(&raw.to_string()).is_err());
}
