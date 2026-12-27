//! One source-only correction for a retained, known nominal direction conflict.
use super::*;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revision {
    #[serde(rename = "type")]
    kind: String,
    level_id: String,
    rotation_degrees: f64,
}

fn revise(scope: &Value, choice: Revision) -> Option<Value> {
    let r = &scope["registration"];
    let advisory = &r["direction_advisory"];
    if choice.kind != "floor_registration_revision"
        || scope["level_id"] != choice.level_id
        || advisory["state"] != "nominal_direction_conflict"
        || advisory["native_second_point_matched"] != true
        || r["native_source_point_matched"] != true
        || !choice.rotation_degrees.is_finite()
    {
        return None;
    }
    let anchor: [f64; 2] = serde_json::from_value(r["source_anchor_xy"].clone()).ok()?;
    let second: [f64; 2] = serde_json::from_value(advisory["source_point_xy"].clone()).ok()?;
    let expected: [f64; 2] =
        serde_json::from_value(advisory["expected_world_direction_xy"].clone()).ok()?;
    let dx = second[0] - anchor[0];
    let dy = second[1] - anchor[1];
    let norm = dx.hypot(dy);
    let en = expected[0].hypot(expected[1]);
    if !norm.is_finite() || norm <= 0. || !en.is_finite() || en <= 0. {
        return None;
    }
    let (sin, cos) = match choice.rotation_degrees.rem_euclid(360.) {
        0. => (0., 1.),
        90. => (1., 0.),
        180. => (0., -1.),
        270. => (-1., 0.),
        a => a.to_radians().sin_cos(),
    };
    let p = [
        cos * dx / norm - sin * dy / norm,
        sin * dx / norm + cos * dy / norm,
    ];
    let q = [expected[0] / en, expected[1] / en];
    let dot = p[0] * q[0] + p[1] * q[1];
    let cross = p[0] * q[1] - p[1] * q[0];
    let angle = cross.abs().atan2(dot).to_degrees();
    if !angle.is_finite() || dot <= 0. {
        return None;
    }
    let mut out = r.clone();
    out["rotation_degrees"] = json!(choice.rotation_degrees);
    out["direction_advisory"]["nominal_direction_angle_difference_degrees"] = json!(angle);
    out["direction_advisory"]["state"] = json!(if angle <= 1e-9 {
        "nominal_direction_aligned"
    } else {
        "nominal_direction_offset"
    });
    Some(out)
}

impl CompatibleHost {
    /// Trusted scope must be copied from the same source-bound level schedule.
    /// No native execution, new source inputs, or changed anchor/scale/elevation.
    pub fn revise_floor_registration_once(
        &mut self,
        original_prompt: &str,
        scope: &Value,
        allow_derived_text: bool,
    ) -> Result<Value> {
        let r = &scope["registration"];
        let a = &r["direction_advisory"];
        let mut result = json!({"schema":"tomoai.floor-registration-revision/1","state":"not_needed","level_id":scope["level_id"],"source_sha256":scope["source_sha256"],"registration":r,"original_registration":r,"actual_geometry_generated":false,"project_write_authorized":false,"orientation_verified":false,"measurement_verified":false,"automatic_replay_authorized":false,"provider_boundary_attempts":0,"total_reported_tokens":0,"token_usage_complete":true});
        if a["state"] != "nominal_direction_conflict" {
            return Ok(result);
        }
        result["state"] = json!("conflict_unresolved");
        if !allow_derived_text
            || self.run_started
            || !self.receipts.is_empty()
            || self.research_requested
            || self.local_reference_images.is_some()
            || self.cancel.is_cancelled()
            || crate::goal_planner::strict_offline(original_prompt)
            || scope["level_id"].as_str().is_none()
            || scope["source_sha256"].as_str().is_none()
            || r["native_source_point_matched"] != true
            || a["native_second_point_matched"] != true
        {
            return Ok(result);
        }
        let frame = json!({"schema":"tomoai.floor-registration-revision-turn/1","original":original_prompt,
            "level_id":scope["level_id"],"source_sha256":scope["source_sha256"],"group":scope["group"],
            "elevation_mm":scope["elevation_mm"],"source_anchor_xy":r["source_anchor_xy"],
            "world_anchor_xy_mm":r["world_anchor_xy_mm"],"original_rotation_degrees":r["rotation_degrees"],
            "mm_per_source_unit":r["mm_per_source_unit"],"source_second_point_xy":a["source_point_xy"],
            "expected_world_direction_xy":a["expected_world_direction_xy"],
            "nominal_direction_conflict":a["nominal_direction_angle_difference_degrees"],
            "reply_contract":{"type":"floor_registration_revision","level_id":scope["level_id"],"rotation_degrees":"number"},
            "instruction":"Correct only this floor's nominal rotation, to align the observed source vector (anchor to second point) with the retained expected world direction. No geometry, no other edits, no source or survey claim. Return exactly one JSON object."});
        let payload = serde_json::to_vec(&frame).map_err(|_| {
            err(
                ErrorCode::InvalidIntent,
                "floor registration correction encoding",
            )
        })?;
        if !self.allow_provider_payload(&payload) {
            return Ok(result);
        }
        self.run_started = true;
        self.config.stop_after_unreported_usage = true;
        let reply = self.infer(&payload, Instant::now() + self.config.timeout, 8192);
        if let Ok(reply) = reply {
            if let Ok(value) = strict_json_bounded(&reply, 8192) {
                result["decision"] = value.clone();
                if let Ok(choice) = serde_json::from_value(value) {
                    if let Some(registration) = revise(scope, choice) {
                        if !self.cancel.is_cancelled() {
                            result["state"] = json!("revised_nominal");
                            result["registration"] = registration;
                        }
                    }
                }
            }
        }
        result["provider_boundary_attempts"] = json!(self.receipts.len());
        result["provider_http_receipts"] = json!(self.receipts);
        result["total_reported_tokens"] = json!(self
            .receipts
            .iter()
            .any(|r| r["reported_usage"].is_object())
            .then_some(self.total_tokens));
        result["token_usage_complete"] = json!(
            !self.receipts.is_empty()
                && self
                    .receipts
                    .iter()
                    .all(|r| r["state"] == "valid_reply" && r["usage_complete"] == true)
        );
        result["mode"] = json!(if self.config.provider.is_local() {
            "loopback_response"
        } else if self.receipts.iter().any(|r| r["state"] == "valid_reply") {
            "live_llm"
        } else {
            "provider_attempt_unverified"
        });
        result["actual_remote_model_calls"] = if self.config.provider.is_local() {
            json!(0)
        } else {
            Value::Null
        };
        Ok(result)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retained_conflict_rotation_is_only_changed_field() {
        let scope = json!({"level_id":"upper","registration":{"anchor_id":"A","source_anchor_xy":[100,200],"world_anchor_xy_mm":[1500,-2500],"rotation_degrees":180,"mm_per_source_unit":1,"native_source_point_matched":true,"references":[{"receipt_id":1}],"direction_advisory":{"state":"nominal_direction_conflict","native_second_point_matched":true,"source_point_xy":[110,200],"expected_world_direction_xy":[1,0],"nominal_direction_angle_difference_degrees":180,"references":[{"receipt_id":1}]}}});
        let choice = |rotation| Revision {
            kind: "floor_registration_revision".into(),
            level_id: "upper".into(),
            rotation_degrees: rotation,
        };
        assert!(revise(&scope, choice(180.)).is_none());
        let corrected = revise(&scope, choice(0.)).unwrap();
        assert_eq!(
            corrected["direction_advisory"]["state"],
            "nominal_direction_aligned"
        );
        let mut expected = scope["registration"].clone();
        expected["rotation_degrees"] = json!(0.);
        expected["direction_advisory"]["state"] = json!("nominal_direction_aligned");
        expected["direction_advisory"]["nominal_direction_angle_difference_degrees"] = json!(0.);
        assert_eq!(corrected, expected);
        let mut unknown = scope;
        unknown["registration"]["direction_advisory"]["state"] = json!("unknown");
        assert!(revise(&unknown, choice(0.)).is_none());
    }
}
