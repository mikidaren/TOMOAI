/// Only an explicit local upstand *top datum* can establish a receiving beam height.
/// WKL/roof beam, general conditional notes, or an isolated relative section depth do
/// not establish an upstand. Returned numbers are nominal authored datum values.
pub(crate) fn explicit_upstand_top_mm(raw: &str) -> Option<i64> {
    let s = raw.trim().to_lowercase();
    if !(s.contains("upstand") || s.contains("上翻") || s.contains("反梁"))
        || !(s.contains("beam top") || s.contains("梁顶") || s.contains("梁面"))
    {
        return None;
    }
    if s.contains("when")
        || s.contains("if ")
        || s.contains("当")
        || s.contains("若")
        || s.contains("应")
        || s.contains("should")
    {
        return None;
    }
    let re = regex::Regex::new(r"(?i)([+-]?\d+(?:\.\d+)?)\s*(mm|m)\b").ok()?;
    let values: Vec<_> = re
        .captures_iter(&s)
        .filter_map(|m| {
            let x = m.get(1)?.as_str().parse::<f64>().ok()?;
            let q = x * if m.get(2)?.as_str() == "mm" {
                1.
            } else {
                1000.
            };
            q.is_finite().then(|| q.round() as i64)
        })
        .collect();
    if values.len() == 1 {
        Some(values[0])
    } else {
        None
    }
}
type Box3 = [[i64; 3]; 2];
/// A native beam already independently verified from real source/actual geometry is
/// eligible only when source top matches actual material top and the column footprint
/// contacts the receiving material across the roof plane. No load claim.
pub(crate) fn receiving_upstand(
    footprint: [[i64; 2]; 2],
    roof_heights_mm: &[f64],
    beam_bounds_mm: Box3,
    explicit_source_top_mm: i64,
) -> bool {
    if roof_heights_mm.is_empty() || roof_heights_mm.iter().any(|z| !z.is_finite()) {
        return false;
    }
    let lo = roof_heights_mm
        .iter()
        .copied()
        .fold(f64::INFINITY, f64::min);
    let hi = roof_heights_mm
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    (0..2).all(|i| {
        footprint[0][i].max(beam_bounds_mm[0][i]) < footprint[1][i].min(beam_bounds_mm[1][i])
    }) && beam_bounds_mm[1][2] == explicit_source_top_mm
        && beam_bounds_mm[0][2] as f64 <= lo
        && explicit_source_top_mm as f64 > hi
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_explicit_upstand_condition_differs_from_generic_roof_note() {
        assert_eq!(
            explicit_upstand_top_mm("UPSTAND BEAM TOP ELEVATION +4.750m"),
            Some(4750)
        );
        assert_eq!(
            explicit_upstand_top_mm("上翻梁 梁顶标高 4750mm"),
            Some(4750)
        );
        for note in [
            "WKL 300x500",
            "height follows slope",
            "when roof beam is upstand, column should extend to beam top",
            "当屋面层框架梁上翻时柱顶应延伸至梁顶标高",
            "UPSTAND BEAM TOP ELEVATION +4.750m / 4.5m",
        ] {
            assert_eq!(explicit_upstand_top_mm(note), None)
        }
        let col = [[1000, 2000], [1300, 2300]];
        let roof = [4400., 4450., 4450., 4400.];
        assert!(receiving_upstand(
            col,
            &roof,
            [[900, 1900, 4300], [1400, 2400, 4750]],
            4750
        ));
        assert!(!receiving_upstand(
            col,
            &roof,
            [[900, 1900, 4600], [1400, 2400, 4750]],
            4750
        )); // detached
        assert!(!receiving_upstand(
            col,
            &roof,
            [[1400, 1900, 4300], [1600, 2400, 4750]],
            4750
        )); // unrelated
        assert!(!receiving_upstand(
            col,
            &roof,
            [[900, 1900, 4300], [1400, 2400, 4740]],
            4750
        )); // native differs
    }
}
