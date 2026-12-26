use std::{net::TcpListener, path::PathBuf};
use tomoai_core::agent_provider::compatible::{
    CancelToken, CompatibleConfig, CompatibleHost, CompatibleProvider,
};

#[test]
#[ignore = "requires the same pinned local DWG/native fixture as the actual DWG Agent gate"]
fn explicit_offline_dwg_has_zero_provider_boundaries() {
    let get = |s: &str| std::env::var(s).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let config =
        CompatibleConfig::new(CompatibleProvider::Local { port }, "fixture", None, 2).unwrap();
    let mut host = CompatibleHost::new(
        config,
        PathBuf::from(get("TOMOAI_COMPAT_CURL")),
        get("TOMOAI_COMPAT_CURL_SHA"),
        true,
        CancelToken::default(),
    )
    .unwrap();
    let out = PathBuf::from(get("TOMOAI_DWG_OUTPUT")).with_extension("offline-refused");
    assert!(!out.exists());
    let r = host.run_local_dwg_agent(
        "Offline only; use this drawing without model calls.",
        &PathBuf::from(get("TOMOAI_DWG_FIXTURE")),
        &get("TOMOAI_DWG_FIXTURE_SHA"),
        Some("mm"),
        &PathBuf::from(get("TOMOAI_DWG_NATIVE")),
        &get("TOMOAI_DWG_NATIVE_SHA"),
        &out,
        true,
        true,
    );
    assert_eq!(r["provider_boundary_attempts"], 0);
    assert_eq!(r["actual_remote_model_calls"], 0);
    assert_eq!(r["outcome"]["fault"]["code"], "write_not_authorized");
    assert_eq!(
        r["outcome"]["fault"]["message"],
        "explicit offline-only goal prohibits model calls and derived DWG data disclosure"
    );
    assert!(matches!(listener.accept(),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock));
    assert!(!out.exists());
}
