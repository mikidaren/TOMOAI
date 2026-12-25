//! Verified cold current-profile controls from the retained native seed
//! transaction. No fresh native calls, geometry authoring or rectangle fallback.
use super::*;
use nominal_recovery::{load_retained_profile, pin_seed, SeedPin};
pub(crate) struct VerifiedWorldProfile {
    pub(crate) current_cp: Value,
    pub(crate) current_cp_raw: Vec<u8>,
    pub(crate) receipt_sha256: String,
    pub(crate) checkpoint_sha256: String,
    pub(crate) controls: Value,
    pub(crate) feedback_origin_checkpoint_sha256: String,
    pub(crate) feedback_origin_goal_sha256: Option<String>,
    pub(crate) feedback_ancestors: Vec<(String, u64, u64)>,
    pub(crate) protected_voids: Vec<RawLoft>,
    source_pins: Vec<InputPin>,
    retained_pins: Vec<SeedPin>,
}
impl VerifiedWorldProfile {
    pub(crate) fn current_feedback_checkpoint(&self) -> Result<(String, u64, u64)> {
        Ok((
            self.checkpoint_sha256.clone(),
            self.controls["revision"]
                .as_u64()
                .ok_or_else(|| bad("profile revision"))?,
            self.controls["world_occurrences_checked"]
                .as_u64()
                .ok_or_else(|| bad("profile occurrence count"))?,
        ))
    }
    pub(crate) fn profile_raw_stations(body: &Value, root: [f64; 3]) -> Result<Value> {
        raw_stations(body, root)
    }
    pub(crate) fn pin_local(
        &mut self,
        path: &Path,
        cap: usize,
        expected: Option<&str>,
    ) -> Result<Vec<u8>> {
        regular_canonical_artifact(path)?;
        let sha = match expected {
            Some(s) => s.to_owned(),
            None => digest_file(path, cap as u64)?,
        };
        pin_seed(&mut self.retained_pins, path.to_path_buf(), cap, &sha)
    }
    pub(crate) fn verify_pins(&self) -> Result<()> {
        verify_all_pins(&self.source_pins)?;
        verify_seed_pins(&self.retained_pins)
    }
}
fn read_local(dir: &Path, file: &str, cap: usize, pins: &mut Vec<SeedPin>) -> Result<Vec<u8>> {
    let path = dir.join(file);
    regular_canonical_artifact(&path)?;
    let sha = digest_file(&path, cap as u64)?;
    pin_seed(pins, path, cap, &sha)
}
fn as_json(raw: &[u8]) -> Result<Value> {
    serde_json::from_slice(raw).map_err(|_| bad("world profile cold JSON"))
}
fn raw_stations(b: &Value, root: [f64; 3]) -> Result<Value> {
    from_native_archive(b, root)?;
    let p = xyz(&b["placement"]["origin"])?;
    let points = rows(&b["vertices"])?
        .iter()
        .map(|v| xyz(&v["position"]))
        .collect::<Result<Vec<_>>>()?;
    let zlo = points.iter().map(|v| v[2]).fold(f64::INFINITY, f64::min);
    let zhi = points
        .iter()
        .map(|v| v[2])
        .fold(f64::NEG_INFINITY, f64::max);
    let mut rings = Vec::new();
    for z in [zlo, zhi] {
        let ring = points.iter().filter(|v| v[2] == z).collect::<Vec<_>>();
        if ring.len() != 4 {
            return Err(bad("cold profile ring coverage"));
        }
        let lo: [f64; 2] =
            std::array::from_fn(|k| ring.iter().map(|v| v[k]).fold(f64::INFINITY, f64::min));
        let hi: [f64; 2] =
            std::array::from_fn(|k| ring.iter().map(|v| v[k]).fold(f64::NEG_INFINITY, f64::max));
        rings.push(json!({"z_factors_m":[z,p[2],root[2]],"xy_min_factors_m":[[lo[0],p[0],root[0]],[lo[1],p[1],root[1]]],"xy_max_factors_m":[[hi[0],p[0],root[0]],[hi[1],p[1],root[1]]]}));
    }
    Ok(json!(rings))
}
pub(crate) fn load_world_profile_successor(
    draft: &Path,
    previous: &[PathBuf],
    attempt: &Path,
    recovered: &Path,
    manifest_raw: &[u8],
    manifest_sha: &str,
) -> Result<VerifiedWorldProfile> {
    if !recovered.is_absolute() {
        return Err(bad("explicit recovered profile directory required"));
    }
    let dir = fs::canonicalize(recovered).map_err(|_| bad("recovered profile directory"))?;
    let nominal_recovery::RetainedProfile {
        h,
        r,
        prepared,
        archives,
        receipts,
        mut pins,
        raw,
        recovery,
    } = load_retained_profile(draft, previous, attempt, manifest_raw, manifest_sha)?;
    let request = read_local(&dir, "request.json", 32768, &mut pins)?;
    let manifest = read_local(&dir, "seed-manifest.json", 128 * 1024, &mut pins)?;
    let source = read_local(&dir, "source.checkpoint.json", MAX_CP, &mut pins)?;
    if request != raw || manifest != manifest_raw || source != h.cp_raw {
        return Err(bad("cold profile provenance differs"));
    }
    let (expected, command, proof) = profile_proof(&h, &r, &prepared, &archives)?;
    if as_json(&read_local(
        &dir,
        "raw-proof.json",
        4 * 1024 * 1024,
        &mut pins,
    )?)? != proof
        || as_json(&read_local(
            &dir,
            "world-profile.batch.json",
            16 * 1024 * 1024,
            &mut pins,
        )?)? != json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":r.revision,"commands":[command]})
    {
        return Err(bad("cold profile proof or native graph mutation differs"));
    }
    let cp_raw = read_local(&dir, "successor.checkpoint.json", MAX_CP, &mut pins)?;
    let cp = as_json(&cp_raw)?;
    super::super::super::super::component_refinement::verify_atomic_transition(
        &h.cp, &cp, &expected,
    )?;
    let g = graph(&cp)?;
    if g != &expected || cp["revision"].as_u64() != r.revision.checked_add(1) {
        return Err(bad("cold profile successor graph differs"));
    }
    let result_raw = read_local(&dir, "result.json", 4 * 1024 * 1024, &mut pins)?;
    let result = as_json(&result_raw)?;
    let carrier = as_json(&read_local(
        &dir,
        "stage-001.stdout.json",
        65536,
        &mut pins,
    )?)?;
    if carrier["ok"] != true
        || carrier["base_revision"] != r.revision
        || carrier["revision"] != cp["revision"]
        || carrier["command_count"] != 1
    {
        return Err(bad("cold profile native receipt differs"));
    }
    let native_pin = str_key(&result, "native_cli_sha256")?;
    if native_pin.len() != 64
        || !native_pin.bytes().all(|v| v.is_ascii_hexdigit())
        || &profile_receipt(
            &h, &r, &prepared, &receipts, &proof, &cp, &cp_raw, native_pin, &recovery,
        ) != &result
    {
        return Err(bad("cold profile result receipt differs"));
    }
    let mut members = Vec::new();
    let mut voids = Vec::new();
    let mut keys = BTreeSet::new();
    let selected_names = prepared
        .changed
        .iter()
        .map(|(r, _)| r.instance.as_str())
        .collect::<BTreeSet<_>>();
    for ((req, p), raw) in prepared.changed.iter().zip(archives.iter()) {
        for s in &p.seeds {
            let archive = raw
                .get(&s.id)
                .ok_or_else(|| bad("cold profile seed identity"))?;
            if let Some(id) = &s.object {
                let o = unique(&g["objects"], "id", id)?;
                if o["owner"]["id"] != p.definition
                    || o["geometry"]["entity"]["archive"] != *archive
                {
                    return Err(bad("cold profile original object/seed ownership differs"));
                }
                let b = body(o)?;
                let (part, logical, role) =
                    if let Some(c) = h.controls.iter().find(|c| c["body_id"] == s.id) {
                        (
                            str_key(c, "part")?.to_owned(),
                            str_key(c, "part")?.to_owned(),
                            str_key(c, "role")?.to_owned(),
                        )
                    } else {
                        let c = unique(&h.candidate["assembly_plan"]["components"], "id", &s.id)?;
                        let logical = c["claims"]
                            .as_array()
                            .and_then(|x| x.first())
                            .and_then(Value::as_str)
                            .unwrap_or(&s.id)
                            .to_owned();
                        (
                            format!("member/{}", s.id),
                            logical,
                            str_key(c, "role")?.to_owned(),
                        )
                    };
                if !keys.insert((req.instance.clone(), part.clone())) {
                    return Err(bad("cold profile logical member key collision"));
                }
                members.push(json!({"prototype":req.prototype,"instance":req.instance,"part":part,"logical_part":logical,"role":role,"body_id":s.id,"object_id":id,"definition_id":p.definition,"root_id":p.root,"root_translation_m":p.root_translation,
                    "source_world_nominal_bounds_mm":{"min_mm":s.lo,"max_mm":s.hi},"profile_station_mapping":p.sections,"raw_world_stations":raw_stations(&b,p.root_translation)?,"native_archive_sha256":digest(archive.as_bytes())}));
            } else {
                let b = as_json(archive.as_bytes())?;
                voids.push(from_native_archive(&b, p.root_translation)?);
            }
        }
    }
    for v in rows(&h.candidate["world_protected_voids"])? {
        if selected_names.contains(str_key(v, "instance")?) {
            continue;
        }
        let lo = mm(&v["bounds_mm"]["origin_mm"])?;
        let hi = add(lo, mm(&v["bounds_mm"]["size_mm"])?)?;
        voids.push(raw_void(lo, hi)?);
    }
    if proof["selected_member_count"] != members.len()
        || proof["protected_void_count"] != voids.len()
    {
        return Err(bad("cold profile member/void coverage differs"));
    }
    verify_all_pins(&h.pins)?;
    verify_seed_pins(&pins)?;
    let cp_sha = digest(&cp_raw);
    let receipt_sha = digest(&result_raw);
    let controls = json!({"schema":"tomoai.world-profile-successor-controls/1","source_receipt_sha256":receipt_sha,"checkpoint_sha256":cp_sha,"revision":cp["revision"],"world_occurrences_checked":proof["world_occurrences_checked"],"members":members,"stationary_anchors":prepared.anchors,"world_protected_void_count":voids.len(),"raw_material_proof":proof,"execution_authorized":false,"piecewise_planar_not_curved":true,"old_rectangle_chain_continuation_supported":false});
    Ok(VerifiedWorldProfile {
        current_cp: cp,
        current_cp_raw: cp_raw,
        receipt_sha256: receipt_sha,
        checkpoint_sha256: cp_sha,
        controls,
        feedback_origin_checkpoint_sha256: h.original_checkpoint_sha256.clone(),
        feedback_origin_goal_sha256: h.binding["original_prompt_sha256"]
            .as_str()
            .map(str::to_owned),
        feedback_ancestors: Vec::new(),
        protected_voids: voids,
        source_pins: h.pins,
        retained_pins: pins,
    })
}
pub(crate) fn inspect_world_profile_successor(
    draft: &Path,
    previous: &[PathBuf],
    attempt: &Path,
    recovered: &Path,
    manifest_raw: &[u8],
    manifest_sha: &str,
) -> Result<Value> {
    Ok(load_world_profile_successor(
        draft,
        previous,
        attempt,
        recovered,
        manifest_raw,
        manifest_sha,
    )?
    .controls)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "actual operator-selected retained world profile; read-only native archive verification"]
    fn actual_cold_recovered_world_profile_controls() {
        let env = |k: &str| PathBuf::from(std::env::var_os(k).unwrap());
        let draft = env("TOMOAI_PROFILE_COLD_DRAFT");
        let previous = std::env::var_os("TOMOAI_PROFILE_COLD_PREVIOUS")
            .map(PathBuf::from)
            .into_iter()
            .collect::<Vec<_>>();
        let attempt = env("TOMOAI_PROFILE_COLD_ATTEMPT");
        let recovered = env("TOMOAI_PROFILE_COLD_RECOVERED");
        let m = fs::read(env("TOMOAI_PROFILE_COLD_MANIFEST")).unwrap();
        let sha = std::env::var("TOMOAI_PROFILE_COLD_MANIFEST_SHA").unwrap();
        let expected_cp = std::env::var("TOMOAI_PROFILE_COLD_EXPECTED_CP").unwrap();
        let expected_members: usize = std::env::var("TOMOAI_PROFILE_COLD_EXPECTED_MEMBERS")
            .unwrap()
            .parse()
            .unwrap();
        let loaded =
            load_world_profile_successor(&draft, &previous, &attempt, &recovered, &m, &sha)
                .unwrap();
        assert_eq!(loaded.checkpoint_sha256, expected_cp);
        assert_eq!(digest(&loaded.current_cp_raw), expected_cp);
        assert_eq!(loaded.current_cp["revision"], loaded.controls["revision"]);
        assert_eq!(
            rows(&loaded.controls["members"]).unwrap().len(),
            expected_members
        );
        assert_eq!(
            loaded.protected_voids.len(),
            loaded.controls["world_protected_void_count"]
                .as_u64()
                .unwrap() as usize
        );
        let mut roles = BTreeMap::<String, usize>::new();
        for member in rows(&loaded.controls["members"]).unwrap() {
            *roles
                .entry(str_key(member, "role").unwrap().to_owned())
                .or_default() += 1;
            assert_eq!(rows(&member["raw_world_stations"]).unwrap().len(), 2);
        }
        loaded.verify_pins().unwrap();
        println!(
            "{}",
            json!({"checkpoint_sha256":loaded.checkpoint_sha256,"receipt_sha256":loaded.receipt_sha256,"revision":loaded.controls["revision"],"member_count":expected_members,"roles":roles,"void_count":loaded.protected_voids.len(),"world_occurrences_checked":loaded.controls["world_occurrences_checked"],"read_only":true})
        );
    }
}
