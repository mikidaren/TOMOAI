//! Nominal envelope facts from rechecked host-local acquisition receipts.
use crate::{
    agent_loop::hash,
    component_layout::prepare_component_layout,
    evidence_reference_concept::same_scope,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
#[cfg(test)]
use std::path::Path;
const ROLES: [&str; 3] = ["length", "width", "height"];
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
pub(crate) struct EnvelopeFacts {
    ledger_sha: String,
    selected: [Value; 3],
    mm: [i64; 3],
}
impl EnvelopeFacts {
    #[cfg(test)]
    pub(crate) fn load_acquired(root: &Path, directory: &str, subject: &str) -> Result<Self> {
        use crate::public_source_acquisition::prepare_acquired_ledger;
        let read = |style| {
            let req = json!({"schema":"tomoai.acquired-reference-ledger/1","subject":subject,"sources":[{"directory":directory,"epoch":"unknown","datum":"unknown","decimal_style":style}]});
            let input = serde_json::to_vec(&req).map_err(|_| bad("acquired scope packet"))?;
            Self::from_acquired(&prepare_acquired_ledger(&input, root)?)
        };
        let dot = read("dot")?;
        let comma = read("comma")?;
        if dot.mm != comma.mm || dot.selected != comma.selected {
            return Err(bad("ambiguous decimal interpretation"));
        }
        Ok(dot)
    }
    pub(crate) fn from_paired_acquired(dot: &Value, comma: &Value) -> Result<Self> {
        let dot = Self::from_acquired(dot)?;
        let comma = Self::from_acquired(comma)?;
        if dot.mm != comma.mm || dot.selected != comma.selected {
            return Err(bad("ambiguous decimal interpretation"));
        }
        Ok(dot)
    }
    fn from_acquired(artifact: &Value) -> Result<Self> {
        let ledger = artifact["ledger_input_json"]
            .as_str()
            .ok_or_else(|| bad("local derived ledger absent"))?;
        let ledger_sha = hash(ledger.as_bytes());
        if artifact["source_original_and_derived_byte_identity_verified"] != true
            || artifact["ledger_input_sha256"] != ledger_sha
        {
            return Err(bad("derived ledger identity mismatch"));
        }
        let raw: Value =
            serde_json::from_str(ledger).map_err(|_| bad("derived ledger JSON invalid"))?;
        let obs = artifact["ledger_report"]["observations"]
            .as_array()
            .ok_or_else(|| bad("ledger observations missing"))?;
        let mut chosen = Vec::new();
        let mut mm = [0; 3];
        for (i, role) in ROLES.into_iter().enumerate() {
            let rows = obs
                .iter()
                .filter(|r| {
                    r["role"] == role
                        && matches!(
                            r["entity_scope_hint"].as_str(),
                            Some("building_envelope_lexical_context" | "scope_unresolved")
                        )
                })
                .collect::<Vec<_>>();
            if rows.len() != 1
                || rows[0]["entity_scope_hint"] != "building_envelope_lexical_context"
                || rows[0]["normalized_unit"] != "mm"
            {
                return Err(bad(
                    "envelope dimension missing, competing or scope ambiguous",
                ));
            }
            mm[i] = rows[0]["normalized_value"]
                .as_i64()
                .filter(|n| (1..=1_000_000).contains(n))
                .ok_or_else(|| bad("nominal dimension not admissible integer mm"))?;
            chosen.push((*rows[0]).clone());
        }
        let selected: [Value; 3] = chosen
            .try_into()
            .map_err(|_| bad("incomplete nominal envelope"))?;
        if !selected
            .iter()
            .all(|r| same_scope(r, &selected[0]) && r["subject"] == selected[0]["subject"])
        {
            return Err(bad("dimensions not one source scope"));
        }
        let src = raw["sources"]
            .as_array()
            .filter(|r| r.len() == 1)
            .and_then(|r| r.first())
            .ok_or_else(|| bad("one deliberately scoped source required"))?;
        let text = src["text"]
            .as_str()
            .ok_or_else(|| bad("local derivative text absent"))?;
        if hash(text.as_bytes()) != selected[0]["source_sha256"] {
            return Err(bad("fact byte linkage differs"));
        }
        let ranges = selected
            .iter()
            .map(|r| {
                serde_json::from_value::<[usize; 2]>(r["mention_byte_span"].clone())
                    .map_err(|_| bad("invalid fact span"))
            })
            .collect::<Result<Vec<_>>>()?;
        if ranges
            .iter()
            .any(|r| r[0] >= r[1] || text.get(r[0]..r[1]).is_none())
        {
            return Err(bad("invalid localized span"));
        }
        for pair in ranges.windows(2) {
            let gap = text
                .get(pair[0][1]..pair[1][0])
                .ok_or_else(|| bad("dimensions not in one ordered expression"))?;
            if gap.len() > 24
                || !matches!(
                    gap.trim(),
                    "" | "," | "，" | "、" | "and" | ", and" | "et" | "y" | "和" | "及"
                )
            {
                return Err(bad("dimensions separated or nonlocal"));
            }
        }
        let rejected = artifact["ledger_report"]["rejected"]
            .as_array()
            .ok_or_else(|| bad("missing refusal accounting"))?;
        if rejected.iter().any(|v| {
            v["source_id"] == selected[0]["source_id"]
                && v["role"].as_str().is_some_and(|k| ROLES.contains(&k))
        }) {
            return Err(bad("other conflicting or unreadable dimensions"));
        }
        Ok(Self {
            ledger_sha,
            selected,
            mm,
        })
    }
    pub(crate) fn summary(&self) -> Value {
        let facts=self.selected.iter().enumerate().map(|(i,r)|json!({"id":i+1,"role":r["role"],"mm":self.mm[i],"source_id":r["source_id"],"source_text_sha256":r["source_sha256"],"number_byte_span":r["number_byte_span"],"original_unit":r["raw_unit"],"precision":"reported_nominal_unknown_accuracy"})).collect::<Vec<_>>();
        json!({"schema":"tomoai.agent-envelope-facts/1","ledger_sha256":self.ledger_sha,"facts":facts,"source_truth_verified":false,"subject_identity_established_by_hash":false,"actual_measurements_verified":false,"execution_authorized":false})
    }
    pub(crate) fn bind_layout(&self, b: &EnvelopeBinding, args: &Value) -> Result<Value> {
        if b.schema != "tomoai.bind-reported-envelope/1"
            || b.ledger_sha256 != self.ledger_sha
            || b.axis_convention != "length_x_width_y_height_z_nominal"
            || b.fact_ids != [1, 2, 3]
        {
            return Err(bad(
                "reported envelope handle, roles or convention mismatch",
            ));
        }
        let bytes = serde_json::to_vec(args).map_err(|_| bad("layout arguments encoding"))?;
        let plan = if args["schema"] == "tomoai.component-layout/2" {
            crate::component_layout_analytic::prepare_analytic_component_layout(&bytes)?
        } else {
            prepare_component_layout(&bytes)?
        };
        let rows = plan["world_components"]
            .as_array()
            .filter(|r| (1..=1024).contains(&r.len()))
            .ok_or_else(|| bad("layout has no bounded instantiated geometry"))?;
        let mut lo = [i64::MAX; 3];
        let mut hi = [i64::MIN; 3];
        for r in rows {
            let q = &r["bounds_mm"];
            for i in 0..3 {
                let a = q["origin_mm"][i]
                    .as_i64()
                    .ok_or_else(|| bad("component min not integer mm"))?;
                let s = q["size_mm"][i]
                    .as_i64()
                    .filter(|v| *v > 0)
                    .ok_or_else(|| bad("nonpositive component dimension"))?;
                let z = a
                    .checked_add(s)
                    .ok_or_else(|| bad("component max overflow"))?;
                lo[i] = lo[i].min(a);
                hi[i] = hi[i].max(z);
            }
        }
        let span = [
            hi[0].checked_sub(lo[0]),
            hi[1].checked_sub(lo[1]),
            hi[2].checked_sub(lo[2]),
        ];
        if span != self.mm.map(Some) {
            return Err(bad(
                "actual component envelope does not match reported nominal dimensions",
            ));
        }
        Ok(
            json!({"schema":"tomoai.reported-envelope-binding/1","ledger_sha256":self.ledger_sha,"layout_arguments_sha256":hash(&bytes),"layout_plan_sha256":hash(&serde_json::to_vec(&plan).map_err(|_|bad("layout plan encoding"))?),"axis_convention":b.axis_convention,"actual_draft_extrema_mm":[lo,hi],"nominal_span_mm":self.mm,"evidence":self.summary(),"survey_verified":false,"interior_dimensions_bound":false,"execution_authorized":false}),
        )
    }
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EnvelopeBinding {
    pub schema: String,
    pub ledger_sha256: String,
    pub axis_convention: String,
    pub fact_ids: [u16; 3],
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source_receipt::{
        AcquisitionReceipt, DerivationReceipt, Retention, RightsStatement, SourceLocation,
        SourceReceipt,
    };
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
        time::{SystemTime, UNIX_EPOCH},
    };
    static N: AtomicUsize = AtomicUsize::new(0);
    struct SourceDir(PathBuf);
    impl Drop for SourceDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn fixture(text: &str) -> SourceDir {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = SourceDir(std::env::temp_dir().join(format!(
            "tomoai-agent-facts-{}-{now}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        )));
        fs::create_dir(&root.0).unwrap();
        let d = root.0.join("archive-doc");
        fs::create_dir(&d).unwrap();
        let raw = format!("<p>{text}</p>");
        let receipt = |id: &str, location, media: &str, b: &[u8]| SourceReceipt {
            schema: "tomoai.source-receipt/1".into(),
            source_id: id.into(),
            publisher: "Synthetic source test".into(),
            title: "Layout fixture, no actual survey".into(),
            source: location,
            acquisition: AcquisitionReceipt::Bytes {
                acquired_utc: "2026-12-22".into(),
                media_type: media.into(),
                bytes: b.len() as u64,
                sha256: hash(b),
                retention: Retention::AvailableForLocalRecheck,
            },
            rights: RightsStatement::Unknown,
            claims: vec![],
        };
        let p = receipt(
            "archive-doc",
            SourceLocation::PublicHttps {
                url: "https://example.org/layout".into(),
            },
            "text/html",
            raw.as_bytes(),
        );
        let c = receipt(
            "archive-text",
            SourceLocation::HostLocalRef {
                reference: "archive-text".into(),
            },
            "text/plain",
            text.as_bytes(),
        );
        let x = DerivationReceipt {
            schema: "tomoai.derivation-receipt/1".into(),
            parent_source_id: "archive-doc".into(),
            parent_sha256: hash(raw.as_bytes()),
            output_sha256: hash(text.as_bytes()),
            tool_version: "synthetic artefact fixture".into(),
            operation: "known paragraph bytes".into(),
            disposition_ref: "archive-text".into(),
            error_bound_ref: None,
        };
        fs::write(d.join("source.bin"), raw.as_bytes()).unwrap();
        fs::write(d.join("derived-text.txt"), text.as_bytes()).unwrap();
        fs::write(
            d.join("source-receipt.json"),
            serde_json::to_vec(&p).unwrap(),
        )
        .unwrap();
        fs::write(
            d.join("derived-text-receipt.json"),
            serde_json::to_vec(&c).unwrap(),
        )
        .unwrap();
        fs::write(
            d.join("derivation-receipt.json"),
            serde_json::to_vec(&x).unwrap(),
        )
        .unwrap();
        root
    }
    fn plan() -> Value {
        json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"reading-gallery","evidence":{"kind":"explicit_concept"},"materials":[{"key":"finish","rgb":[150,155,160]}],"prototypes":[{"key":"module","extent_mm":[6000,8000,4500],"parts":[{"key":"core","role":"core","rect":{"origin_mm":[0,0,0],"size_mm":[6000,8000,4500]},"repeats":[],"material":"finish","basis":"explicit_concept_assumption","photo_region_note":"synthetic conceptual envelope only"}],"protected_voids":[]}],"instances":[{"key":"wing-a","prototype":"module","origin_mm":[-6000,0,0],"group":"level-main"},{"key":"wing-b","prototype":"module","origin_mm":[0,0,0],"group":"level-main"}]})
    }
    fn binding(f: &EnvelopeFacts) -> EnvelopeBinding {
        EnvelopeBinding {
            schema: "tomoai.bind-reported-envelope/1".into(),
            ledger_sha256: f.ledger_sha.clone(),
            axis_convention: "length_x_width_y_height_z_nominal".into(),
            fact_ids: [1, 2, 3],
        }
    }
    #[test]
    fn verified_derivative_roles_bind_actual_overall_component_extrema() {
        let d = fixture("Building 12 m long, 800 cm wide, 4500 mm high.");
        let facts = EnvelopeFacts::load_acquired(&d.0, "archive-doc", "reading-gallery").unwrap();
        assert_eq!(facts.mm, [12000, 8000, 4500]);
        let bound = facts.bind_layout(&binding(&facts), &plan()).unwrap();
        assert_eq!(
            bound["actual_draft_extrema_mm"],
            json!([[-6000, 0, 0], [6000, 8000, 4500]])
        );
        assert_eq!(bound["survey_verified"], false);
        assert_eq!(
            bound["evidence"]["facts"][1]["precision"],
            "reported_nominal_unknown_accuracy"
        );
    }
    #[test]
    fn same_container_is_not_same_geometry_and_sidecar_is_bound() {
        let d = fixture("Building 12 m long, 8 m wide, 4500 mm high.");
        let f = EnvelopeFacts::load_acquired(&d.0, "archive-doc", "reading-gallery").unwrap();
        let mut p = plan();
        p["prototypes"][0]["parts"][0]["rect"]["size_mm"][0] = json!(5999);
        assert!(f.bind_layout(&binding(&f), &p).is_err());
        let mut b = binding(&f);
        b.fact_ids = [2, 1, 3];
        assert!(f.bind_layout(&b, &plan()).is_err());
        b = binding(&f);
        b.ledger_sha256 = "0".repeat(64);
        assert!(f.bind_layout(&b, &plan()).is_err());
    }
    #[test]
    fn incomplete_ambiguous_conflicting_or_tampered_sources_do_not_bind() {
        for text in [
            "Building 12 m long, 8 m wide.",
            "Building 12 m long, 8 m wide, 4.5 m high.",
            "Building 12 m long, 8 m wide, 4500 mm high. Building 13 m long.",
            "Building 12 m long, 8 m wide. Building 4500 mm high.",
        ] {
            let d = fixture(text);
            assert!(
                EnvelopeFacts::load_acquired(&d.0, "archive-doc", "reading-gallery").is_err(),
                "{text}"
            );
        }
        let d = fixture("Building 12 m long, 8 m wide, 4500 mm high.");
        fs::write(
            d.0.join("archive-doc/derived-text.txt"),
            b"Building 13 m long, 8 m wide, 4500 mm high.",
        )
        .unwrap();
        assert!(EnvelopeFacts::load_acquired(&d.0, "archive-doc", "reading-gallery").is_err());
    }

    #[test]
    fn paired_verified_ledgers_preserve_previous_envelope_wire() {
        use crate::public_source_acquisition::prepare_acquired_ledger;
        for (text, admitted) in [
            ("Building 12 m long, 8 m wide, 4500 mm high.", true),
            ("Building 12 m long, 8 m wide.", false),
            ("Building 12 m long, 8 m wide, 4.5 m high.", false),
            (
                "Building 12 m long, 8 m wide, 4500 mm high. Building 13 m long.",
                false,
            ),
        ] {
            let d = fixture(text);
            let make = |style: &str| {
                let req = json!({"schema":"tomoai.acquired-reference-ledger/1","subject":"reading-gallery","sources":[{"directory":"archive-doc","epoch":"unknown","datum":"unknown","decimal_style":style}]});
                prepare_acquired_ledger(req.to_string().as_bytes(), &d.0).unwrap()
            };
            let dot = make("dot");
            let comma = make("comma");
            let old = EnvelopeFacts::load_acquired(&d.0, "archive-doc", "reading-gallery").ok();
            let new = EnvelopeFacts::from_paired_acquired(&dot, &comma).ok();
            assert_eq!(new.is_some(), admitted, "{text}");
            assert_eq!(old.map(|f| f.summary()), new.map(|f| f.summary()));
        }
    }

    #[test]
    #[ignore = "local interleaved ledger elapsed-time measurement; no remote or native"]
    fn paired_ledger_local_cpu_measurement() {
        use crate::public_source_acquisition::prepare_acquired_ledger;
        use std::time::Instant;
        for (tag, text) in [
            ("complete", "Building 12 m long, 8 m wide, 4500 mm high."),
            ("partial", "Building 12 m long, 8 m wide."),
        ] {
            let d = fixture(text);
            let make = |style: &str| {
                let req = json!({"schema":"tomoai.acquired-reference-ledger/1","subject":"reading-gallery","sources":[{"directory":"archive-doc","epoch":"unknown","datum":"unknown","decimal_style":style}]});
                prepare_acquired_ledger(req.to_string().as_bytes(), &d.0).unwrap()
            };
            let old = || {
                let e = EnvelopeFacts::load_acquired(&d.0, "archive-doc", "reading-gallery").ok();
                let dot = make("dot");
                let comma = make("comma");
                std::hint::black_box((e.map(|f| f.summary()), dot, comma));
            };
            let paired = || {
                let dot = make("dot");
                let comma = make("comma");
                let e = EnvelopeFacts::from_paired_acquired(&dot, &comma).ok();
                std::hint::black_box((e.map(|f| f.summary()), dot, comma));
            };
            old();
            paired();
            let mut os = Vec::new();
            let mut ps = Vec::new();
            let measure = |f: &dyn Fn()| {
                let t = Instant::now();
                f();
                t.elapsed().as_micros()
            };
            for i in 0..8 {
                if i % 2 == 0 {
                    os.push(measure(&old));
                    ps.push(measure(&paired));
                } else {
                    ps.push(measure(&paired));
                    os.push(measure(&old));
                }
            }
            println!("ledger local elapsed only {tag}: old_us={os:?} paired_us={ps:?}");
        }
    }
}
