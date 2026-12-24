//! Opt-in actual native read-only smoke. The default unit tests do not run a CAD.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires explicit independently pinned TOMO3D native executable"]
fn actual_selected_3dm_native_diagnostics_no_import_or_raw_text() {
    use sha2::{Digest, Sha256};
    use std::path::{Path, PathBuf};
    use tomoai_core::construction_knowledge::catalog::{
        native_diagnostics::{LocalNativeHost, SelectedModelInspection},
        LocalCatalog, PinnedBatch,
    };
    let digest = |b: &[u8]| {
        Sha256::digest(b)
            .iter()
            .map(|v| format!("{v:02x}"))
            .collect::<String>()
    };
    let exe = PathBuf::from(
        std::env::var_os("TOMOAI_NATIVE_INSPECTION_EXE").expect("explicit native executable"),
    );
    let pin = std::env::var("TOMOAI_NATIVE_INSPECTION_PIN").expect("explicit native pin");
    let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
        "tomoai-selected-native-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            if self.0.is_absolute() {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }
    std::fs::create_dir(&root).unwrap();
    let _cleanup = Cleanup(root.clone());
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("knowledge/cards");
    // Two real source files: a partial view success and a precisely unsupported
    // geometry owner class, not fabricated native output.
    for (i, (book, id, expect_view)) in [
        ("DETAIL/2022-06", "detail-2022-06-wood-screen", true),
        (
            "Fundamentals of Building Construction",
            "fbc5-veneer-cavity",
            false,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let dir = base.join(book);
        let cards = std::fs::read(dir.join("cards-01.jsonl")).unwrap();
        let ch = digest(&cards);
        let catalog = LocalCatalog::from_pinned_batches(&[PinnedBatch {
            bytes: &cards,
            sha256: &ch,
        }])
        .unwrap();
        let m = std::fs::read(dir.join("models/manifest.json")).unwrap();
        let mh = digest(&m);
        let a_path = dir.join("models").join(format!("{id}.3dm"));
        let asset = std::fs::read(&a_path).unwrap();
        let ah = digest(&asset);
        let scratch = root.join(format!("selected-{i}"));
        let inspect = || {
            SelectedModelInspection::bind(
                &catalog,
                id,
                PinnedBatch {
                    bytes: &m,
                    sha256: &mh,
                },
                PinnedBatch {
                    bytes: &asset,
                    sha256: &ah,
                },
            )
            .unwrap()
        };
        let wrong = "0".repeat(64);
        assert!(inspect()
            .inspect(LocalNativeHost {
                executable: &exe,
                executable_sha256: &wrong,
                new_private_scratch: &scratch
            })
            .is_err());
        assert!(!scratch.exists());
        let r = inspect()
            .inspect(LocalNativeHost {
                executable: &exe,
                executable_sha256: &pin,
                new_private_scratch: &scratch,
            })
            .unwrap();
        assert_eq!(r["state"], "local_read_only_diagnostics_completed");
        assert_eq!(r["native_import_attempted"], false);
        assert_eq!(
            r["declared_mm_observation_state"],
            "both_native_unit_observations_match_declared_mm"
        );
        assert_eq!(r["native_editable_model_verified"], false);
        assert_eq!(r["model_egress_authorized"], false);
        assert_eq!(
            r["inspections"][0]["state"],
            "read_only_inspection_observed"
        );
        assert_eq!(
            r["inspections"][1]["state"],
            "read_only_inspection_observed"
        );
        assert!(
            r["inspections"][1]["observations"]["coverage_record_counts"]["unrepresented"]
                .as_u64()
                .unwrap()
                > 0
        );
        if expect_view {
            assert_eq!(
                r["inspections"][2]["state"],
                "read_only_inspection_observed"
            );
            assert!(
                r["inspections"][2]["observations"]["observed_owner_count"]
                    .as_u64()
                    .unwrap()
                    > 0
            );
        } else {
            assert_eq!(r["inspections"][2]["state"], "native_refused");
            assert_eq!(
                r["inspections"][2]["diagnostic_class"],
                "unsupported_standard_user_string_geometry_owner_class"
            );
        }
        assert_eq!(std::fs::read(a_path).unwrap(), asset);
        assert!(inspect()
            .inspect(LocalNativeHost {
                executable: &exe,
                executable_sha256: &pin,
                new_private_scratch: &scratch
            })
            .is_err());
    }
}
