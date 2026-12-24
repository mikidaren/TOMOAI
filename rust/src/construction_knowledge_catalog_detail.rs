//! In-process, explicitly selected local declaration review. This is not a
//! generic search/agent tool and must not be relayed to a model provider.
use super::*;

const MAX_SELECTED_CARDS: usize = 64;

pub struct LocalDeclaredReview<'a> {
    catalog: &'a LocalCatalog,
    selected: BTreeSet<String>,
}

fn declaration_scope(e: &Entry, kind: &str, state: &str) -> Value {
    json!({"schema":"tomoai.construction-local-declaration-review/2","kind":kind,"state":state,
        "card_id":e.card.card_id,"batch_sha256":e.batch_sha256,"raw_record_sha256":e.row_sha256,"row_1based":e.row_1based,
        "source_publication_verified":false,"source_measurement_verified":false,"rights_status":"unknown_local_review_only",
        "material_verified":false,"construction_sequence_verified":false,"geometry_verified":false,
        "public_redistribution_authorized":false,"model_egress_authorized":false,"execution_authorized":false})
}
impl<'a> LocalDeclaredReview<'a> {
    /// Only the trusted local owning UI/operator may select source cards for
    /// this detail view. Do not treat a search hit or a model choice as consent.
    pub fn new(catalog: &'a LocalCatalog, explicitly_selected_card_ids: &[String]) -> Result<Self> {
        if !(1..=MAX_SELECTED_CARDS).contains(&explicitly_selected_card_ids.len()) {
            return Err(cap("explicit bounded local card detail selection required"));
        }
        let mut selected = BTreeSet::new();
        for key in explicitly_selected_card_ids {
            if !id(key) || !catalog.entries.contains_key(key) || !selected.insert(key.clone()) {
                return Err(bad("invalid or duplicate local detail card selection"));
            }
        }
        Ok(Self { catalog, selected })
    }
    fn entry(&self, card_id: &str) -> Result<&Entry> {
        if !id(card_id) || !self.selected.contains(card_id) {
            return Err(Fault::new(
                ErrorCode::WriteNotAuthorized,
                "card not explicitly selected for local detail review",
            ));
        }
        self.catalog
            .entries
            .get(card_id)
            .ok_or_else(|| bad("local selected card unavailable"))
    }
    /// Read one exact source parameter. Missing role/key are distinguished
    /// from an explicit unspecified quantity. No recommended value is produced.
    pub fn review_declared_parameter(
        &self,
        card_id: &str,
        exact_role: &str,
        exact_parameter: &str,
    ) -> Result<Value> {
        let e = self.entry(card_id)?;
        if !id(exact_role) || !id(exact_parameter) {
            return Err(bad("exact local role and parameter keys required"));
        }
        let Some(c) = e.card.components.iter().find(|c| c.role == exact_role) else {
            let mut r = declaration_scope(e, "parameter", "role_not_declared");
            r["role"] = json!(exact_role);
            r["parameter_key"] = json!(exact_parameter);
            r["quantity"] = Value::Null;
            return Ok(r);
        };
        let Some(p) = c.parameters.iter().find(|p| p.key == exact_parameter) else {
            let mut r = declaration_scope(e, "parameter", "parameter_not_declared");
            r["role"] = json!(exact_role);
            r["parameter_key"] = json!(exact_parameter);
            r["quantity"] = Value::Null;
            return Ok(r);
        };
        let (qualified, degenerate) = quantity(&p.quantity)?;
        let state = if p.quantity["state"] == "unspecified" {
            "quantity_explicitly_unspecified"
        } else if qualified {
            "declared_inclusive_lower_bound"
        } else if degenerate {
            "declared_degenerate_typical_range"
        } else {
            "quantity_declared"
        };
        let mut r = declaration_scope(e, "parameter", state);
        r["role"] = json!(exact_role);
        r["parameter_key"] = json!(exact_parameter);
        r["quantity"] = p.quantity.clone();
        r["interpretation"] = json!(p.interpretation);
        r["project_parameter_value"] = Value::Null;
        r["source_dimension_basis_only"] = json!(true);
        Ok(r)
    }
    /// Read one exact directed relationship by role pair and declared kind.
    /// Multiple alternate rows are not collapsed; notes are not variant IDs.
    pub fn review_declared_relationship(
        &self,
        card_id: &str,
        from_role: &str,
        to_role: &str,
        kind: &str,
    ) -> Result<Value> {
        let e = self.entry(card_id)?;
        if !id(from_role) || !id(to_role) || from_role == to_role || !txt(kind, 32) {
            return Err(bad(
                "exact directed local role and relationship keys required",
            ));
        }
        let relation_kind: RelationKind = serde_json::from_value(json!(kind))
            .map_err(|_| bad("unknown local relationship kind"))?;
        let roles = e
            .card
            .components
            .iter()
            .map(|c| c.role.as_str())
            .collect::<BTreeSet<_>>();
        let matches = e
            .card
            .relations
            .iter()
            .filter(|r| r.from_role == from_role && r.to_role == to_role && r.kind == relation_kind)
            .collect::<Vec<_>>();
        let state = if !roles.contains(from_role) || !roles.contains(to_role) {
            "role_not_declared"
        } else if matches.is_empty() {
            "relationship_not_declared"
        } else if matches.len() != 1 {
            "ambiguous_alternate_relationships"
        } else {
            "relationship_declared_only"
        };
        let mut out = declaration_scope(e, "relationship", state);
        out["from_role"] = json!(from_role);
        out["to_role"] = json!(to_role);
        out["relationship_kind"] = json!(kind);
        out["match_count"] = json!(matches.len());
        out["relationship"] = Value::Null;
        out["support_verified"] = json!(false);
        out["contact_verified"] = json!(false);
        out["clearance_verified"] = json!(false);
        if let [r] = matches.as_slice() {
            out["relationship"] = serde_json::to_value(r)
                .map_err(|_| bad("local relationship declaration serialization"))?;
            out["normal_declared"] = json!(r.normal.is_some());
            out["normal_inferred"] = json!(false);
            out["alternate_scope"] = json!(match r.alternate_set.as_deref() {
                None => "not_declared",
                Some(s) if id(s) => "declared_label_only",
                Some(_) => "unresolved_note_not_identity",
            });
        }
        Ok(out)
    }
    /// Preserve the original use constraints and exclusions for a selected
    /// local reference. No construction order or material is inferred.
    pub fn review_declared_application(&self, card_id: &str) -> Result<Value> {
        let e = self.entry(card_id)?;
        let mut r = declaration_scope(e, "application", "application_declared_only");
        r["application"] = serde_json::to_value(&e.card.application)
            .map_err(|_| bad("local application declaration serialization"))?;
        r["limitations"] = json!(e.card.limitations);
        r["construction_order_declared"] =
            json!(!e.card.modeling_strategy.construction_order.is_empty());
        r["declared_construction_order"] = json!(e.card.modeling_strategy.construction_order);
        r["geometric_limits_declared"] = json!(!e.card.verification.geometric_limits.is_empty());
        r["declared_geometric_limits"] = json!(e.card.verification.geometric_limits);
        Ok(r)
    }
}
