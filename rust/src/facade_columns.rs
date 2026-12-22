//! Bounded image-plane column sequences. Never normalize all rows or widths
//! to one repeated shape. Threshold sensitivity and original-pixel support
//! reject ambiguous splits; returned geometry remains a visual concept.
use std::collections::BTreeSet;
pub(super) fn observe_dark_column_rects(
    lum: &[u32],
    source_idx: &[u32],
    source_w: u32,
    w: usize,
    h: usize,
    rows: [usize; 2],
    columns: &[[usize; 3]],
    threshold: u32,
) -> Result<Vec<[usize; 4]>, &'static str> {
    let [y0, y1] = rows;
    if !(16..=1024).contains(&w)
        || !(16..=512).contains(&h)
        || w * h > 300_000
        || lum.len() != w * h
        || source_idx.len() != w * h
        || source_w == 0
        || y0 == 0
        || y0 >= y1
        || y1 >= h
        || columns.is_empty()
        || columns.len() > 32
        || !(20..=120).contains(&threshold)
    {
        return Err("invalid column observation bounds");
    }
    let low = threshold - 6;
    let high = threshold + 3;
    let mut all = Vec::new();
    let mut prev_right = 0;
    for &[left, c, right] in columns {
        if left < prev_right
            || right > w
            || left >= right
            || c < left
            || c >= right
            || c - left < 3
            || right - c < 4
        {
            return Err("invalid or overlapping column bands");
        }
        prev_right = right;
        let at = |x: usize, y: usize| lum[y * w + x];
        let mut raw = Vec::with_capacity(h);
        for y in 0..h {
            let mut a = [0; 7];
            a.copy_from_slice(&lum[y * w + c - 3..y * w + c + 4]);
            a.sort_unstable();
            raw.push(a[3]);
        }
        let v: Vec<u32> = (0..h)
            .map(|y| {
                let mut a = [raw[y.saturating_sub(1)], raw[y], raw[(y + 1).min(h - 1)]];
                a.sort_unstable();
                a[1]
            })
            .collect();
        let segment = |q: u32| -> Result<Vec<[usize; 2]>, &'static str> {
            if v[y0] < q || v[y1 - 1] < q {
                return Err("vertical crop cuts a dark run");
            }
            let mut a = vec![];
            let mut y = y0;
            while y < y1 {
                if v[y] >= q {
                    y += 1;
                    continue;
                }
                let t = y;
                while y < y1 && v[y] < q {
                    y += 1;
                }
                if y - t >= 3 {
                    a.push([t, y]);
                }
            }
            Ok(a)
        };
        let base = segment(threshold)?;
        if base.is_empty() || base.len() > 64 {
            return Err("missing or excessive dark segments");
        }
        for q in [low, high] {
            let probe = segment(q)?;
            if probe.len() != base.len()
                || probe
                    .iter()
                    .zip(&base)
                    .any(|(a, b)| a[0].abs_diff(b[0]) > 2 || a[1].abs_diff(b[1]) > 2)
            {
                return Err("dark segments change under bounded threshold perturbation");
            }
        }
        let mut last = y0;
        for [t, b] in base {
            if !v[last..t].iter().any(|&s| s >= high) {
                return Err("no separating bright support");
            }
            last = b;
            let m = (t + b - 1) / 2;
            let a = ((b - t - 1) / 2).min(2);
            let across = |x: usize| {
                let mut tmp = [0u32; 5];
                let n = 2 * a + 1;
                for (i, y) in (m - a..=m + a).enumerate() {
                    tmp[i] = at(x, y);
                }
                tmp[..n].sort_unstable();
                tmp[a]
            };
            if across(c) >= threshold {
                return Err("no horizontal dark support at column center");
            }
            let (mut l, mut r) = (c, c + 1);
            while l > left && across(l - 1) < threshold {
                l -= 1;
            }
            while r < right && across(r) < threshold {
                r += 1;
            }
            if r - l < 4 {
                return Err("dark segment too narrow");
            }
            let mut dark = 0usize;
            let mut native = BTreeSet::new();
            let mut native_rows = BTreeSet::new();
            for y in t..b {
                for x in l..r {
                    let j = y * w + x;
                    if lum[j] < threshold {
                        dark += 1;
                    }
                    if x >= c - 3 && x <= c + 3 && lum[j] < low {
                        native.insert(source_idx[j]);
                        native_rows.insert(source_idx[j] / source_w);
                    }
                }
            }
            if dark * 10 < (r - l) * (b - t) * 7 || native.len() < 8 || native_rows.len() < 3 {
                return Err("dark segment lacks independent source-pixel support");
            }
            all.push([l, t, r, b]);
        }
    }
    if all.len() > 512 {
        return Err("column opening budget");
    }
    Ok(all)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn varying_height_and_staggered_rows_are_kept_and_unsupported_pixels_rejected() {
        let (w, h) = (32, 40);
        let mut lum = vec![150u32; w * h];
        let src = (0..w * h).map(|i| i as u32).collect::<Vec<_>>();
        for (l, t, r, b) in [
            (3, 5, 12, 9),
            (3, 18, 12, 30),
            (19, 5, 28, 16),
            (19, 24, 28, 29),
        ] {
            for y in t..b {
                for x in l..r {
                    lum[y * w + x] = 30;
                }
            }
        }
        let c = [[0, 7, 16], [16, 23, 32]];
        assert_eq!(
            observe_dark_column_rects(&lum, &src, w as u32, w, h, [2, 38], &c, 63).unwrap(),
            vec![
                [3, 5, 12, 9],
                [3, 18, 12, 30],
                [19, 5, 28, 16],
                [19, 24, 28, 29]
            ]
        );
        assert!(
            observe_dark_column_rects(&lum, &vec![0; w * h], w as u32, w, h, [2, 38], &c, 63)
                .is_err()
        );
        assert!(observe_dark_column_rects(&lum, &src, w as u32, w, h, [6, 38], &c, 63).is_err());
        for y in 9..18 {
            for x in 3..12 {
                lum[y * w + x] = 64;
            }
        }
        assert!(observe_dark_column_rects(&lum, &src, w as u32, w, h, [2, 38], &c, 63).is_err());
    }
}
