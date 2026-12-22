//! Offline caller-supplied observation review, not a real model call.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tomoai_core::reference_provider::{prepare_perception, review_perception};

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn pic() -> (Vec<u8>, String) {
    let mut rgb = vec![180u8; 80 * 60 * 3];
    for y in 0..60 {
        for x in 0..80 {
            if (8..52).contains(&y)
                && (6..74).contains(&x)
                && (x % 16 >= 4 && x % 16 <= 12)
                && (y % 16 >= 4 && y % 16 <= 12)
            {
                rgb[(y * 80 + x) * 3..(y * 80 + x) * 3 + 3].fill(25);
            }
        }
    }
    let hex = rgb.iter().map(|b| format!("{b:02x}")).collect::<String>();
    (rgb, hex)
}
fn packet() -> Value {
    let (rgb, _) = pic();
    let metrics = [
        ("x", "origin_x", 0),
        ("y", "origin_y", 0),
        ("z", "origin_z", 1000),
        ("w", "plane_width", 12000),
        ("h", "plane_height", 9000),
        ("t", "wall_depth", 200),
        ("i", "glass_inset", 400),
        ("g", "glass_thickness", 25),
    ];
    let claims=metrics.iter().map(|(id,_,_)|json!({"claimId":id,"locator":"synthetic declared design assumption","status":"assumed","precisionNote":"Not survey"})).collect::<Vec<_>>();
    let img = json!({"schema":"tomoai.source-receipt/1","sourceId":"image","publisher":"Test author","title":"Synthetic facade pixels","source":{"kind":"host_local_ref","reference":"image"},"acquisition":{"kind":"bytes","acquiredUtc":"2026-12-22","mediaType":"image/png","bytes":1234,"sha256":"a".repeat(64),"retention":"available_for_local_recheck"},"rights":{"kind":"unknown"},"claims":[]});
    let facts = json!({"schema":"tomoai.source-receipt/1","sourceId":"dimensions","publisher":"Test author","title":"Synthetic declared dimensions","source":{"kind":"host_local_ref","reference":"dimensions"},"acquisition":{"kind":"citation_only","consultedDate":"2026-12-22"},"rights":{"kind":"unknown"},"claims":claims});
    json!({"schema":"tomoai.reference-perception-packet/1","prompt":"请搜寻资料，给我建成这栋建筑的精确模型","subject":"Synthetic facade","source_receipts":[img.to_string(),facts.to_string()],"facts":metrics.iter().map(|(id,k,n)|json!({"id":id,"source_id":"dimensions","claim_id":id,"kind":k,"value_mm":n})).collect::<Vec<_>>(),"images":[{"id":"a","source_id":"image","image_sha256":"a".repeat(64),"rgb_sha256":sha(&rgb),"width":80,"height":60}],"plane_slots":[{"id":"front","orientation":"negative_y","image_ids":["a"],"layout_mode":"periodic","origin_refs":["x","y","z"],"width_ref":"w","height_ref":"h","wall_depth_ref":"t","glass_inset_ref":"i","glass_thickness_ref":"g"}]})
}
fn review(p: &Value) -> Value {
    let raw = p.to_string();
    let (_, hex) = pic();
    json!({"schema":"tomoai.reference-perception-review/1","packet_json":raw,"reply_json":json!({"schema":"tomoai.reference-perception-reply/1","packet_sha256":sha(raw.as_bytes()),"status":"observations","observations":[{"image_id":"a","plane_id":"front","corners_px":[[0,0],[79,0],[79,59],[0,59]]}],"gaps":[]}).to_string(),"local_rgb_assets":[{"image_id":"a","rgb_hex":hex}]})
}
fn prep(p: &Value) -> tomoai_core::types::Result<Value> {
    prepare_perception(p.to_string().as_bytes())
}
fn run(r: &Value) -> tomoai_core::types::Result<Value> {
    review_perception(r.to_string().as_bytes())
}
fn mutate_reply(r: &mut Value, f: impl FnOnce(&mut Value)) {
    let mut v: Value = serde_json::from_str(r["reply_json"].as_str().unwrap()).unwrap();
    f(&mut v);
    r["reply_json"] = json!(v.to_string());
}
#[test]
fn proposal_uses_frozen_dimensions_and_real_pixels_not_model_commands() {
    let p = packet();
    let v = prep(&p).expect("typed recognition");
    assert_eq!(v["packet_sha256"], sha(p.to_string().as_bytes()));
    assert_eq!(v["actual_model_calls"], 0);
    assert_eq!(v["requires_explicit_host_disclosure_approval"], true);
    assert_eq!(
        v["numeric_values_are_host_declared_not_verified_source_transcriptions"],
        true
    );
    let r = review(&p);
    let v = run(&r).expect("local review");
    assert_eq!(v["status"], "reviewed_candidates");
    assert_eq!(v["facade_evidence"][0]["facade"]["width_mm"], 12000);
    assert_eq!(v["facade_evidence"][0]["facade"]["glass_inset_mm"], 400);
    assert_eq!(
        v["facade_evidence"][0]["calibration"]["basis"],
        "provider_image_plane_estimate"
    );
    assert_eq!(
        v["observation_reports"][0]["decoded_rgb_identity_verified"],
        true
    );
    assert_eq!(
        v["observation_reports"][0]["original_encoded_image_identity_verified"],
        false
    );
    assert!(
        v["observation_reports"][0]["candidate_region_count"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(
        v["caller_supplied_reply_not_authenticated_as_live_model"],
        true
    );
    assert_eq!(v["execution_authorized"], false);
    assert_eq!(run(&r).unwrap(), v);
}
#[test]
fn bad_packet_source_and_roles_reject() {
    for f in [0, 1, 2, 3, 4, 5, 6, 7] {
        let mut p = packet();
        match f {
            0 => p["facts"][0]["claim_id"] = json!("missing"),
            1 => p["plane_slots"][0]["width_ref"] = json!("x"),
            2 => p["images"][0]["image_sha256"] = json!("b".repeat(64)),
            3 => {
                let duplicate = p["images"][0].clone();
                p["images"].as_array_mut().unwrap().push(duplicate);
            }
            4 => p["facts"][0]["source_id"] = json!("unknown"),
            5 => p["facts"][0]["value_mm"] = json!(100000001),
            6 => p["plane_slots"][0]["image_ids"] = json!(["unknown"]),
            _ => p["facts"][0]["claim_id"] = json!("y"),
        }
        assert!(prep(&p).is_err(), "bad packet {f}");
    }
}
#[test]
fn stale_or_unbound_provider_reply_rejects() {
    let p = packet();
    for f in 0..8 {
        let mut r = review(&p);
        mutate_reply(&mut r, |v| match f {
            0 => v["packet_sha256"] = json!("b".repeat(64)),
            1 => v["observations"][0]["image_id"] = json!("unknown"),
            2 => v["observations"][0]["plane_id"] = json!("unknown"),
            3 => v["observations"][0]["width_mm"] = json!(9999),
            4 => v["commands"] = json!([]),
            5 => v["observations"][0]["corners_px"] = json!([[0, 0], [0, 0], [0, 0], [0, 0]]),
            6 => v["status"] = json!("unsupported"),
            _ => v["observations"][0]["corners_px"] = json!([[79, 59], [0, 59], [0, 0], [79, 0]]),
        });
        assert!(run(&r).is_err(), "bad reply {f}");
    }
    let mut r = review(&p);
    r["local_rgb_assets"][0]["rgb_hex"] = json!("0".repeat(80 * 60 * 6));
    assert!(run(&r).is_err());
}
#[test]
fn missing_evidence_is_not_an_empty_success() {
    let mut r = review(&packet());
    mutate_reply(&mut r, |v| {
        v["status"] = json!("needs_evidence");
        v["observations"] = json!([]);
        v["gaps"] = json!(["plane occluded"]);
    });
    let v = run(&r).unwrap();
    assert_eq!(v["status"], "needs_evidence");
    assert_eq!(v["facade_evidence"], json!([]));
    assert_eq!(v["gaps"], json!(["plane occluded"]));
    mutate_reply(&mut r, |v| v["gaps"] = json!([]));
    assert!(run(&r).is_err());
}

#[test]
fn direct_mode_is_a_frozen_host_choice_not_silent_fallback() {
    let mut p = packet();
    p["plane_slots"][0]["layout_mode"] = json!("direct");
    let r = review(&p);
    let v = run(&r).unwrap();
    assert_eq!(v["facade_evidence"][0]["periodic_grid"], false);
    assert!(
        v["observation_reports"][0]["candidate_region_count"]
            .as_u64()
            .unwrap()
            > 0
    );
    let mut r = review(&p);
    mutate_reply(&mut r, |v| {
        v["observations"][0]["layout_mode"] = json!("periodic")
    });
    assert!(run(&r).is_err());
}

mod host {
    use super::*;
    use tomoai_core::reference_perception_host::*;
    // A byte-identity fixture. Deliberately not a decoder or model test.
    const IMAGE: &[u8] = b"synthetic source bytes for host identity test";
    fn host_packet() -> Value {
        let mut p = packet();
        let mut s: Value = serde_json::from_str(p["source_receipts"][0].as_str().unwrap()).unwrap();
        s["acquisition"]["bytes"] = json!(IMAGE.len());
        s["acquisition"]["sha256"] = json!(sha(IMAGE));
        p["source_receipts"][0] = json!(s.to_string());
        p["images"][0]["image_sha256"] = json!(sha(IMAGE));
        p
    }
    fn budget() -> InferenceBudget {
        InferenceBudget {
            timeout_ms: 5000,
            max_reply_bytes: 4096,
            max_output_tokens: 1024,
        }
    }
    fn backend(mode: BackendMode) -> BackendIdentity {
        BackendIdentity {
            mode,
            adapter_id: "fixture".into(),
            model_id: "not-a-model".into(),
            configuration_epoch: 1,
        }
    }
    fn assets(class: DisclosureClass, bytes: &[u8]) -> Vec<HostAsset> {
        vec![HostAsset {
            image_id: "a".into(),
            encoded_bytes: bytes.to_vec(),
            disclosure_class: class,
        }]
    }
    fn prepared() -> PreparedHostPerception {
        prepare_host_perception(
            host_packet().to_string().as_bytes(),
            DisclosureClass::Private,
            assets(DisclosureClass::Private, IMAGE),
            backend(BackendMode::SimulatedFixture),
            42,
            budget(),
        )
        .unwrap()
    }
    struct Mock {
        identity: BackendIdentity,
        calls: usize,
        case: u8,
    }
    impl ReferencePerceptionTransport for Mock {
        fn identity(&self) -> BackendIdentity {
            self.identity.clone()
        }
        fn propose_once(&mut self, r: &PreparedHostPerception) -> TransportOutcome {
            self.calls += 1;
            assert_eq!(r.assets()[0].encoded_bytes.as_slice(), IMAGE);
            assert_eq!(sha(r.payload()), r.manifest().payload_sha256);
            if self.case == 1 {
                return TransportOutcome::Unknown;
            }
            if self.case == 2 {
                return TransportOutcome::Refused;
            }
            let packet = if self.case == 3 {
                "wrong"
            } else {
                r.manifest().packet_sha256.as_str()
            };
            TransportOutcome::Reply{reply_bytes:json!({"schema":"tomoai.reference-perception-reply/1","packet_sha256":packet,"status":"needs_evidence","observations":[],"gaps":["fixture"]}).to_string().into_bytes(),adapter_ref:Some("simulated-reference".into()),output_tokens:Some(if self.case==4{2000}else{25})}
        }
    }
    fn mock(case: u8) -> Mock {
        Mock {
            identity: backend(BackendMode::SimulatedFixture),
            calls: 0,
            case,
        }
    }
    #[test]
    fn fixture_call_counts_and_no_replay() {
        for (case, state) in [
            (0, HostAttemptState::ReplyReceived),
            (1, HostAttemptState::UnknownNoReplay),
            (2, HostAttemptState::Refused),
            (3, HostAttemptState::InvalidReply),
            (4, HostAttemptState::InvalidReply),
        ] {
            let mut transport = mock(case);
            let mut approval = approve_host_perception(prepared(), |p| {
                p.manifest().assets[0].sha256 == sha(IMAGE)
            })
            .unwrap();
            let r = call_host_perception(&mut approval, 42, &mut transport).unwrap();
            assert_eq!(r.receipt().state, state);
            assert_eq!(r.receipt().attempts, 1);
            assert!(
                r.receipt().simulated
                    && !r.receipt().retry_allowed
                    && !r.receipt().execution_authorized
                    && !r.receipt().authenticates_live_provider
            );
            assert_eq!(r.reply().is_some(), case == 0);
            assert!(call_host_perception(&mut approval, 42, &mut transport).is_err());
            assert_eq!(transport.calls, 1);
        }
    }
    #[test]
    fn denial_stale_epoch_and_backend_are_zero_calls() {
        assert!(approve_host_perception(prepared(), |_| false).is_err());
        let mut transport = mock(0);
        let mut a = approve_host_perception(prepared(), |_| true).unwrap();
        assert!(call_host_perception(&mut a, 43, &mut transport).is_err());
        assert!(call_host_perception(&mut a, 42, &mut transport).is_err());
        assert_eq!(transport.calls, 0);
        let mut a = approve_host_perception(prepared(), |_| true).unwrap();
        transport.identity.configuration_epoch += 1;
        assert!(call_host_perception(&mut a, 42, &mut transport).is_err());
        assert_eq!(transport.calls, 0);
    }
    #[test]
    fn privacy_and_exact_asset_verification_precede_callback() {
        let p = host_packet().to_string();
        let remote = backend(BackendMode::PublicOnlyRemote);
        assert!(prepare_host_perception(
            p.as_bytes(),
            DisclosureClass::Private,
            assets(DisclosureClass::PublicApprovedByHost, IMAGE),
            remote.clone(),
            42,
            budget()
        )
        .is_err());
        assert!(prepare_host_perception(
            p.as_bytes(),
            DisclosureClass::PublicApprovedByHost,
            assets(DisclosureClass::Private, IMAGE),
            remote,
            42,
            budget()
        )
        .is_err());
        let mut changed = IMAGE.to_vec();
        changed[0] ^= 1;
        assert!(prepare_host_perception(
            p.as_bytes(),
            DisclosureClass::Private,
            assets(DisclosureClass::Private, &changed),
            backend(BackendMode::NoEgressLocal),
            42,
            budget()
        )
        .is_err());
        let mut b = budget();
        b.max_reply_bytes = 32769;
        assert!(prepare_host_perception(
            p.as_bytes(),
            DisclosureClass::Private,
            assets(DisclosureClass::Private, IMAGE),
            backend(BackendMode::NoEgressLocal),
            42,
            b
        )
        .is_err());
    }
}

#[test]
fn local_recognition_requires_no_caller_reply_or_handmarked_corners() {
    let mut rgb = vec![215u8; 200 * 160 * 3];
    for x in 25usize..=167 {
        let y0 = if x <= 110 {
            70. - 48. * (x - 25) as f64 / 85.
        } else {
            22. + 22. * (x - 110) as f64 / 57.
        };
        for y in y0.ceil() as usize..124 {
            let facade = if x <= 110 { 100 } else { 138 };
            let window = (x % 17 >= 4 && x % 17 <= 10)
                && (y % 18 >= 5 && y % 18 <= 10)
                && y > y0 as usize + 6
                && y < 115
                && x.abs_diff(110) > 5;
            rgb[(y * 200 + x) * 3..(y * 200 + x) * 3 + 3].fill(if window { 25 } else { facade });
        }
    }
    let mut p = packet();
    p["images"][0]["width"] = json!(200);
    p["images"][0]["height"] = json!(160);
    p["images"][0]["rgb_sha256"] = json!(sha(&rgb));
    p["plane_slots"][0]["layout_mode"] = json!("direct");
    let mut end = p["plane_slots"][0].clone();
    end["id"] = json!("end");
    end["orientation"] = json!("positive_x");
    p["plane_slots"].as_array_mut().unwrap().push(end);
    let hex = rgb.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let r = json!({"schema":"tomoai.local-reference-perception/1","packet_json":p.to_string(),"image_id":"a","rgb_hex":hex,"screen_left_plane_id":"front","screen_right_plane_id":"end"});
    let v =
        tomoai_core::reference_provider::review_local_perception(r.to_string().as_bytes()).unwrap();
    assert_eq!(v["status"], "reviewed_candidates", "{v}");
    assert_eq!(v["observation_origin"], "actual_local_pixel_algorithm");
    assert_eq!(v["actual_model_calls"], 0);
    assert_eq!(v["facade_evidence"].as_array().unwrap().len(), 2);
    for v in v["observation_reports"].as_array().unwrap() {
        assert_eq!(v["local_calibration_is_estimate"], true);
        assert!(v["candidate_region_count"].as_u64().unwrap() > 0);
    }
    let mut bad = r.clone();
    bad["screen_right_plane_id"] = json!("front");
    assert!(
        tomoai_core::reference_provider::review_local_perception(bad.to_string().as_bytes())
            .is_err()
    );
    let mut bad = r;
    bad["reply_json"] = json!("forged");
    assert!(
        tomoai_core::reference_provider::review_local_perception(bad.to_string().as_bytes())
            .is_err()
    );
}
