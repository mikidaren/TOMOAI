//! Independent generated pixel scenes, never the private reference image.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tomoai_core::local_facade_planes::estimate_planes;
fn image(w: usize, h: usize, l: usize, m: usize, r: usize, top: [f64; 3], bot: usize) -> Vec<u8> {
    let mut rgb = vec![215; w * h * 3];
    for x in l..=r {
        let (a, b, t) = if x <= m {
            (top[0], top[1], (x - l) as f64 / (m - l) as f64)
        } else {
            (top[1], top[2], (x - m) as f64 / (r - m) as f64)
        };
        let y0 = (a + t * (b - a)).ceil() as usize;
        for y in y0..bot {
            let v = if x <= m { 55 } else { 115 };
            rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].fill(v);
        }
    }
    rgb
}
fn request(w: usize, h: usize, rgb: &[u8]) -> Value {
    let sha = Sha256::digest(rgb)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let hex = rgb.iter().map(|b| format!("{b:02x}")).collect::<String>();
    json!({"schema":"tomoai.local-facade-plane-image/1","width":w,"height":h,"rgb_sha256":sha,"rgb_hex":hex})
}
fn corners(v: &Value) -> Vec<[f64; 2]> {
    v["planes"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|p| {
            p["corners_px"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| [c[0].as_f64().unwrap(), c[1].as_f64().unwrap()])
        })
        .collect()
}
#[test]
fn estimates_two_unseen_pixel_planes_and_shared_corner() {
    for (l, m, r, t, b) in [
        (25, 110, 167, [70., 22., 44.], 124),
        (30, 92, 174, [65., 27., 58.], 130),
    ] {
        let img = image(200, 160, l, m, r, t, b);
        let input = request(200, 160, &img);
        let v = estimate_planes(input.to_string().as_bytes()).unwrap();
        assert_eq!(v["state"], "candidate_only", "{v}");
        let c = corners(&v);
        assert_eq!(c[1], c[4]);
        assert_eq!(c[2], c[7]);
        let expected = [
            [l as f64, t[0]],
            [m as f64, t[1]],
            [m as f64, b as f64],
            [l as f64, b as f64],
            [m as f64, t[1]],
            [r as f64, t[2]],
            [r as f64, b as f64],
            [m as f64, b as f64],
        ];
        for (a, e) in c.iter().zip(expected) {
            assert!(
                (a[0] - e[0]).abs() <= 4. && (a[1] - e[1]).abs() <= 4.,
                "{a:?} vs {e:?}"
            );
        }
        assert_eq!(v["scale_or_identity_verified"], false);
        assert_eq!(v["execution_authorized"], false);
        assert_eq!(estimate_planes(input.to_string().as_bytes()).unwrap(), v);
    }
}
#[test]
fn no_foreground_single_face_dark_or_wrong_hash_never_build() {
    for rgb in [
        vec![215; 200 * 160 * 3],
        vec![25; 200 * 160 * 3],
        image(200, 160, 25, 110, 167, [44., 44., 44.], 124),
    ] {
        let p = request(200, 160, &rgb);
        let v = estimate_planes(p.to_string().as_bytes()).unwrap();
        assert_eq!(v["state"], "needs_evidence", "{v}");
    }
    let mut p = request(200, 160, &vec![215; 200 * 160 * 3]);
    p["rgb_sha256"] = json!("a".repeat(64));
    assert!(estimate_planes(p.to_string().as_bytes()).is_err());
}
