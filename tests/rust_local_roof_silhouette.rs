use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tomoai_core::local_roof_silhouette::review_roof_silhouette;
fn request(protrusions: bool, mirror: bool) -> Value {
    let (w, h) = (320usize, 240usize);
    let mut rgb = vec![215u8; w * h * 3];
    for x in 30..=290usize {
        let y0 = if x <= 220 {
            100. - 70. * (x - 30) as f64 / 190.
        } else {
            30. + 28. * (x - 220) as f64 / 70.
        };
        let bump = if protrusions && (70..=90).contains(&x) {
            15.
        } else if protrusions && (160..=180).contains(&x) {
            25.
        } else if protrusions && x == 170 {
            35.
        } else {
            0.
        };
        for y in (y0 - bump).ceil() as usize..195 {
            let xx = if mirror { w - 1 - x } else { x };
            let color = if x <= 220 { 90 } else { 135 };
            rgb[(y * w + xx) * 3..(y * w + xx) * 3 + 3].fill(color);
        }
    }
    let hex = rgb.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let hash = Sha256::digest(&rgb)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    json!({"schema":"tomoai.local-roof-silhouette-image/1","width":w,"height":h,"rgb_sha256":hash,"rgb_hex":hex})
}
#[test]
fn independent_two_group_silhouette_not_certified_3d() {
    for mirror in [false, true] {
        let p = request(true, mirror);
        let r = review_roof_silhouette(p.to_string().as_bytes()).unwrap();
        if mirror && r["state"] == "needs_evidence" {
            assert_eq!(r["reason"], "roof silhouette spans unstable");
            assert!(r.get("observations").is_none());
            assert_eq!(r["execution_authorized"], false);
            continue;
        }
        assert_eq!(r["state"], "visible_reference_candidates", "{r}");
        let a = r["observations"].as_array().unwrap();
        assert_eq!(a.len(), 2, "{r}");
        for o in a {
            assert_eq!(
                o["side"],
                if mirror {
                    "screen_right"
                } else {
                    "screen_left"
                }
            );
            assert_eq!(o["depth"], "unknown");
            assert_eq!(o["physical_height_verified"], false);
            let q = &o["projected_facade_u_interval"];
            assert!(q[1].as_f64().unwrap() > q[0].as_f64().unwrap());
        }
        assert_eq!(r["hidden_roof_complete"], false);
        assert_eq!(review_roof_silhouette(p.to_string().as_bytes()).unwrap(), r);
    }
}
#[test]
fn no_protrusion_or_invalid_hash_does_not_invent_roof() {
    let p = request(false, false);
    let r = review_roof_silhouette(p.to_string().as_bytes()).unwrap();
    assert_eq!(r["state"], "needs_evidence", "{r}");
    let mut bad = p;
    bad["rgb_sha256"] = json!("a".repeat(64));
    assert!(review_roof_silhouette(bad.to_string().as_bytes()).is_err());
}
#[test]
fn separate_reference_roof_variant_preserves_baseline_nonroof() {
    let image = request(true, false);
    let mut plane_image = image.clone();
    plane_image["schema"] = json!("tomoai.local-facade-plane-image/1");
    let p = tomoai_core::local_facade_planes::estimate_planes(plane_image.to_string().as_bytes())
        .unwrap();
    assert_eq!(p["state"], "candidate_only");
    let facades=(0..2).map(|i|json!({"schema":"tomoai.facade-observation/1","source_image_sha256":"a".repeat(64),"rgb_sha256":image["rgb_sha256"],"width":image["width"],"height":image["height"],"rgb_hex":image["rgb_hex"],"calibration":{"corners_px":p["planes"][i]["corners_px"],"rectified_width":300,"rectified_height":200,"basis":"local_image_plane_estimate"},"facade":{"orientation":if i==0{"negative_y"}else{"positive_x"},"origin_mm":if i==0{[0,0,2250]}else{[20000,400,2250]},"width_mm":if i==0{20000}else{9600},"height_mm":12000,"wall_depth_mm":200,"glass_inset_mm":300,"glass_thickness_mm":50},"dark_luma_max":75,"min_region_pixels":12,"periodic_grid":false})).collect::<Vec<_>>();
    let frame = json!({"origin_mm":[0,0,0],"length_mm":20000,"depth_mm":10000,"platform_z_mm":2000,"platform_thickness_mm":250,"roof_z_mm":15000,"roof_thickness_mm":250,"slab_elevations_mm":[5000,8000,11000],"slab_thickness_mm":200,"parapet_height_mm":500,"parapet_thickness_mm":100,"supports":{"first_origin_mm":[0,0,0],"count_x":2,"count_y":2,"pitch_x_mm":10000,"pitch_y_mm":5000,"top_width_mm":600,"bottom_width_mm":400,"depth_mm":600,"height_mm":2000},"claims":[{"id":"declared","basis":"explicit_concept_assumption","reference":"fixture","statement":"Explicit synthetic geometry."}],"claim_refs":["declared"]});
    let mut z = vec![10000; 48];
    for i in [10, 11, 18, 19] {
        z[i] = 13000;
    }
    let grid = json!({"schema":"tomoai.roof-grid/1","source":{"source_sha256":"a".repeat(64),"ground_sha256":"b".repeat(64),"footprint_sha256":"c".repeat(64),"source_label":"supplied test raster","vertical_datum":"test datum","transform_label":"sample grid","origin_lambert93_m":[0.,0.],"local_x_direction":[1.,0.],"local_y_direction":[0.,1.]},"width":8,"height":6,"cell_mm":500,"surface_mm":z,"min_patch_cells":4,"threshold_above_median_mm":1500,"band_mm":2000});
    let base = json!({"schema":"tomoai.reference-session/1","prompt":"用公开资料重建参考建筑","evidence":{"subject":"Synthetic photo roof","frame":frame,"facades":facades,"roof_grid":grid,"roof_alignment":{"translation_mm":[2000,2000,15250],"basis":"explicit_conceptual_translation"}}});
    let bj = base.to_string();
    let hash = Sha256::digest(bj.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let mut req = json!({"schema":"tomoai.reference-roof-visual-variant/1","base_session_json":bj,"base_session_sha256":hash,"roof_image":image,"assumed_depth_mm":2000,"assumed_setback_mm":1000,"variant_policy":"separate_reference_photo_concept_keep_sampled_source"});
    let v = tomoai_core::reference_roof_variant::prepare_roof_variant(req.to_string().as_bytes())
        .unwrap();
    assert_eq!(v["state"], "separate_visual_roof_concept");
    assert_eq!(
        v["component_count"].as_u64().unwrap(),
        v["unchanged_non_roof_components"].as_u64().unwrap() + 2
    );
    assert_eq!(v["sampled_source_not_deleted_or_modified"], true);
    let next: Value = serde_json::from_str(v["effective_session_json"].as_str().unwrap()).unwrap();
    assert!(next["evidence"].get("roof_grid").is_none());
    assert!(base["evidence"].get("roof_grid").is_some());
    assert_eq!(next["evidence"]["frame"], base["evidence"]["frame"]);
    assert_eq!(next["evidence"]["facades"], base["evidence"]["facades"]);
    let mut mixed = next;
    mixed["evidence"]["roof_grid"] = base["evidence"]["roof_grid"].clone();
    assert!(
        tomoai_core::reference_session::plan_reference_session(mixed.to_string().as_bytes())
            .is_err()
    );
    req["assumed_depth_mm"] = json!(100000);
    assert!(
        tomoai_core::reference_roof_variant::prepare_roof_variant(req.to_string().as_bytes())
            .is_err()
    );
}
