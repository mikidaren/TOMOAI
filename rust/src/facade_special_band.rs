//! Explicit image-estimated exceptional facade band, independent of regular
//! residence bay schedule. Validate each dark core against unique original
//! pixels; preserve a visible bright separator and model opaque complement.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Band {
    pub policy: String,
    pub envelope: [usize; 4],
    pub openings: Vec<[usize; 4]>,
    pub dark_luma_max: u32,
}
pub(super) fn intersection(a: [usize; 4], b: [usize; 4]) -> Option<[usize; 4]> {
    let v = [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ];
    (v[0] < v[2] && v[1] < v[3]).then_some(v)
}
pub(super) fn difference(a: [usize; 4], b: [usize; 4]) -> Vec<[usize; 4]> {
    let Some(i) = intersection(a, b) else {
        return vec![a];
    };
    [
        [a[0], a[1], a[2], i[1]],
        [a[0], i[3], a[2], a[3]],
        [a[0], i[1], i[0], i[3]],
        [i[2], i[1], a[2], i[3]],
    ]
    .into_iter()
    .filter(|r| r[0] < r[2] && r[1] < r[3])
    .collect()
}
fn stats(r: [usize; 4], lum: &[u32], source: &[u32], w: usize, threshold: u32) -> (usize, usize) {
    let mut v = BTreeMap::new();
    for y in r[1]..r[3] {
        for x in r[0]..r[2] {
            let i = y * w + x;
            v.insert(source[i], lum[i]);
        }
    }
    (v.len(), v.values().filter(|&&l| l < threshold).count())
}
pub(super) fn validate(
    b: &Band,
    lum: &[u32],
    src: &[u32],
    w: usize,
    h: usize,
) -> Result<Value, &'static str> {
    let e = b.envelope;
    let contained = |r: [usize; 4]| {
        r[0] < r[2] && r[1] < r[3] && r[0] >= e[0] && r[1] >= e[1] && r[2] <= e[2] && r[3] <= e[3]
    };
    if b.policy != "observed_exceptional_horizontal_strip_concept"
        || e[0] >= e[2]
        || e[1] >= e[3]
        || e[2] > w
        || e[3] > h
        || e[2] - e[0] < 12
        || e[3] - e[1] < 8
        || !(30..=100).contains(&b.dark_luma_max)
        || b.openings.len() != 2
        || lum.len() != w * h
        || src.len() != w * h
    {
        return Err("invalid exceptional band bounds");
    }
    let a = b.openings[0];
    let c = b.openings[1];
    if !contained(a)
        || !contained(c)
        || a[0] != e[0]
        || a[2] != e[2]
        || c[0] != e[0]
        || c[2] != e[2]
        || a[1] != e[1]
        || c[3] != e[3]
        || a[3] >= c[1]
        || a[3] - a[1] < 3
        || c[3] - c[1] < 3
    {
        return Err("two ordered separated horizontal strip openings required");
    }
    let mut rows = vec![];
    for r in [a, c] {
        let (n, d) = stats(r, lum, src, w, b.dark_luma_max);
        if n < 32 || d * 100 < n * 80 {
            return Err("exceptional strip lacks independent dark pixels");
        }
        rows.push(json!({"rect":r,"original_pixels":n,"dark_pixels":d}));
    }
    let sep = [e[0], a[3], e[2], c[1]];
    let (n, d) = stats(sep, lum, src, w, b.dark_luma_max);
    if n < 16 || d * 100 > n * 60 {
        return Err("exceptional strip separator lacks brighter support");
    }
    Ok(
        json!({"policy":b.policy,"envelope":e,"opening_evidence":rows,"separator":{"rect":sep,"original_pixels":n,"dark_pixels":d},"not_verified_use_or_metric_depth":true}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_uniform_dark_slot_and_preserves_rectangular_difference() {
        let (w, h) = (32, 24);
        let mut l = vec![140u32; w * h];
        let src = (0..w * h).map(|i| i as u32).collect::<Vec<_>>();
        let b = Band {
            policy: "observed_exceptional_horizontal_strip_concept".into(),
            envelope: [4, 5, 28, 19],
            openings: vec![[4, 5, 28, 11], [4, 14, 28, 19]],
            dark_luma_max: 65,
        };
        for a in &b.openings {
            for y in a[1]..a[3] {
                for x in a[0]..a[2] {
                    l[y * w + x] = 25;
                }
            }
        }
        assert!(validate(&b, &l, &src, w, h).is_ok());
        for y in 11..14 {
            for x in 4..28 {
                l[y * w + x] = 25;
            }
        }
        assert!(validate(&b, &l, &src, w, h).is_err());
        let r = [0, 0, 10, 10];
        let parts = difference(r, [3, 3, 7, 7]);
        assert_eq!(
            parts
                .iter()
                .map(|a| (a[2] - a[0]) * (a[3] - a[1]))
                .sum::<usize>(),
            84
        );
    }
}
