//! Reconcile source-reported dimensions and original-pixel facade rhythm.
//! The photo plane and full-length anchors remain host estimates. A source
//! candidate does not create a physical grid, associate a bay, or authorize CAD.
use crate::{
    evidence_reference_concept::{pair, unique},
    facade_observation::homography,
    public_source_acquisition::{bounded_file, prepare_acquired_ledger, MAX_JPEG},
    reference_image_roi::decoded_jpeg,
    reference_loggia_family::review_pairs,
    request::strict_json_bounded,
    source_receipt::{parse_source_receipt, verify_supplied_bytes, AcquisitionReceipt},
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;
pub const MAX_INPUT: usize = 256 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    expected_image_sha256: String,
    artifact_ledger: Value,
    envelope_source_id: String,
    station_source_id: String,
    glazing_source_id: String,
    visible_plane_corners_px: [[f64; 2]; 4],
    rectified_size: [usize; 2],
    residential_bands: Vec<[usize; 2]>,
    full_extent_anchors_px: [[f64; 2]; 2],
    lag_range: [usize; 2],
}
fn map(m: &[f64; 8], u: f64, v: f64) -> Option<[f64; 2]> {
    let z = 1. + m[6] * u + m[7] * v;
    let p = [
        (m[0] * u + m[1] * v + m[2]) / z,
        (m[3] * u + m[4] * v + m[5]) / z,
    ];
    (z > 1e-6 && p.iter().all(|n| n.is_finite())).then_some(p)
}
fn inverse(m: &[f64; 8], p: [f64; 2]) -> Option<[f64; 2]> {
    let [x, y] = p;
    let (a, b, c, d) = (
        m[0] - x * m[6],
        m[1] - x * m[7],
        m[3] - y * m[6],
        m[4] - y * m[7],
    );
    let det = a * d - b * c;
    if det.abs() < 1e-6 {
        return None;
    }
    let (e, f) = (x - m[2], y - m[5]);
    let v = [(e * d - b * f) / det, (a * f - c * e) / det];
    v.iter().all(|n| n.is_finite()).then_some(v)
}
fn luma(rgb: &[u8], w: usize, h: usize, p: [f64; 2]) -> Option<f64> {
    let [x, y] = p;
    if x < 0. || y < 0. || x >= (w - 1) as f64 || y >= (h - 1) as f64 {
        return None;
    }
    let (i, j) = (x.floor() as usize, y.floor() as usize);
    let (u, v) = (x - i as f64, y - j as f64);
    let l = |a, b| {
        let off = (b * w + a) * 3;
        0.2126 * f64::from(rgb[off])
            + 0.7152 * f64::from(rgb[off + 1])
            + 0.0722 * f64::from(rgb[off + 2])
    };
    Some(
        (1. - v) * ((1. - u) * l(i, j) + u * l(i + 1, j))
            + v * ((1. - u) * l(i, j + 1) + u * l(i + 1, j + 1)),
    )
}
fn smooth(p: &[f64]) -> Vec<f64> {
    let weights = (-5i32..=5)
        .map(|j| (-(j * j) as f64 / (2. * 1.25 * 1.25)).exp())
        .collect::<Vec<_>>();
    let den: f64 = weights.iter().sum();
    let n = p.len() as isize;
    (0..p.len())
        .map(|i| {
            weights
                .iter()
                .enumerate()
                .map(|(j, w)| {
                    let mut k = i as isize + j as isize - 5;
                    if k < 0 {
                        k = -k - 1;
                    } else if k >= n {
                        k = 2 * n - k - 1;
                    }
                    w * p[k as usize]
                })
                .sum::<f64>()
                / den
        })
        .collect()
}
fn corr(p: &[f64], lag: usize) -> Option<f64> {
    let (a, b) = (&p[lag..], &p[..p.len() - lag]);
    let n = a.len() as f64;
    let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
    let (c, x, y) = a.iter().zip(b).fold((0., 0., 0.), |(c, x, y), (&a, &b)| {
        let (d, e) = (a - ma, b - mb);
        (c + d * e, x + d * d, y + e * e)
    });
    (x * y > 1e-12).then(|| c / (x * y).sqrt())
}
fn peak(p: &[f64], range: [usize; 2]) -> Option<(usize, f64, Vec<(usize, f64)>)> {
    let [lo, hi] = range;
    let candidates = (lo..=hi)
        .filter_map(|lag| corr(p, lag).map(|c| (lag, c)))
        .collect::<Vec<_>>();
    let mut local = candidates
        .iter()
        .enumerate()
        .filter(|(i, v)| {
            *i > 0
                && i + 1 < candidates.len()
                && v.1 >= candidates[i - 1].1
                && v.1 >= candidates[i + 1].1
        })
        .map(|(_, v)| *v)
        .collect::<Vec<_>>();
    local.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let best = *local.first()?;
    // Select shorter harmonic only when strength is near-best, not a
    // nonharmonic alternative or merely a black-white contrast peak.
    let mut base = best;
    for candidate in &local {
        if candidate.0 >= best.0 || best.1 - candidate.1 > 0.05 {
            continue;
        }
        if (2..=3).any(|k| (candidate.0 * k).abs_diff(best.0) <= 2) && candidate.0 < base.0 {
            base = *candidate;
        }
    }
    Some((base.0, base.1, local))
}
fn period(
    rgb: &[u8],
    dim: [usize; 2],
    m: &[f64; 8],
    size: [usize; 2],
    bands: &[[usize; 2]],
    range: [usize; 2],
) -> Result<Value> {
    let [w, h] = size;
    let [lo, hi] = range;
    if !(200..=1024).contains(&w)
        || !(50..=512).contains(&h)
        || bands.len() < 3
        || bands.len() > 8
        || bands
            .iter()
            .any(|b| b[0] >= b[1] || b[1] > h || b[1] - b[0] < 4)
        || bands.windows(2).any(|b| b[0][1] > b[1][0])
        || lo < 8
        || hi <= lo + 2
        || hi > w / 3
    {
        return Err(bad(
            "bounded ordered visible bands / lag sampling policy required",
        ));
    }
    let mut profiles = Vec::new();
    for [a, b] in bands.iter().copied() {
        let mut p = vec![0.; w];
        for x in 6..w - 6 {
            let mut sum = 0.;
            for y in a..b {
                let sample = |x: usize| {
                    map(m, x as f64 / w as f64, y as f64 / h as f64)
                        .and_then(|p| luma(rgb, dim[0], dim[1], p))
                        .ok_or_else(|| bad("band projection outside original decoded pixels"))
                };
                sum += (sample(x)? - (sample(x - 6)? + sample(x + 6)?) * 0.5).clamp(-60., 80.);
            }
            p[x] = sum / (b - a) as f64;
        }
        profiles.push(p);
    }
    let mut p = vec![0.; w];
    for x in 0..w {
        let mut vals = profiles.iter().map(|v| v[x]).collect::<Vec<_>>();
        vals.sort_by(f64::total_cmp);
        p[x] = vals[vals.len() / 2];
    }
    let p = smooth(&p);
    let Some((lag, c, other)) = peak(&p, range) else {
        return Ok(json!({"state":"no_coherent_period","rectified_visible_band_width_px":w}));
    };
    let bands_report = profiles
        .iter()
        .zip(bands)
        .map(|(p, b)| {
            if let Some((lag, c, _)) = peak(&smooth(p), range) {
                json!({"rows_half_open":b,"lag_rect_px":lag,"correlation":c})
            } else {
                json!({"rows_half_open":b,"state":"no_coherent_period"})
            }
        })
        .collect::<Vec<_>>();
    let support = bands_report
        .iter()
        .filter(|v| {
            v["lag_rect_px"]
                .as_u64()
                .is_some_and(|s| s.abs_diff(lag as u64) <= 1)
                && v["correlation"].as_f64().is_some_and(|c| c >= 0.65)
        })
        .count();
    let nonharmonic = other.iter().any(|(l, score)| {
        l.abs_diff(lag) > 2
            && !(2..=4).any(|k| l.abs_diff(lag * k) <= 2 || lag.abs_diff(l * k) <= 2)
            && c - *score < 0.06
    });
    // Source pixel span check for every band at both ends: no tiny original
    // interval made confident by rectification interpolation.
    let spacing_ok = bands.iter().all(|b| {
        let v = (b[0] + b[1]) as f64 * 0.5 / h as f64;
        [0., 1. - lag as f64 / w as f64].iter().all(|&u| {
            map(m, u, v)
                .zip(map(m, u + lag as f64 / w as f64, v))
                .is_some_and(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) >= 6.)
        })
    });
    let state = if c >= 0.65 && support >= 3 && !nonharmonic && spacing_ok {
        "coherent_visible_pitch_candidate"
    } else {
        "ambiguous_or_insufficient_visible_pitch"
    };
    Ok(
        json!({"state":state,"rectified_visible_band_width_px":w,"lag_rect_px":lag,"correlation":c,"supporting_bands":support,
        "band_count":bands.len(),"bands":bands_report,"near_nonharmonic_alternative":nonharmonic,"original_pixel_spacing_adequate":spacing_ok,
        "visible_pitch_equivalents":w as f64/lag as f64,"not_confirmed_window_count":true,"not_metric_measurement":true}),
    )
}
pub fn review_structural_grid(
    bytes: &[u8],
    source_dir: &Path,
    ledger_root: &Path,
) -> Result<Value> {
    let v =
        strict_json_bounded(bytes, MAX_INPUT).map_err(|_| bad("strict structural grid request"))?;
    if !v.is_object() {
        return Err(bad("named structural grid request"));
    }
    let r: Request =
        serde_json::from_value(v).map_err(|_| bad("structural grid request fields"))?;
    if r.schema != "tomoai.reference-structural-grid/1"
        || !source_dir.is_absolute()
        || !ledger_root.is_absolute()
    {
        return Err(bad("operator absolute roots and grid schema required"));
    }
    let p = String::from_utf8(bounded_file(
        &source_dir.join("source-receipt.json"),
        256 * 1024,
    )?)
    .map_err(|_| bad("photo receipt UTF-8"))?;
    let receipt = parse_source_receipt(&p)?;
    let raw = bounded_file(&source_dir.join("source.bin"), MAX_JPEG)?;
    verify_supplied_bytes(&receipt, Some(&raw))?;
    if !matches!(&receipt.acquisition,AcquisitionReceipt::Bytes{media_type,sha256,..} if media_type=="image/jpeg"&&sha256==&r.expected_image_sha256)
    {
        return Err(bad("bound JPEG required"));
    }
    let (iw, ih, rgb) = decoded_jpeg(&raw)?;
    let m = homography(r.visible_plane_corners_px, iw, ih)?;
    let anchors = r.full_extent_anchors_px;
    if anchors.iter().flatten().any(|x| !x.is_finite())
        || anchors
            .iter()
            .any(|p| p[0] < 0. || p[0] > (iw - 1) as f64 || p[1] < 0. || p[1] > (ih - 1) as f64)
    {
        return Err(bad("extent anchor outside source"));
    }
    let a = inverse(&m, anchors[0]).ok_or_else(|| bad("left extent inverse"))?;
    let b = inverse(&m, anchors[1]).ok_or_else(|| bad("right extent inverse"))?;
    let span = b[0] - a[0];
    if span < 0.8 || span > 2. || a[0] > 0.2 || b[0] < 0.8 {
        return Err(bad("full extent does not cover estimated window band"));
    }
    let rhythm = period(
        &rgb,
        [iw, ih],
        &m,
        r.rectified_size,
        &r.residential_bands,
        r.lag_range,
    )?;
    let l = prepare_acquired_ledger(r.artifact_ledger.to_string().as_bytes(), ledger_root)?;
    let ledger = &l["ledger_report"];
    let (len, _) = pair(ledger, &r.envelope_source_id)?;
    let station = unique(ledger, &r.station_source_id, "portal_frame_pitch")?;
    let glazing = review_pairs(ledger, &r.glazing_source_id)?;
    let length = len["normalized_value"]
        .as_i64()
        .ok_or_else(|| bad("length role"))? as f64;
    let pitch = station["normalized_value"]
        .as_i64()
        .ok_or_else(|| bad("pitch role"))? as f64;
    let mut out = json!({"schema":"tomoai.reference-structural-grid-review/1","photo_source_id":receipt.source_id,"source_image_sha256":r.expected_image_sha256,
        "source_dimensions_px":[iw,ih],"visible_plane_corners_px":r.visible_plane_corners_px,"full_extent_anchors_px":anchors,
        "full_extent_uv":[a,b],"window_band_to_full_span_fraction":1./span,"rhythm":rhythm,
        "ledger_input_sha256":l["ledger_input_sha256"],"reported_length":len,"reported_station_pitch":station,"reported_glazing_pair":glazing,
        "source_plane_same_epoch_identity_not_verified":true,"no_physical_grid_or_window_count_verified":true,"actual_geometry_generated":false,
        "execution_authorized":false,"actual_network_calls":0,"actual_model_calls":0});
    if out["rhythm"]["state"] == "coherent_visible_pitch_candidate"
        && glazing["state"] == "unique_reported_type_size"
    {
        let lag = out["rhythm"]["lag_rect_px"].as_u64().unwrap() as f64;
        let observed = lag / r.rectified_size[0] as f64 / span * length;
        let glass = glazing["options"][0]["width_mm"]
            .as_i64()
            .ok_or_else(|| bad("glazing width"))? as f64;
        let matches=(1..=8).filter_map(|n|{let p=pitch/n as f64;let error=(p-observed).abs()/p;
            (p>=glass&&error<=0.05).then_some(json!({"subdivisions_per_reported_station":n,"nominal_pitch_mm":p,"relative_difference":error,"remaining_width_after_reported_glazing_mm":p-glass}))})
            .collect::<Vec<_>>();
        out["conditional_reconciliation"] = json!({"observed_pitch_from_estimated_full_plane_mm":observed,"full_length_pitch_equivalents":length/observed,
            "compatible_station_subdivisions":matches,"same_building_same_epoch_and_datum_assumed_not_verified":true,
            "not_integer_actual_window_count":true,"state":if matches.len()==1{"unique_compatible_concept_candidate"}else{"needs_grid_evidence"}});
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_stripes_multiple_bands_and_flat_field() {
        let (w, h) = (500, 200);
        let mut rgb = vec![130u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let c = if x % 25 < 5 { 220 } else { 60 };
                rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].fill(c);
            }
        }
        let m = homography([[2., 2.], [498., 2.], [498., 198.], [2., 198.]], w, h).unwrap();
        let r = period(
            &rgb,
            [w, h],
            &m,
            [496, 196],
            &[[10, 30], [60, 80], [120, 140]],
            [12, 80],
        )
        .unwrap();
        assert_eq!(r["state"], "coherent_visible_pitch_candidate", "{r}");
        assert!(r["lag_rect_px"].as_u64().unwrap().abs_diff(25) <= 1);
        let r = period(
            &vec![120; w * h * 3],
            [w, h],
            &m,
            [496, 196],
            &[[10, 30], [60, 80], [120, 140]],
            [12, 80],
        )
        .unwrap();
        assert_eq!(r["state"], "no_coherent_period");
    }
}
