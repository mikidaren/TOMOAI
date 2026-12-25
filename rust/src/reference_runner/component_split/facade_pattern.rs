//! Verified multi-member facade seed preparation. All selected members are
//! bound to the SAME cold head. Native scratch work creates only replacement
//! seeds; no edit to the head is performed until an atomic batch is available.
use super::*;

struct PlannedTarget {
    prep: PreparedSplit,
    parts: Vec<Part>,
    logical: Value,
}
struct Prepared {
    head: Head,
    expected: Value,
    edit_rows: Vec<Value>,
    all_ids: BTreeSet<String>,
    report: Value,
}
fn select(head: &Head, raw: &[u8]) -> Result<(Value, Vec<PlannedTarget>, BTreeSet<String>)> {
    let current = json!({"controls":head.controls,"receipt_sha256":head.receipt_sha,"checkpoint_sha256":head.cp_sha,"revision":head.cp["revision"]});
    let nominal = crate::facade_pattern::prepare_facade_pattern(raw, &current, head.placed)?;
    let mut targets = Vec::new();
    let mut all_ids = BTreeSet::new();
    for t in rows(&nominal["targets"])? {
        let c = head
            .controls
            .iter()
            .find(|c| c["prototype"] == t["prototype"] && c["part"] == t["part"])
            .ok_or_else(|| bad("facade selected control absent"))?;
        let parts: Vec<Part> = serde_json::from_value(t["parts"].clone())
            .map_err(|_| bad("facade replacement part list"))?;
        let prep = prepare_split(head, c, &parts)?;
        if prep.ids.iter().any(|id| !all_ids.insert(id.clone())) {
            return Err(bad("facade batch replacement identity collision"));
        }
        targets.push(PlannedTarget {
            prep,
            parts,
            logical: json!({"prototype":t["prototype"],"part":t["part"],"role":t["role"]}),
        });
    }
    Ok((nominal, targets, all_ids))
}

// Reuse the proved single-member graph delta, but apply it to one combined
// expectation. Every single proof was computed from the original graph, not a
// partially edited predecessor. This retains exact ordering of all member lists.
fn merge_proved(expected: &mut Value, single: &Value, p: &PreparedSplit) -> Result<()> {
    let new_rows = p
        .ids
        .iter()
        .map(|id| {
            rows(&single["objects"])?
                .iter()
                .find(|v| v["id"] == id.as_str())
                .cloned()
                .ok_or_else(|| bad("proved replacement missing"))
        })
        .collect::<Result<Vec<_>>>()?;
    let objects = expected["objects"]
        .as_array_mut()
        .ok_or_else(|| bad("objects"))?;
    let i = objects
        .iter()
        .position(|o| o["id"] == p.source)
        .ok_or_else(|| bad("combined source object missing"))?;
    objects.splice(i..=i, new_rows);
    let d = expected["definitions"]
        .as_array_mut()
        .and_then(|a| a.iter_mut().find(|d| d["id"] == p.def))
        .ok_or_else(|| bad("combined source definition missing"))?;
    let m = d["members"]
        .as_array_mut()
        .ok_or_else(|| bad("definition members"))?;
    let i = m
        .iter()
        .position(|v| v == &p.source)
        .ok_or_else(|| bad("combined definition membership missing"))?;
    m.splice(i..=i, p.ids.iter().map(|id| json!(id)));
    for group in expected["groups"]
        .as_array_mut()
        .ok_or_else(|| bad("groups"))?
    {
        let m = group["members"]
            .as_array_mut()
            .ok_or_else(|| bad("group members"))?;
        if let Some(i) = m.iter().position(|v| v == &p.source) {
            m.splice(i..=i, p.ids.iter().map(|id| json!(id)));
        }
    }
    Ok(())
}

fn prepare_and_prove(
    raw: &[u8],
    draft: &Path,
    previous: &[PathBuf],
    expected_receipt: &str,
    expected_checkpoint: &str,
    native: &Path,
    pin: &str,
    out: &Path,
    allowed: bool,
) -> Result<Prepared> {
    if !allowed
        || !out.is_absolute()
        || out.exists()
        || !native.is_absolute()
        || digest_file(native, 256 * 1024 * 1024)? != pin
    {
        return Err(bad(
            "explicit fresh isolated facade seed preparation and pinned CLI required",
        ));
    }
    let head = load_chain(draft, previous)?;
    if head.receipt_sha != expected_receipt || head.cp_sha != expected_checkpoint {
        return Err(bad("facade displayed head changed"));
    }
    let (nominal, targets, all_ids) = select(&head, raw)?;
    verify_all_pins(&head.pins)?;
    fs::create_dir(out).map_err(|_| bad("fresh facade seed directory"))?;
    let dir = fs::canonicalize(out).map_err(|_| bad("facade seed directory"))?;
    write_new(&dir.join("request.json"), raw)?;
    let mut expected = graph(&head.cp)?.clone();
    let mut edit_rows = Vec::new();
    let mut receipts = Vec::new();
    for (ordinal, t) in targets.iter().enumerate() {
        verify_all_pins(&head.pins)?;
        if digest_file(native, 256 * 1024 * 1024)? != pin {
            return Err(bad("native carrier changed before facade seeds"));
        }
        let subdir = dir.join(format!("member-{ordinal:03}"));
        fs::create_dir(&subdir).map_err(|_| bad("fresh per-member seed directory"))?;
        let batch = subdir.join("subparts.batch.json");
        json_new(
            &batch,
            &json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":t.prep.commands}),
        )?;
        let seed = subdir.join("subparts.checkpoint.json");
        let result = execute_stage(native, &subdir, &batch, None, &seed, 0)?;
        if result["ok"] != true || result["revision"] != t.prep.commands.len() {
            return Err(bad("native facade member seeds incomplete"));
        }
        let seed_raw = read_bounded(&seed, MAX_CP)?;
        let (single, command) = prove_split(&head, &t.prep, &t.parts, &seed, &seed_raw)?;
        merge_proved(&mut expected, &single, &t.prep)?;
        // Exactly the native single-edit DTO obtained from prove_split, minus
        // the operation tag. Only the future atomic native carrier consumes it.
        let mut row = command["edit"]["edit"].clone();
        row.as_object_mut()
            .ok_or_else(|| bad("proved native edit row"))?
            .remove("operation");
        edit_rows.push(row);
        receipts.push(json!({"target":t.logical,"seed_checkpoint_sha256":digest(&seed_raw),"replacement_count":t.prep.ids.len(),"seed_command_count":t.prep.commands.len(),"source_chart_inherited":t.prep.chart.is_some()}));
    }
    verify_all_pins(&head.pins)?;
    if digest_file(native, 256 * 1024 * 1024)? != pin {
        return Err(bad("native carrier changed after facade seeds"));
    }
    let report = json!({"schema":"tomoai.facade-pattern-seed-proof/1","state":"native_replacement_seeds_verified_source_document_unchanged","source_checkpoint_sha256":head.cp_sha,"source_receipt_sha256":head.receipt_sha,"source_revision":head.cp["revision"],"request_sha256":digest(raw),"nominal_result_occurrences":nominal["nominal_result_occurrences"],"target_count":targets.len(),"new_parts":all_ids.len(),"expected_graph_sha256":digest(&encode(&expected)?),"prepared_native_rows_sha256":digest(&encode(&json!(edit_rows))?),"member_seed_proofs":receipts,"native_replacement_seeds_verified":true,"successor_document_written":false,"project_write_authorized":false,"visibility_verified":false});
    json_new(&dir.join("seed-proof.json"), &report)?;
    Ok(Prepared {
        head,
        expected,
        edit_rows,
        all_ids,
        report,
    })
}

/// Host-only scratch seed preparation. Does not emit a successor document or
/// authorize a subsequent edit. All native identifiers remain in local process
/// state; the returned proof contains only the selected logical member keys.
/// The complete atomic edit is a distinct future entry point.
pub fn prepare_seeds_local(
    raw: &[u8],
    draft: &Path,
    previous: &[PathBuf],
    expected_receipt: &str,
    expected_checkpoint: &str,
    native: &Path,
    pin: &str,
    out: &Path,
    allowed: bool,
) -> Result<Value> {
    let p = prepare_and_prove(
        raw,
        draft,
        previous,
        expected_receipt,
        expected_checkpoint,
        native,
        pin,
        out,
        allowed,
    )?;
    // Private state is retained by the atomic path when it becomes available;
    // this review-only entry deliberately drops all geometry/authority.
    debug_assert_eq!(p.report["source_revision"], p.head.cp["revision"]);
    debug_assert_eq!(p.report["new_parts"], p.all_ids.len());
    debug_assert_eq!(p.report["target_count"], p.edit_rows.len());
    debug_assert_eq!(
        p.report["expected_graph_sha256"],
        digest(&encode(&p.expected)?)
    );
    Ok(p.report)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Value {
        let part = |key: &str, origin: Mm, size: Mm| json!({"key":key,"role":"facade_frame","rect":{"origin_mm":origin,"size_mm":size},"repeats":[],"material":"grey","basis":"explicit_concept_assumption","photo_region_note":"concept frame"});
        json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"screen-pair","evidence":{"kind":"explicit_concept"},"materials":[{"key":"grey","rgb":[145,145,145]}],"prototypes":[{"key":"lower","extent_mm":[4000,500,3000],"parts":[part("east",[200,0,0],[3000,200,3000]),part("west",[200,300,0],[3000,200,3000])],"protected_voids":[{"origin_mm":[0,200,0],"size_mm":[4000,100,3000]}]},{"key":"upper","extent_mm":[4000,500,3000],"parts":[part("east",[200,0,0],[3000,200,3000])],"protected_voids":[]}],"instances":[{"key":"lower-a","prototype":"lower","group":"tier-a","origin_mm":[0,0,0]},{"key":"lower-b","prototype":"lower","group":"tier-b","origin_mm":[0,0,3500]},{"key":"upper-a","prototype":"upper","group":"tier-c","origin_mm":[0,0,7000]}]})
    }
    #[test]
    #[ignore = "requires pinned native CLI and a fresh local generic output path"]
    fn actual_multi_facade_source_chart_seed_proofs() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let root = PathBuf::from(std::env::var_os("TOMOAI_FACADE_PATTERN_OUTPUT").unwrap());
        fs::create_dir(&root).unwrap();
        let raw = encode(&fixture()).unwrap();
        let plan = crate::component_layout::prepare_component_layout(&raw).unwrap();
        let binding = json!({"arguments_sha256":digest(&raw),"plan_sha256":digest(&encode(&plan).unwrap()),"source_evidence":null});
        let draft = root.join("original");
        let r = super::super::component_refinement::run_accepted_layout(
            &raw, &plan, &binding, &native, &pin, &draft,
        )
        .unwrap();
        let cp = r["native_document"]["native_checkpoint_sha256"]
            .as_str()
            .unwrap();
        let receipt = digest(&fs::read(draft.join("agent-draft-result.json")).unwrap());
        let original = fs::read(draft.join("document/master.checkpoint.json")).unwrap();
        let request = json!({"type":"refine_facade_pattern","patterns":[{"targets":[{"prototype":"lower","part":"east","role":"facade_frame"},{"prototype":"lower","part":"west","role":"facade_frame"},{"prototype":"upper","part":"east","role":"facade_frame"}],"series":[{"key_prefix":"rib","origin_mm":[0,0,0],"size_mm":[1000,200,3000],"repeat":[{"axis":"x","count":2,"step_mm":2000}]}]}]});
        let bytes = encode(&request).unwrap();
        let out = root.join("seed-proofs");
        let p = prepare_and_prove(&bytes, &draft, &[], &receipt, cp, &native, &pin, &out, true)
            .unwrap();
        assert_eq!(p.report["target_count"], 3);
        assert_eq!(p.report["new_parts"], 6);
        assert_eq!(p.report["nominal_result_occurrences"], 10);
        assert_eq!(p.report["successor_document_written"], false);
        assert_eq!(p.edit_rows.len(), 3);
        assert_eq!(p.all_ids.len(), 6);
        assert_eq!(rows(&p.expected["objects"]).unwrap().len(), 6);
        assert_eq!(
            p.expected["instances"],
            graph(&p.head.cp).unwrap()["instances"]
        );
        assert_eq!(
            p.expected["materials"],
            graph(&p.head.cp).unwrap()["materials"]
        );
        assert_eq!(p.expected["layers"], graph(&p.head.cp).unwrap()["layers"]);
        assert_eq!(p.expected["definitions"].as_array().unwrap().len(), 2);
        assert!(rows(&p.report["member_seed_proofs"])
            .unwrap()
            .iter()
            .any(|v| v["source_chart_inherited"] == true));
        assert_eq!(
            fs::read(draft.join("document/master.checkpoint.json")).unwrap(),
            original
        );
        assert!(!out.join("successor.checkpoint.json").exists());
        let invalid = root.join("stale");
        assert!(prepare_and_prove(
            &bytes,
            &draft,
            &[],
            &"0".repeat(64),
            cp,
            &native,
            &pin,
            &invalid,
            true
        )
        .is_err());
        assert!(!invalid.exists());
    }
}
