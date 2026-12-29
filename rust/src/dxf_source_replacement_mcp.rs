//! Host-bound source-replacement review. The actor never acquires write authority.
use super::*;
pub(crate) const TOOL: &str = "tomoai_review_source_replacements";

#[derive(Clone, Serialize)]
pub struct PendingSourceReplacement {
    pub schema: &'static str,
    pub catalog: PathBuf,
    pub catalog_sha256: String,
    pub selected_review_id: String,
    pub current_checkpoint_sha256: String,
    pub current_revision: u64,
    pub owner_confirmation_required: bool,
}
pub struct SourceReplacementSession {
    catalog: PathBuf,
    pin: String,
    checkpoint: String,
    revision: u64,
    value: Value,
    pending: Option<PendingSourceReplacement>,
}
#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum Query {
    Catalog {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_limit")]
        limit: usize,
    },
    Inspect {
        review_id: String,
    },
    Prepare {
        review_id: String,
    },
}
fn default_limit() -> usize {
    16
}
pub(crate) fn tool_schema() -> Value {
    json!({"oneOf":[
      {"type":"object","properties":{"operation":{"const":"catalog"},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":64}},"required":["operation"],"additionalProperties":false},
      {"type":"object","properties":{"operation":{"const":"inspect"},"review_id":{"type":"string"}},"required":["operation","review_id"],"additionalProperties":false},
      {"type":"object","properties":{"operation":{"const":"prepare"},"review_id":{"type":"string"}},"required":["operation","review_id"],"additionalProperties":false}
    ]})
}
fn compact(entry: &Value) -> Value {
    let p = &entry["proposal"];
    json!({"review_id":entry["review_id"],"old_component_id":p["old_component_id"],"replacement_component_id":p["replacement_component_id"],
        "class":p["old_component"]["class"],"nominal_level_elevation_mm":p["old_component"]["nominal_level_elevation_mm"],
        "old_bounds_mm":p["old_component"]["nominal_world_bounds_mm"],"replacement_bounds_mm":p["replacement_component"]["nominal_world_bounds_mm"],
        "reason":p["selection"]["reason"],"owner_confirmation_required":true,"measurement_verified":false})
}
impl SourceReplacementSession {
    pub fn open(
        catalog: PathBuf,
        pin: String,
        current_checkpoint_sha256: String,
        current_revision: u64,
    ) -> Result<Self> {
        let v = read(&catalog, &pin)?;
        if v["schema"] != "tomoai.source-replacement-catalog/1"
            || v["source_checkpoint_sha256"] != current_checkpoint_sha256
            || v["source_revision"] != current_revision
            || !v["entries"].as_array().is_some_and(|r| !r.is_empty())
        {
            return Err(bad(
                "source replacement catalog differs from current host head",
            ));
        }
        Ok(Self {
            catalog,
            pin,
            checkpoint: current_checkpoint_sha256,
            revision: current_revision,
            value: v,
            pending: None,
        })
    }
    fn selected(&self, id: &str) -> Result<&Value> {
        let entries = self.value["entries"].as_array().unwrap();
        let found = entries
            .iter()
            .filter(|r| r["review_id"] == id)
            .collect::<Vec<_>>();
        let [entry] = found.as_slice() else {
            return Err(bad("unknown source replacement review choice"));
        };
        let proposal = &entry["proposal"];
        let selection: Selection = serde_json::from_value(proposal["selection"].clone())
            .map_err(|_| bad("source catalog selection"))?;
        if review_id(proposal)? != id || candidate(&selection)? != *proposal {
            return Err(bad("source replacement review evidence changed"));
        }
        Ok(entry)
    }
    pub(crate) fn query(&mut self, args: &Value) -> Result<Value> {
        if digest_file(&self.catalog, 128 * 1024 * 1024)? != self.pin {
            self.pending = None;
            return Err(bad("source replacement catalog changed"));
        }
        let q: Query = serde_json::from_value(args.clone())
            .map_err(|_| bad("source review tool arguments"))?;
        let entries = self.value["entries"].as_array().unwrap();
        match q {
            Query::Catalog { offset, limit } => {
                if limit == 0 || limit > 64 || offset > entries.len() {
                    return Err(bad("source review catalog page"));
                }
                Ok(
                    json!({"schema":"tomoai.source-replacement-catalog-observation/1","source_checkpoint_sha256":self.checkpoint,"source_revision":self.revision,
                    "candidate_count":entries.len(),"entries":entries.iter().skip(offset).take(limit).map(compact).collect::<Vec<_>>(),
                    "next_offset":(offset+limit<entries.len()).then_some(offset+limit),"native_geometry_written":false}),
                )
            }
            Query::Inspect { review_id } => {
                let e = self.selected(&review_id)?;
                let p = &e["proposal"];
                Ok(
                    json!({"schema":"tomoai.source-replacement-inspection/1","candidate":compact(e),
                    "old_source_segment_references":p["old_component"]["source_segment_references"],
                    "replacement_source_segment_references":p["replacement_component"]["source_segment_references"],
                    "old_native_occurrences":p["old_native_occurrences"],"replacement_native_occurrences":p["replacement_component"]["native_occurrences"],
                    "source_checkpoint_sha256":self.checkpoint,"source_revision":self.revision,"native_geometry_written":false}),
                )
            }
            Query::Prepare { review_id } => {
                let e = self.selected(&review_id)?;
                let candidate = compact(e);
                self.pending = Some(PendingSourceReplacement {
                    schema: "tomoai.source-replacement-pending-owner-approval/1",
                    catalog: self.catalog.clone(),
                    catalog_sha256: self.pin.clone(),
                    selected_review_id: review_id.clone(),
                    current_checkpoint_sha256: self.checkpoint.clone(),
                    current_revision: self.revision,
                    owner_confirmation_required: true,
                });
                Ok(
                    json!({"schema":"tomoai.source-replacement-pending-owner-approval/1","state":"awaiting_explicit_owner_confirmation","selected_review_id":review_id,"catalog_sha256":self.pin,
                    "source_checkpoint_sha256":self.checkpoint,"source_revision":self.revision,"candidate":candidate,"owner_confirmation_required":true,
                    "native_undo_steps":2,"single_native_undo":false,"project_write_authorized":false,"native_geometry_written":false}),
                )
            }
        }
    }
    pub(crate) fn has_pending(&self) -> bool {
        self.pending.is_some()
    }
    pub(crate) fn take_pending(&mut self) -> Option<PendingSourceReplacement> {
        self.pending.take()
    }
}
