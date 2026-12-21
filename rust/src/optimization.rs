//! Constrained one-axis conceptual column grid comparison.
//! Exact integer millimetres; no host bindings, engineering compliance,
//! editing of a previously committed grid, or global design optimization.
use crate::{
    optimization_evidence::{
        validate_optimization, ComparisonScope, GridComparison, GridMetrics, OptimizationRequest,
        WorldAxis,
    },
    types::{ArrayIntent, ErrorCode, Fault, Result},
};
use serde::Serialize;

const MAX_CONCEPT_SPAN_MM: u64 = 1_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GridAssessment {
    pub feasible: bool,
    pub clear_gap_shortfall_mm: u64,
    /// None means the caller explicitly declared no extra span limit.
    pub max_span_excess_mm: Option<u64>,
    /// Numeric scope guard, not a real site constraint or planning rule.
    pub arithmetic_span_limit_excess_mm: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OptimizationDisposition {
    Compressed,
    AlreadyOptimal,
    CorrectedGrowingSpan,
    Conflict,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimizationOutcome {
    pub comparison: GridComparison,
    pub baseline_assessment: GridAssessment,
    pub candidate_assessment: GridAssessment,
    pub disposition: OptimizationDisposition,
    /// Reference proposal for a separate, isolated fresh source scene.
    /// It can violate the input design constraints and is not a recommendation.
    pub baseline_intent: ArrayIntent,
    /// Only present if the mathematical candidate meets every explicit
    /// constraint and bounded arithmetic scope. Not an executable command.
    pub candidate_intent: Option<ArrayIntent>,
    pub isolated_new_source_only: bool,
    pub existing_array_edit_supported: bool,
    pub execution_authorized: bool,
}

fn limit(s: &str) -> Fault {
    Fault::new(ErrorCode::LimitExceeded, s)
}
fn metrics(count: u64, width: u64, spacing: u64) -> Result<GridMetrics> {
    let clear_gap_mm = spacing
        .checked_sub(width)
        .ok_or_else(|| Fault::new(ErrorCode::InvalidIntent, "柱网中心距小于柱宽，基准柱重叠。"))?;
    let span_mm = count
        .checked_sub(1)
        .and_then(|n| n.checked_mul(spacing))
        .and_then(|v| v.checked_add(width))
        .ok_or_else(|| limit("柱网跨度超出数值范围。"))?;
    Ok(GridMetrics {
        spacing_mm: spacing,
        clear_gap_mm,
        span_mm,
    })
}
fn assessment(m: &GridMetrics, min_gap: u64, max_span: Option<u64>) -> GridAssessment {
    let clear_gap_shortfall_mm = min_gap.saturating_sub(m.clear_gap_mm);
    let max_span_excess_mm = max_span.map(|v| m.span_mm.saturating_sub(v));
    let arithmetic_span_limit_excess_mm = m.span_mm.saturating_sub(MAX_CONCEPT_SPAN_MM);
    GridAssessment {
        feasible: clear_gap_shortfall_mm == 0
            && max_span_excess_mm.unwrap_or(0) == 0
            && arithmetic_span_limit_excess_mm == 0,
        clear_gap_shortfall_mm,
        max_span_excess_mm,
        arithmetic_span_limit_excess_mm,
    }
}
fn proposal(axis: &WorldAxis, spacing_mm: u64, count: u64) -> ArrayIntent {
    // Only bounded, safe integer spacing reaches this function.
    let p = spacing_mm as f64;
    let step = match axis {
        WorldAxis::PositiveX => [p, 0., 0.],
        WorldAxis::NegativeX => [-p, 0., 0.],
        WorldAxis::PositiveY => [0., p, 0.],
        WorldAxis::NegativeY => [0., -p, 0.],
    };
    ArrayIntent::new(step, count)
}

/// For fixed count n>=2, width w and common pitch p, span = w+(n-1)p.
/// Clear gap p-w >= g requires p>=w+g. The least feasible span is attained
/// at exactly p=w+g, because n-1>0. An incompatible cap cannot be met by
/// shortening any other pitch without violating the given minimum gap.
pub fn optimize_column_grid(request: &OptimizationRequest) -> Result<OptimizationOutcome> {
    validate_optimization(request)?;
    let b = &request.baseline;
    let c = &request.constraints;
    let baseline = metrics(b.count_including_source, b.column_width_mm, b.spacing_mm)?;
    let candidate_spacing = b
        .column_width_mm
        .checked_add(c.min_clear_gap_mm)
        .ok_or_else(|| limit("要求的柱宽加净距超出数值范围。"))?;
    let candidate = metrics(
        b.count_including_source,
        b.column_width_mm,
        candidate_spacing,
    )?;
    let baseline_assessment = assessment(&baseline, c.min_clear_gap_mm, c.max_span_mm);
    let candidate_assessment = assessment(&candidate, c.min_clear_gap_mm, c.max_span_mm);
    let reduction = i128::from(baseline.span_mm) - i128::from(candidate.span_mm);
    let span_reduction_mm = i64::try_from(reduction).map_err(|_| limit("跨度差超出数值范围。"))?;
    let disposition = if !candidate_assessment.feasible {
        OptimizationDisposition::Conflict
    } else if span_reduction_mm > 0 {
        OptimizationDisposition::Compressed
    } else if span_reduction_mm < 0 {
        OptimizationDisposition::CorrectedGrowingSpan
    } else {
        OptimizationDisposition::AlreadyOptimal
    };
    let baseline_intent = proposal(&b.axis, b.spacing_mm, b.count_including_source);
    let candidate_intent = candidate_assessment
        .feasible
        .then(|| proposal(&b.axis, candidate_spacing, b.count_including_source));
    Ok(OptimizationOutcome {
        comparison: GridComparison {
            baseline,
            candidate,
            span_reduction_mm,
            scope: ComparisonScope::ConditionalConceptualOnly,
        },
        baseline_assessment,
        candidate_assessment,
        disposition,
        baseline_intent,
        candidate_intent,
        isolated_new_source_only: true,
        existing_array_edit_supported: false,
        execution_authorized: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::optimization_evidence::{
        parse_optimization, BaselineEvidence, ColumnGridBaseline, GridConstraints,
        OptimizationObjective, OPTIMIZATION_SCHEMA,
    };
    fn request() -> OptimizationRequest {
        OptimizationRequest {
            schema: OPTIMIZATION_SCHEMA.into(),
            objective: OptimizationObjective::CompressSpan,
            baseline: ColumnGridBaseline {
                source: "single_selected_column".into(),
                evidence: BaselineEvidence::CallerDeclared,
                count_including_source: 8,
                axis: WorldAxis::PositiveX,
                spacing_mm: 8000,
                column_width_mm: 500,
            },
            constraints: GridConstraints {
                min_clear_gap_mm: 5500,
                max_span_mm: Some(42500),
                preserve_source: true,
                preserve_count: true,
                preserve_column_width: true,
                protect_unselected: true,
            },
        }
    }
    #[test]
    fn c1_c2_independent_reference_comparison_and_exact_cap() {
        let r = optimize_column_grid(&request()).unwrap();
        assert_eq!(
            r.comparison.baseline,
            GridMetrics {
                spacing_mm: 8000,
                clear_gap_mm: 7500,
                span_mm: 56500
            }
        );
        assert_eq!(
            r.comparison.candidate,
            GridMetrics {
                spacing_mm: 6000,
                clear_gap_mm: 5500,
                span_mm: 42500
            }
        );
        assert_eq!(r.comparison.span_reduction_mm, 14000);
        assert!(!r.baseline_assessment.feasible);
        assert_eq!(r.baseline_assessment.max_span_excess_mm, Some(14000));
        assert!(r.candidate_assessment.feasible);
        assert_eq!(r.disposition, OptimizationDisposition::Compressed);
        assert_eq!(r.baseline_intent, ArrayIntent::new([8000., 0., 0.], 8));
        assert_eq!(
            r.candidate_intent,
            Some(ArrayIntent::new([6000., 0., 0.], 8))
        );
        assert!(
            r.isolated_new_source_only
                && !r.existing_array_edit_supported
                && !r.execution_authorized
        );
    }
    #[test]
    fn impossible_cap_is_reported_without_candidate_intent() {
        let mut p = request();
        p.constraints.max_span_mm = Some(42499);
        let r = optimize_column_grid(&p).unwrap();
        assert_eq!(r.disposition, OptimizationDisposition::Conflict);
        assert_eq!(r.candidate_assessment.max_span_excess_mm, Some(1));
        assert!(!r.candidate_assessment.feasible);
        assert_eq!(r.candidate_intent, None);
        assert_eq!(r.comparison.candidate.span_mm, 42500);
    }
    #[test]
    fn generic_variants_negative_axis_and_growing_correction() {
        let mut p = request();
        p.baseline.count_including_source = 3;
        p.baseline.column_width_mm = 750;
        p.baseline.spacing_mm = 1000;
        p.baseline.axis = WorldAxis::NegativeY;
        p.constraints.min_clear_gap_mm = 1500;
        p.constraints.max_span_mm = None;
        let r = optimize_column_grid(&p).unwrap();
        assert_eq!(
            r.comparison.baseline,
            GridMetrics {
                spacing_mm: 1000,
                clear_gap_mm: 250,
                span_mm: 2750
            }
        );
        assert_eq!(
            r.comparison.candidate,
            GridMetrics {
                spacing_mm: 2250,
                clear_gap_mm: 1500,
                span_mm: 5250
            }
        );
        assert_eq!(r.comparison.span_reduction_mm, -2500);
        assert_eq!(r.baseline_assessment.clear_gap_shortfall_mm, 1250);
        assert_eq!(r.candidate_assessment.max_span_excess_mm, None);
        assert_eq!(r.disposition, OptimizationDisposition::CorrectedGrowingSpan);
        assert_eq!(
            r.candidate_intent,
            Some(ArrayIntent::new([0., -2250., 0.], 3))
        );
        p.baseline.spacing_mm = 2250;
        let r = optimize_column_grid(&p).unwrap();
        assert_eq!(r.disposition, OptimizationDisposition::AlreadyOptimal);
        assert_eq!(r.comparison.span_reduction_mm, 0);
        p.baseline.axis = WorldAxis::NegativeX;
        assert_eq!(
            optimize_column_grid(&p).unwrap().candidate_intent,
            Some(ArrayIntent::new([-2250., 0., 0.], 3))
        );
        p.baseline.axis = WorldAxis::PositiveY;
        assert_eq!(
            optimize_column_grid(&p).unwrap().candidate_intent,
            Some(ArrayIntent::new([0., 2250., 0.], 3))
        );
    }
    #[test]
    fn bounds_invalid_overlap_and_unsupported_constraints_refuse() {
        let mut p = request();
        p.baseline.count_including_source = 258;
        assert!(optimize_column_grid(&p).is_err());
        p = request();
        p.baseline.column_width_mm = 0;
        assert!(optimize_column_grid(&p).is_err());
        p = request();
        p.baseline.spacing_mm = 499;
        assert!(optimize_column_grid(&p).is_err());
        p = request();
        p.constraints.min_clear_gap_mm = 0;
        assert!(optimize_column_grid(&p).is_err());
        p = request();
        p.constraints.preserve_count = false;
        assert!(optimize_column_grid(&p).is_err());
        p = request();
        p.constraints.protect_unselected = false;
        assert!(optimize_column_grid(&p).is_err());
        p = request();
        p.baseline.spacing_mm = u64::MAX;
        assert!(optimize_column_grid(&p).is_err());
        assert!(metrics(u64::MAX, 1, u64::MAX).is_err());
        p = request();
        p.constraints.min_clear_gap_mm = 1_000_000_000;
        p.constraints.max_span_mm = None;
        // Contract may itself reject this candidate arithmetic scope. If
        // admitted, solver must report conflict, never generate an intent.
        match optimize_column_grid(&p) {
            Err(_) => {}
            Ok(r) => {
                assert_eq!(r.disposition, OptimizationDisposition::Conflict);
                assert!(r.candidate_intent.is_none());
                assert!(r.candidate_assessment.arithmetic_span_limit_excess_mm > 0);
            }
        }
    }
    #[test]
    fn explicit_null_maximum_is_not_missing_constraint() {
        let mut p = request();
        p.constraints.max_span_mm = None;
        let v = serde_json::to_value(&p).unwrap();
        let r = parse_optimization(&v.to_string()).unwrap();
        assert_eq!(r.constraints.max_span_mm, None);
        let mut missing = v.clone();
        missing["constraints"]
            .as_object_mut()
            .unwrap()
            .remove("maxSpanMm");
        assert!(parse_optimization(&missing.to_string()).is_err());
        let mut missing = v;
        missing["constraints"]
            .as_object_mut()
            .unwrap()
            .remove("minClearGapMm");
        assert!(parse_optimization(&missing.to_string()).is_err());
    }
}
