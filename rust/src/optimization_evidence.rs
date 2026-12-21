//! Caller-declared bounded column-grid conceptual optimization data.
//! No geometry inspection, load/code compliance proof, or host authority.
use crate::types::{ErrorCode, Fault, Result, PILOT_MAX_NEW};
use serde::{
    de::{value::MapAccessDeserializer, MapAccess, Visitor},
    Deserialize, Deserializer, Serialize,
};
use std::{fmt, marker::PhantomData};
pub const OPTIMIZATION_SCHEMA: &str = "tomoai.optimization-evidence/1";
pub const MAX_GRID_MM: u64 = 1_000_000_000;
const MAX_JSON: usize = 16 * 1024;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptimizationObjective {
    CompressSpan,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorldAxis {
    PositiveX,
    NegativeX,
    PositiveY,
    NegativeY,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BaselineEvidence {
    CallerDeclared,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ColumnGridBaseline {
    pub source: String,
    pub evidence: BaselineEvidence,
    pub count_including_source: u64,
    pub axis: WorldAxis,
    pub spacing_mm: u64,
    pub column_width_mm: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GridConstraints {
    pub min_clear_gap_mm: u64,
    #[serde(deserialize_with = "explicit_option")]
    pub max_span_mm: Option<u64>,
    pub preserve_source: bool,
    pub preserve_count: bool,
    pub preserve_column_width: bool,
    pub protect_unselected: bool,
}
fn explicit_option<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<u64>, D::Error> {
    Option::<u64>::deserialize(d)
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OptimizationRequest {
    pub schema: String,
    pub objective: OptimizationObjective,
    #[serde(deserialize_with = "named")]
    pub baseline: ColumnGridBaseline,
    #[serde(deserialize_with = "named")]
    pub constraints: GridConstraints,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GridMetrics {
    pub spacing_mm: u64,
    pub clear_gap_mm: u64,
    pub span_mm: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ComparisonScope {
    ConditionalConceptualOnly,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GridComparison {
    pub baseline: GridMetrics,
    pub candidate: GridMetrics,
    pub span_reduction_mm: i64,
    pub scope: ComparisonScope,
}
struct Named<T>(T);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Named<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = Named<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("named optimization evidence record")
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                m: M,
            ) -> std::result::Result<Self::Value, M::Error> {
                T::deserialize(MapAccessDeserializer::new(m)).map(Named)
            }
        }
        d.deserialize_map(V(PhantomData))
    }
}
fn named<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> std::result::Result<T, D::Error> {
    Named::<T>::deserialize(d).map(|Named(v)| v)
}
fn invalid(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn limit(s: &str) -> Fault {
    Fault::new(ErrorCode::LimitExceeded, s)
}
pub fn validate_optimization(r: &OptimizationRequest) -> Result<()> {
    let b = &r.baseline;
    let c = &r.constraints;
    if r.schema != OPTIMIZATION_SCHEMA
        || b.source != "single_selected_column"
        || b.count_including_source < 2
        || b.column_width_mm == 0
        || b.spacing_mm < b.column_width_mm
        || c.min_clear_gap_mm == 0
        || c.max_span_mm == Some(0)
        || !c.preserve_source
        || !c.preserve_count
        || !c.preserve_column_width
        || !c.protect_unselected
    {
        return Err(invalid(
            "invalid grid baseline, explicit objective constraint or protection",
        ));
    }
    if b.count_including_source > PILOT_MAX_NEW + 1
        || b.column_width_mm > MAX_GRID_MM
        || b.spacing_mm > MAX_GRID_MM
        || c.min_clear_gap_mm > MAX_GRID_MM
        || c.max_span_mm.is_some_and(|m| m > MAX_GRID_MM)
    {
        return Err(limit("grid dimensions or column count exceed bounds"));
    }
    if b.spacing_mm
        .checked_mul(b.count_including_source - 1)
        .and_then(|v| v.checked_add(b.column_width_mm))
        .is_none_or(|v| v > MAX_GRID_MM)
    {
        return Err(limit("baseline envelope span exceeds bound"));
    }
    Ok(())
}
pub fn parse_optimization(raw: &str) -> Result<OptimizationRequest> {
    if raw.len() > MAX_JSON {
        return Err(limit("optimization JSON exceeds budget"));
    }
    let Named(r) = serde_json::from_str::<Named<OptimizationRequest>>(raw)
        .map_err(|_| invalid("strict named optimization JSON required"))?;
    validate_optimization(&r)?;
    Ok(r)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> OptimizationRequest {
        OptimizationRequest {
            schema: OPTIMIZATION_SCHEMA.into(),
            objective: OptimizationObjective::CompressSpan,
            baseline: ColumnGridBaseline {
                source: "single_selected_column".into(),
                evidence: BaselineEvidence::CallerDeclared,
                count_including_source: 6,
                axis: WorldAxis::PositiveX,
                spacing_mm: 6000,
                column_width_mm: 400,
            },
            constraints: GridConstraints {
                min_clear_gap_mm: 4000,
                max_span_mm: Some(25000),
                preserve_source: true,
                preserve_count: true,
                preserve_column_width: true,
                protect_unselected: true,
            },
        }
    }
    #[test]
    fn explicit_objective_and_baseline() {
        let r = fixture();
        assert_eq!(
            parse_optimization(&serde_json::to_string(&r).unwrap()).unwrap(),
            r
        );
        let mut alt = r;
        alt.baseline.axis = WorldAxis::NegativeY;
        alt.baseline.count_including_source = 3;
        alt.constraints.max_span_mm = None;
        assert!(validate_optimization(&alt).is_ok());
        assert!(parse_optimization(&serde_json::to_string(&alt).unwrap()).is_ok());
        let mut wire = serde_json::to_value(&alt).unwrap();
        wire["constraints"]
            .as_object_mut()
            .unwrap()
            .remove("maxSpanMm");
        assert!(parse_optimization(&wire.to_string()).is_err());
    }
    #[test]
    fn geometry_and_protection() {
        let mut r = fixture();
        r.baseline.spacing_mm = 399;
        assert!(validate_optimization(&r).is_err());
        r.baseline.spacing_mm = 400;
        assert!(validate_optimization(&r).is_ok());
        r.constraints.min_clear_gap_mm = 0;
        assert!(validate_optimization(&r).is_err());
        r = fixture();
        r.constraints.preserve_count = false;
        assert!(validate_optimization(&r).is_err());
        r = fixture();
        r.constraints.protect_unselected = false;
        assert!(validate_optimization(&r).is_err());
        r = fixture();
        r.baseline.source = "object-id".into();
        assert!(validate_optimization(&r).is_err());
    }
    #[test]
    fn resource_bounds_and_infeasible_not_conflated() {
        let mut r = fixture();
        r.baseline.count_including_source = PILOT_MAX_NEW + 2;
        assert_eq!(
            validate_optimization(&r).unwrap_err().code,
            ErrorCode::LimitExceeded
        );
        r = fixture();
        r.baseline.spacing_mm = MAX_GRID_MM;
        assert_eq!(
            validate_optimization(&r).unwrap_err().code,
            ErrorCode::LimitExceeded
        );
        r = fixture();
        r.constraints.max_span_mm = Some(1);
        assert!(
            validate_optimization(&r).is_ok(),
            "solver determines explicitly infeasible target"
        );
        r.baseline.spacing_mm = u64::MAX;
        assert!(validate_optimization(&r).is_err());
    }
    #[test]
    fn strict_wire() {
        let raw = serde_json::to_string(&fixture()).unwrap();
        for s in [
            raw.replacen("\"spacingMm\":6000", "\"spacingMm\":6000.0", 1),
            raw.replacen(
                "\"spacingMm\":6000",
                "\"spacingMm\":6000,\"spacingMm\":6000",
                1,
            ),
            raw.replacen(
                "\"spacingMm\":6000",
                "\"spacingMm\":6000,\"execute\":true",
                1,
            ),
            raw.replacen("positive_x", "positive_z", 1),
            raw.replacen("caller_declared", "verified", 1),
            raw.replacen("compress_span", "optimize_design", 1),
        ] {
            assert!(parse_optimization(&s).is_err(), "accepted {s}");
        }
        assert!(parse_optimization(&" ".repeat(MAX_JSON + 1)).is_err());
        let mut v = serde_json::to_value(fixture()).unwrap();
        v["baseline"] = serde_json::json!([
            "single_selected_column",
            "caller_declared",
            6,
            "positive_x",
            6000,
            400
        ]);
        assert!(parse_optimization(&v.to_string()).is_err());
    }
}
