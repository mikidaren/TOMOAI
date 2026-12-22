use super::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Condvar,
};

fn fixture(job: impl Fn(&str, &str) -> Value + Send + Sync + 'static) -> Arc<State> {
    Arc::new(State {
        job: Arc::new(move |id, prompt, _| job(id, prompt)),
        seats: Mutex::new(
            (0..3)
                .map(|i| Seat {
                    cap: format!("{i:064x}"),
                    id: format!("{i:032x}"),
                    phase: Phase::Idle,
                })
                .collect(),
        ),
    })
}

fn exchange(state: &Arc<State>, send: impl FnOnce(&str) -> String) -> String {
    let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let h = l.local_addr().unwrap().to_string();
    let mut client = TcpStream::connect(&h).unwrap();
    let raw = send(&h);
    client.write_all(raw.as_bytes()).unwrap();
    let (server, _) = l.accept().unwrap();
    route(server, &h, state);
    let mut out = String::new();
    client.read_to_string(&mut out).unwrap();
    out
}
fn call(
    state: &Arc<State>,
    method: &str,
    path: &str,
    seat: usize,
    body: &str,
    valid_origin: bool,
) -> String {
    exchange(state, |h| {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: {h}\r\nOrigin: {}\r\nAuthorization: Bearer {seat:064x}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            if valid_origin {
                format!("http://{h}")
            } else {
                "https://example.invalid".to_owned()
            },
            body.len()
        )
    })
}
fn code(r: &str, n: u16) {
    assert!(r.starts_with(&format!("HTTP/1.1 {n} ")), "{r}");
}
fn wait_for(state: &State, i: usize, name: &str) {
    let until = Instant::now() + Duration::from_secs(2);
    while state.snapshot(i)["state"] != name {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn three_real_http_seats_mock_backend_once_and_cancel_late() {
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let calls = Arc::new(AtomicUsize::new(0));
    let (g, c) = (Arc::clone(&gate), Arc::clone(&calls));
    let state = fixture(move |_, prompt| {
        c.fetch_add(1, Ordering::SeqCst);
        let (l, cv) = &*g;
        drop(cv.wait_while(l.lock().unwrap(), |v| !*v).unwrap());
        json!({"mock_result":prompt})
    });
    let p = "/v1/runs";
    let b = |i| {
        json!({"prompt":format!("独立测试 {i}"),"public_text":true,"isolated_draft":true})
            .to_string()
    };
    for i in 0..3 {
        code(&call(&state, "POST", p, i, &b(i), true), 202);
    }
    code(&call(&state, "POST", p, 0, &b(0), true), 409);
    code(&call(&state, "POST", p, 3, &b(3), true), 404);
    let id0 = format!("{p}/{:032x}", 0);
    code(&call(&state, "GET", &id0, 1, "", true), 404);
    code(
        &call(&state, "POST", &format!("{id0}/cancel"), 1, "{}", true),
        404,
    );
    let until = Instant::now() + Duration::from_secs(2);
    while calls.load(Ordering::SeqCst) != 3 {
        assert!(Instant::now() < until);
        std::thread::yield_now();
    }
    code(
        &call(&state, "POST", &format!("{id0}/cancel"), 0, "{}", true),
        202,
    );
    assert_eq!(state.snapshot(0)["state"], "cancel_requested");
    let (l, cv) = &*gate;
    *l.lock().unwrap() = true;
    cv.notify_all();
    wait_for(&state, 0, "cancelled");
    assert!(state.snapshot(0)["result"].is_null());
    for i in 1..3 {
        wait_for(&state, i, "finished");
        assert_eq!(
            state.snapshot(i)["result"]["mock_result"],
            format!("独立测试 {i}")
        );
    }
    code(
        &call(
            &state,
            "POST",
            &format!("{p}/{:032x}/cancel", 1),
            1,
            "{}",
            true,
        ),
        409,
    );
}

#[test]
fn bad_origin_permissions_and_duplicate_input_do_not_invoke_backend() {
    let calls = Arc::new(AtomicUsize::new(0));
    let c = Arc::clone(&calls);
    let state = fixture(move |_, _| {
        c.fetch_add(1, Ordering::SeqCst);
        json!(null)
    });
    for body in [
        r#"{"prompt":"x","prompt":"y","public_text":true,"isolated_draft":true}"#,
        r#"{"prompt":"x","public_text":false,"isolated_draft":true}"#,
        r#"{"prompt":"x","public_text":true,"isolated_draft":true,"model":"fake"}"#,
    ] {
        code(&call(&state, "POST", "/v1/runs", 0, body, true), 400);
    }
    code(&call(&state, "POST", "/v1/runs", 0, "{}", false), 403);
    let page = call(&state, "GET", "/", 3, "", true);
    code(&page, 200);
    assert!(page.contains("Content-Security-Policy:"));
    assert!(page.contains("TOMOAI"));
    assert!(!page.contains(&format!("{:064x}", 0)));
    let header = exchange(&state, |h| {
        format!("GET / HTTP/1.1\r\nHost: {h}\r\nHost: forged\r\n\r\n")
    });
    code(&header, 400);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn fallback_models_and_unverified_geometry_never_count_as_native() {
    let mut v = json!({"provider_configured":true,"actual_geometry_generated":true,
        "provider_carrier_receipts":[{"model":"another","state":"valid_response_carrier_receipt"}],
        "native_draft":{"state":"native_wall_blueprint_verified","checkpoint_sha256":"a".repeat(64),
            "actual_geometry_generated":true}});
    assert_eq!(public_result(&v)["status"], "no_verified_draft");
    v["provider_carrier_receipts"][0]["model"] = json!(MODEL);
    assert_eq!(public_result(&v)["status"], "isolated_native_draft");
    v["native_draft"]["checkpoint_sha256"] = json!("../secret");
    assert_eq!(public_result(&v)["status"], "no_verified_draft");
}

#[test]
fn terminal_reason_distinguishes_bounded_stops_and_never_replays_unknown_outcome() {
    let mut v = json!({"provider_configured":true,"actual_geometry_generated":true,
        "provider_carrier_receipts":[{"model":MODEL,"state":"valid_response_carrier_receipt"}],
        "native_draft":{"state":"native_wall_blueprint_verified","checkpoint_sha256":"a".repeat(64),
            "actual_geometry_generated":true}});
    assert_eq!(
        public_result(&v)["terminal_reason"],
        "verified_native_pending_checkpoint_check"
    );
    v["provider_carrier_receipts"]
        .as_array_mut()
        .unwrap()
        .push(Value::Null);
    for (reported, expected) in [
        ("local_deadline", "local_deadline_no_replay"),
        ("local_output_cap", "local_output_cap_no_replay"),
        (
            "carrier_exited_without_terminal_event",
            "carrier_exit_no_replay",
        ),
        (
            "unexpected-private-string",
            "provider_outcome_unknown_no_replay",
        ),
    ] {
        v["provider_carrier_receipts"][1] = json!({"model":MODEL,"state":"unknown_no_replay",
            "diagnostic":{"local_failure":reported,"raw":"do-not-expose-fixture"},"elapsed_ms":0});
        let out = public_result(&v);
        assert_eq!(out["status"], "no_verified_draft");
        assert_eq!(out["terminal_reason"], expected);
        assert!(out["checkpoint_sha256"].is_null());
        assert_eq!(out["project_write_authorized"], false);
        assert!(!out.to_string().contains("do-not-expose-fixture"));
    }
    v["provider_carrier_receipts"][1] =
        json!({"model":MODEL,"state":"invalid_or_unknown_no_replay","elapsed_ms":123456789});
    assert_eq!(
        public_result(&v)["terminal_reason"],
        "provider_outcome_unknown_no_replay"
    );
    v["provider_carrier_receipts"] = json!([]);
    v["native_draft"] = Value::Null;
    v["actual_geometry_generated"] = json!(false);
    v["outcome"] = json!({"state":"budget_exhausted"});
    assert_eq!(
        public_result(&v)["terminal_reason"],
        "local_run_budget_exhausted"
    );
    v["outcome"] = json!({"state":"stopped","reason":"need_evidence"});
    assert_eq!(public_result(&v)["terminal_reason"], "need_evidence");
    v["outcome"] = json!({"state":"stopped","fault":{"code":"limit_exceeded"}});
    assert_eq!(public_result(&v)["terminal_reason"], "no_verified_draft");
}

#[test]
fn assumption_preview_consent_is_optional_strict_and_separate() {
    let old = br#"{"prompt":"x","public_text":true,"isolated_draft":true}"#;
    let new =
        br#"{"prompt":"x","public_text":true,"isolated_draft":true,"assumption_preview":true}"#;
    assert!(!start_dto(old).unwrap().assumption_preview);
    assert!(start_dto(new).unwrap().assumption_preview);
    assert!(start_dto(
        br#"{"prompt":"x","public_text":true,"isolated_draft":true,"assumption_preview":"true"}"#
    )
    .is_none());
    assert!(start_dto(
        br#"{"prompt":"x","public_text":true,"isolated_draft":false,"assumption_preview":true}"#
    )
    .is_none());
}

#[test]
fn summary_does_not_claim_preview_without_native_binding_to_same_prompt() {
    let mut v = json!({"provider_configured":true,"actual_geometry_generated":true,
        "provider_carrier_receipts":[{"model":MODEL,"state":"valid_response_carrier_receipt"}],
        "draft_scope":"isolated_assumption_preview","native_draft":{
            "state":"native_seed_verified","geometry":{"checkpoint_sha256":"a".repeat(64)},
            "actual_geometry_generated":true, "draft_scope":"isolated_assumption_preview"}});
    assert_eq!(public_result(&v)["status"], "no_verified_draft");
    v["native_draft"]["binding"] = json!({"original_prompt_sha256":"b".repeat(64),"source_evidence":{
        "state":"isolated_assumption_preview","original_prompt_sha256":"b".repeat(64),
        "named_reconstruction_completed":false,"identity_verified":false,"measurement_verified":false,
        "source_material_used":false,"asset_egress_authorized":false,"project_write_authorized":false}});
    let out = public_result(&v);
    assert_eq!(
        out["terminal_reason"],
        "verified_native_pending_checkpoint_check"
    );
    assert_eq!(out["draft_scope"], "isolated_assumption_preview");
    assert_eq!(out["named_reconstruction_completed"], false);
    v["native_draft"]["binding"]["original_prompt_sha256"] = json!("c".repeat(64));
    assert_eq!(public_result(&v)["status"], "no_verified_draft");
}
