use super::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Condvar,
};

fn fixture(job: impl Fn(&str, &str) -> Value + Send + Sync + 'static) -> Arc<State> {
    Arc::new(State {
        job: Arc::new(job),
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
