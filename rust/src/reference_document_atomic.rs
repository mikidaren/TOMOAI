//! Compact physical carrier for an already validated flat logical document plan.
//! Original logical plan bytes and every native source geometry ID are retained.
use super::*;
const NATIVE_CAP: usize = 64 * 1024 * 1024;
// Public native AssembleBlocks physical command contract, not building totals.
const NATIVE_ASSEMBLY_DEFINITIONS: usize = 4096;
const NATIVE_ASSEMBLY_MEMBERS_AND_ROOTS: usize = 16384;
const NATIVE_ASSEMBLY_GROUPS: usize = 4096;
const NATIVE_BLOCK_MEMBERS: usize = 4096;

pub(super) struct Compact {
    pub(super) batch: Value,
    logical_count: usize,
    physical_count: usize,
    lower_bound: usize,
}
fn arr(v: &Value) -> Result<&Vec<Value>> {
    v.as_array()
        .ok_or_else(|| bad("atomic assembly table absent"))
}
fn checked_add(a: usize, b: usize) -> Result<usize> {
    a.checked_add(b)
        .ok_or_else(|| bad("document history size overflow"))
}
fn wire_size(v: &Value) -> Result<usize> {
    serde_json::to_vec(v)
        .map(|b| b.len())
        .map_err(|_| bad("document size encoding"))
}

/// A geometry archive string occurs in every subsequent logical document
/// snapshot. Its JSON-escaped byte size is a conservative lower bound, not
/// a prediction of the final full checkpoint size.
pub(super) fn derive(plan: &Value, source: &Value, source_raw: &[u8]) -> Result<Option<Compact>> {
    if plan["schema"] != "tomoai.reference-document-assembly-plan/1" {
        return Ok(None);
    }
    if plan["source_checkpoint_sha256"] != sha(source_raw)
        || plan["batch"]["expected_revision"] != source["revision"]
    {
        return Err(bad("atomic assembly source pin or revision mismatch"));
    }
    let old = current(source)?;
    let commands = arr(&plan["batch"]["commands"])?;
    let mut prefix = Vec::new();
    let mut blocks = Vec::<Value>::new();
    let mut groups = Vec::new();
    let mut attached = BTreeMap::<String, String>::new();
    let mut seen_members = BTreeSet::new();
    let mut embedded = 0usize;
    let mut lower = wire_size(&source["snapshots"])?;
    let mut phase = 0;
    for c in commands {
        if c["type"] != "document_edit" {
            return Err(bad("non-document logical assembly command"));
        }
        let v = &c["edit"]["edit"];
        match c["edit"]["kind"].as_str() {
            Some("initialize") if prefix.is_empty() && phase == 0 => prefix.push(c.clone()),
            Some("create_material") if !prefix.is_empty() && phase == 0 => prefix.push(c.clone()),
            Some("attach") if phase == 0 && !prefix.is_empty() => {
                for o in arr(v)? {
                    let id = o["id"].as_str().ok_or_else(|| bad("attachment identity"))?;
                    let body = o["geometry"]["id"]
                        .as_str()
                        .ok_or_else(|| bad("attachment body identity"))?;
                    if attached.insert(id.into(), body.into()).is_some() || !old.contains_key(body)
                    {
                        return Err(bad("invalid atomic source binding"));
                    }
                }
                phase = 1;
                prefix.push(c.clone());
            }
            Some("block") if phase == 1 && v["operation"] == "define" => {
                if blocks
                    .last()
                    .is_some_and(|b| b["instances"].as_array().is_none_or(Vec::is_empty))
                {
                    return Err(bad("atomic definition has no occurrence"));
                }
                if v["definition"]["members"] != v["model_objects"] {
                    return Err(bad("atomic definition membership differs"));
                }
                for id in arr(&v["model_objects"])? {
                    let id = id.as_str().ok_or_else(|| bad("atomic member identity"))?;
                    let body = attached
                        .get(id)
                        .ok_or_else(|| bad("atomic member not attached"))?;
                    if !seen_members.insert(id.to_owned()) {
                        return Err(bad("duplicate atomic member"));
                    }
                    let raw = old.get(body).ok_or_else(|| bad("atomic body missing"))?;
                    let bytes = serde_json::to_vec(raw)
                        .map_err(|_| bad("body archive encoding"))?
                        .len();
                    embedded = checked_add(embedded, bytes)?;
                }
                blocks.push(json!({"definition":v["definition"],"model_objects":v["model_objects"],"instances":[]}));
            }
            Some("block") if phase == 1 && v["operation"] == "insert" => {
                let b = blocks
                    .last_mut()
                    .ok_or_else(|| bad("atomic insertion lacks definition"))?;
                if v["instance"]["definition"] != b["definition"]["id"] {
                    return Err(bad("atomic insertion target differs"));
                }
                b["instances"]
                    .as_array_mut()
                    .ok_or_else(|| bad("instance table"))?
                    .push(v["instance"].clone());
            }
            Some("group") if phase >= 1 && v["op"] == "group" => {
                phase = 2;
                groups.push(json!({"id":v["id"],"name":v["name"],"members":v["members"]}));
            }
            _ => return Err(bad("logical plan cannot be compacted as flat blocks")),
        }
        lower = checked_add(lower, embedded)?;
    }
    if blocks.is_empty() {
        return Ok(None);
    }
    if blocks
        .last()
        .is_some_and(|b| b["instances"].as_array().is_none_or(Vec::is_empty))
    {
        return Err(bad("atomic definition has no occurrence"));
    }
    // The existing native compact carrier can perform several ordered
    // AssembleBlocks edits in the same kernel batch. Define each Block once;
    // create its occurrences with it; create the original groups only after
    // all their member roots exist. Never duplicate definitions to fit a cap.
    if groups.len() > NATIVE_ASSEMBLY_GROUPS {
        return Err(bad(
            "native group aggregate requires a separate grouped edit carrier",
        ));
    }
    let mut pending = Vec::new();
    let mut pending_count = 0usize;
    for block in blocks {
        let members = arr(&block["model_objects"])?.len();
        let roots = arr(&block["instances"])?.len();
        let count = checked_add(members, roots)?;
        if members > NATIVE_BLOCK_MEMBERS || count > NATIVE_ASSEMBLY_MEMBERS_AND_ROOTS {
            return Err(bad("one native Block exceeds the physical assembly member/root capacity; bulk insertion into an existing definition is required"));
        }
        if pending.len() == NATIVE_ASSEMBLY_DEFINITIONS
            || checked_add(pending_count, count)? > NATIVE_ASSEMBLY_MEMBERS_AND_ROOTS
        {
            prefix.push(edit(
                "block",
                json!({"operation":"assemble_blocks","blocks":std::mem::take(&mut pending),"groups":[]}),
            ));
            pending_count = 0;
        }
        pending.push(block);
        pending_count = checked_add(pending_count, count)?;
    }
    prefix.push(edit(
        "block",
        json!({"operation":"assemble_blocks","blocks":pending,"groups":groups}),
    ));
    let physical = prefix.len();
    if physical >= commands.len() {
        return Ok(None);
    }
    Ok(Some(Compact {
        batch: json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":source["revision"],"commands":prefix}),
        logical_count: commands.len(),
        physical_count: physical,
        lower_bound: lower,
    }))
}
pub(super) fn choose(plan: &Value, source_raw: &[u8], force: bool) -> Result<Value> {
    if plan["schema"] != "tomoai.reference-document-assembly-plan/1" {
        return Ok(plan["batch"].clone());
    }
    let source: Value =
        serde_json::from_slice(source_raw).map_err(|_| bad("atomic source JSON"))?;
    let limit = crate::reference_runner::MAX_NATIVE_KERNEL_BATCH_COMMANDS;
    let logical_count = arr(&plan["batch"]["commands"])?.len();
    if let Some(c) = derive(plan, &source, source_raw)? {
        if force || logical_count > limit || c.lower_bound > NATIVE_CAP {
            if c.physical_count > limit {
                return Err(bad("physical document edit batch limit"));
            }
            return Ok(c.batch);
        }
    }
    if logical_count > limit {
        return Err(bad(
            "logical document plan requires compact physical assembly",
        ));
    }
    Ok(plan["batch"].clone())
}
fn new_graph() -> Value {
    json!({"schema":"tomo.document-graph/1","unit_system":4,"metres_per_unit":1.0,"source_omissions":[],"layers":[],"materials":[],"groups":[],"definitions":[],"objects":[],"instances":[]})
}
fn push(g: &mut Value, k: &str, v: Value) -> Result<()> {
    g[k].as_array_mut()
        .ok_or_else(|| bad("atomic graph row table"))?
        .push(v);
    Ok(())
}
fn expected_prefix(g: &mut Value, c: &Value) -> Result<()> {
    let v = &c["edit"]["edit"];
    match c["edit"]["kind"].as_str() {
        Some("initialize") => push(g, "layers", v.clone()),
        Some("create_material") => push(g, "materials", v.clone()),
        Some("attach") => {
            g["objects"] = v.clone();
            Ok(())
        }
        _ => Err(bad("unexpected pre-assembly command")),
    }
}
fn expected_final(
    g: &mut Value,
    command: &Value,
    old: &BTreeMap<String, String>,
) -> Result<BTreeSet<String>> {
    let v = &command["edit"]["edit"];
    if command["edit"]["kind"] != "block" || v["operation"] != "assemble_blocks" {
        return Err(bad("last physical command is not atomic assembly"));
    }
    let mut consumed = BTreeSet::new();
    for block in arr(&v["blocks"])? {
        let definition = &block["definition"];
        push(g, "definitions", definition.clone())?;
        for id in arr(&block["model_objects"])? {
            let o = g["objects"]
                .as_array_mut()
                .and_then(|a| a.iter_mut().find(|o| o["id"] == *id))
                .ok_or_else(|| bad("atomic definition object absent"))?;
            let bid = o["geometry"]["id"]
                .as_str()
                .ok_or_else(|| bad("atomic definition body absent"))?
                .to_owned();
            if !consumed.insert(bid.clone()) {
                return Err(bad("atomic body consumed twice"));
            }
            let raw = old
                .get(&bid)
                .ok_or_else(|| bad("atomic body source missing"))?;
            o["owner"] = json!({"kind":"definition","id":definition["id"]});
            o["mode"] = json!("definition_member");
            o["geometry"] =
                json!({"kind":"definition_entity","entity":{"kind":"body","archive":raw}});
        }
        for i in arr(&block["instances"])? {
            push(g, "instances", i.clone())?;
        }
    }
    for group in arr(&v["groups"])? {
        push(g, "groups", group.clone())?;
    }
    Ok(consumed)
}
/// Verify the actual physical history and reconstruct its final graph from
/// the original logical plan. No checkpoint is synthesized or rewritten.
pub(super) fn verify(c: &Compact, source: &Value, next: &Value) -> Result<Value> {
    let prior = arr(&source["edits"])?;
    let edits = arr(&next["edits"])?;
    let cmds = arr(&c.batch["commands"])?;
    if cmds.len() != c.physical_count
        || source["cursor"] != prior.len()
        || next["cursor"] != edits.len()
        || prior.len().checked_add(cmds.len()) != Some(edits.len())
        || edits.get(..prior.len()) != Some(prior.as_slice())
        || next["snapshots"] != source["snapshots"]
        || next["allocated"] != source["allocated"]
        || next["allocated_topology"] != source["allocated_topology"]
        || next["revision"].as_u64()
            != source["revision"]
                .as_u64()
                .and_then(|r| r.checked_add(cmds.len() as u64))
    {
        return Err(bad(
            "atomic assembly source history/snapshots or revision differs",
        ));
    }
    let old = current(source)?;
    let snapshots = arr(&source["snapshots"])?;
    let mut live_ids = BTreeMap::new();
    for row in arr(&source["current"])? {
        let i = row
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| bad("atomic snapshot index"))?;
        let raw = snapshots
            .get(i)
            .and_then(|v| v["archive"].as_str())
            .ok_or_else(|| bad("atomic source body"))?;
        let body: Value = serde_json::from_str(raw).map_err(|_| bad("atomic source archive"))?;
        let id = body["id"].as_str().ok_or_else(|| bad("atomic source ID"))?;
        if live_ids.insert(id.to_owned(), row.clone()).is_some() {
            return Err(bad("atomic source duplicate body ID"));
        }
    }
    let mut final_graph = new_graph();
    let mut consumed = BTreeSet::new();
    let mut assembly_steps = 0usize;
    for (i, command) in cmds.iter().enumerate() {
        let native = &edits[prior.len() + i];
        if command["edit"]["kind"] == "block"
            && command["edit"]["edit"]["operation"] == "assemble_blocks"
        {
            assembly_steps += 1;
            let step = expected_final(&mut final_graph, command, &old)?;
            let mut actual_ids = BTreeSet::new();
            for row in arr(&native["records"])? {
                let id = row["id"].as_str().ok_or_else(|| bad("atomic removal ID"))?;
                let old_idx = live_ids
                    .get(id)
                    .ok_or_else(|| bad("unplanned atomic source removal"))?;
                if row != &json!({"id":id,"before":old_idx,"after":null})
                    || !actual_ids.insert(id.to_owned())
                {
                    return Err(bad("atomic root removal record differs"));
                }
            }
            if actual_ids != step || step.iter().any(|id| !consumed.insert(id.clone())) {
                return Err(bad("atomic removal set incomplete or repeated"));
            }
        } else {
            if assembly_steps != 0 {
                return Err(bad("unexpected edit after ordered atomic assembly began"));
            }
            expected_prefix(&mut final_graph, command)?;
            // Preserve the exact old single-assembly prefix contract.
            if native
                != &json!({"records":[],"evolution":null,"document":final_graph,"document_mutation":true})
            {
                return Err(bad("atomic assembly prefix differs"));
            }
        }
        if native["document"] != final_graph
            || native["evolution"] != Value::Null
            || native["document_mutation"] != true
        {
            return Err(bad(
                "atomic assembly actual intermediate/final graph differs",
            ));
        }
    }
    let removed_indexes = consumed
        .iter()
        .map(|id| {
            live_ids[id]
                .as_u64()
                .ok_or_else(|| bad("atomic removal snapshot index"))
        })
        .collect::<Result<BTreeSet<_>>>()?;
    let remaining = arr(&source["current"])?
        .iter()
        .filter(|row| !row.as_u64().is_some_and(|i| removed_indexes.contains(&i)))
        .cloned()
        .collect::<Vec<_>>();
    if assembly_steps == 0 || next["current"] != json!(remaining) {
        return Err(bad("atomic live roots differ"));
    }
    let mut reserved = BTreeSet::new();
    for table in [
        "layers",
        "materials",
        "objects",
        "definitions",
        "instances",
        "groups",
    ] {
        for row in arr(&final_graph[table])? {
            let id = row["id"]
                .as_str()
                .ok_or_else(|| bad("atomic document UUID"))?;
            if !reserved.insert(id) {
                return Err(bad("atomic document UUID duplicate"));
            }
        }
    }
    let actual_reserved = arr(&next["allocated_document"])?;
    let keys = actual_reserved
        .iter()
        .map(|v| v.as_str().ok_or_else(|| bad("atomic reserved UUID")))
        .collect::<Result<BTreeSet<_>>>()?;
    if keys != reserved || keys.len() != actual_reserved.len() {
        return Err(bad("atomic reserved UUID inventory differs"));
    }
    let mut proof = json!({"physical_mode":"atomic_flat_block_assembly","logical_document_edit_count":c.logical_count,"physical_native_command_count":c.physical_count,"prior_geometry_history_entries_preserved":prior.len(),"atomic_assembly_history_steps":assembly_steps,"atomic_assembly_undo_reinstates_attached_source_roots":assembly_steps==1,"consumed_source_bodies":consumed.len(),"sequential_checkpoint_lower_bound_bytes":c.lower_bound});
    if assembly_steps > 1 {
        // Native kernel apply publishes one private checkpoint transaction,
        // but each physical command retains its own real Undo entry.
        proof["native_batch_publication_atomic"] = json!(true);
        proof["assembly_undo_scope"] = json!("one_undo_per_physical_assembly_edit");
    }
    Ok(proof)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};
    fn path(env: &str) -> PathBuf {
        PathBuf::from(std::env::var_os(env).unwrap())
    }
    #[test]
    #[ignore = "requires a real previously generated small public/synthetic draft and pinned new native carrier"]
    fn actual_host_compact_assembly_uses_retained_seed_document() {
        let draft = path("TOMOAI_ATOMIC_DRAFT");
        let native = path("TOMOAI_NATIVE_CLI");
        let pin = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let out = path("TOMOAI_ATOMIC_OUT");
        let candidate: Value =
            serde_json::from_slice(&fs::read(draft.join("agent-candidate.json")).unwrap()).unwrap();
        let seed = draft.join("geometry/master.checkpoint.json");
        let raw = fs::read(&seed).unwrap();
        let mut manifest = candidate["document_manifest_template"].clone();
        manifest["checkpoint_sha256"] = json!(sha(&raw));
        let r = crate::reference_runner::run_document_assembly_mode(
            &serde_json::to_vec(&manifest).unwrap(),
            &seed,
            &native,
            &pin,
            &out,
            true,
        )
        .unwrap();
        assert_eq!(r["atomic_assembly"]["atomic_assembly_history_steps"], 1);
        assert_eq!(r["native_graph_verified"], true);
        assert_eq!(
            r["source_body_archives_byte_identical"],
            candidate["assembly_plan"]["components"]
                .as_array()
                .unwrap()
                .len()
        );
    }
    #[test]
    #[ignore = "read-only retained actual large assembly source/plan/optional recovered checkpoint"]
    fn retained_large_plan_selects_atomic_and_cold_verifies_if_recovered() {
        let source = fs::read(path("TOMOAI_ATOMIC_SOURCE")).unwrap();
        let plan: Value =
            serde_json::from_slice(&fs::read(path("TOMOAI_ATOMIC_PLAN")).unwrap()).unwrap();
        let src: Value = serde_json::from_slice(&source).unwrap();
        let compact = derive(&plan, &src, &source).unwrap().unwrap();
        assert!(compact.lower_bound > NATIVE_CAP);
        assert_eq!(choose(&plan, &source, false).unwrap(), compact.batch);
        assert!(compact.physical_count < compact.logical_count);
        if let Some(p) = std::env::var_os("TOMOAI_ATOMIC_BATCH") {
            let actual: Value = serde_json::from_slice(&fs::read(p).unwrap()).unwrap();
            assert_eq!(actual, compact.batch);
        }
        println!(
            "native source bytes={}, lower={}, logical={}, physical={}",
            source.len(),
            compact.lower_bound,
            compact.logical_count,
            compact.physical_count
        );
        if let Some(p) = std::env::var_os("TOMOAI_ATOMIC_NEXT") {
            let next = fs::read(p).unwrap();
            let r = super::super::verify(&plan, &source, &next).unwrap();
            assert_eq!(r["native_graph_verified"], true);
            assert_eq!(
                r["atomic_assembly"]["physical_native_command_count"],
                compact.physical_count
            );
            println!("{}", r);
        }
    }
}
