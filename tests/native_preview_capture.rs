use std::path::PathBuf;
use tomoai_core::{
    native_preview_capture::{capture_local_preview, NativePreviewSpec},
    types::ErrorCode,
};
#[test]
fn selected_native_view_matches_renderer_pixel_budget() {
    let full = NativePreviewSpec::new("right", 1024, 4096).unwrap();
    assert_eq!(full.view(), "right");
    assert_eq!(full.dimensions(), (1024, 4096));
    assert!(NativePreviewSpec::new("right", 1025, 4096).is_err());
    assert_eq!(NativePreviewSpec::default().dimensions(), (1200, 600));
}
#[test]
fn local_capture_requires_explicit_permission_before_file_access() {
    let p = PathBuf::from("unavailable");
    let e = capture_local_preview(&p, &"0".repeat(64), &p, &"0".repeat(64), &p, 0, 1, false)
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::WriteNotAuthorized);
}

#[test]
#[ignore = "requires preselected native checkpoint, explicit pins and actual local renderer"]
fn actual_fresh_native_preview_binds_input_output_and_rejects_existing_dir() {
    let path = |k: &str| PathBuf::from(std::env::var_os(k).expect(k));
    let cp = path("TOMOAI_PREVIEW_CHECKPOINT");
    let exe = path("TOMOAI_PREVIEW_RENDERER");
    let out = path("TOMOAI_PREVIEW_OUT");
    let cp_pin = std::env::var("TOMOAI_PREVIEW_CHECKPOINT_SHA256").unwrap();
    let exe_pin = std::env::var("TOMOAI_PREVIEW_RENDERER_SHA256").unwrap();
    let rev = std::env::var("TOMOAI_PREVIEW_REVISION")
        .unwrap()
        .parse()
        .unwrap();
    let visible = std::env::var("TOMOAI_PREVIEW_OCCURRENCES")
        .unwrap()
        .parse()
        .unwrap();
    assert!(!out.exists());
    // Wrong pins fail before native execution or output reservation.
    assert!(capture_local_preview(
        &cp,
        &"0".repeat(64),
        &exe,
        &exe_pin,
        &out,
        rev,
        visible,
        true
    )
    .is_err());
    assert!(!out.exists());
    assert!(capture_local_preview(
        &cp,
        &cp_pin,
        &exe,
        &"0".repeat(64),
        &out,
        rev,
        visible,
        true
    )
    .is_err());
    assert!(!out.exists());
    let r = capture_local_preview(&cp, &cp_pin, &exe, &exe_pin, &out, rev, visible, true).unwrap();
    assert_eq!(r["schema"], "tomoai.native-preview/1");
    assert_eq!(r["checkpoint_sha256"], cp_pin);
    assert_eq!(r["renderer_sha256"], exe_pin);
    assert_eq!(r["actual_carrier_started"], true);
    assert_eq!(r["occurrence_count"], visible);
    assert_eq!(r["semantic_visual_match_verified"], false);
    assert_eq!(r["project_write_authorized"], false);
    let bytes = std::fs::read(out.join("complete.json")).unwrap();
    let png = std::fs::read(out.join("preview.png")).unwrap();
    let sha = |b: &[u8]| {
        use sha2::{Digest, Sha256};
        Sha256::digest(b)
            .iter()
            .map(|v| format!("{v:02x}"))
            .collect::<String>()
    };
    assert_eq!(r["png_sha256"], sha(&png));
    assert_eq!(
        r["report_sha256"],
        sha(&std::fs::read(out.join("report.json")).unwrap())
    );
    assert_eq!(sha(&std::fs::read(&cp).unwrap()), cp_pin);
    assert_eq!(
        sha(&std::fs::read(out.join("checkpoint.json")).unwrap()),
        cp_pin
    );
    assert!(capture_local_preview(&cp, &cp_pin, &exe, &exe_pin, &out, rev, visible, true).is_err());
    assert_eq!(std::fs::read(out.join("complete.json")).unwrap(), bytes);
    assert_eq!(std::fs::read(out.join("preview.png")).unwrap(), png);
}
