//! Bounded exact predicates for canonical whole-mm native metre factors.
//! A value Q(n) represents exactly n * 2^-62 metres, not n millimetres.
pub const MAX_MM: i64 = 1 << 26;
const SCALE: i128 = 1_i128 << 62;
const MAX_Q: u128 = 1_u128 << 82;
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Q(i128);
impl Q {
    pub const ZERO: Self = Self(0);
    pub fn from_native_mm(mm: i64, metres: f64) -> Option<Self> {
        if mm.unsigned_abs() > MAX_MM as u64 || !metres.is_finite() || metres != mm as f64 / 1000.0
        {
            return None;
        }
        let q = metres * SCALE as f64;
        if q.fract() != 0.0 {
            return None;
        }
        Self::bounded(q as i128)
    }
    fn bounded(q: i128) -> Option<Self> {
        (q.unsigned_abs() <= MAX_Q).then_some(Self(q))
    }
    pub fn checked_add(self, rhs: Self) -> Option<Self> {
        Self::bounded(self.0.checked_add(rhs.0)?)
    }
    pub fn checked_sub(self, rhs: Self) -> Option<Self> {
        Self::bounded(self.0.checked_sub(rhs.0)?)
    }
    #[cfg(test)]
    fn exact_metres(self) -> Option<f64> {
        let f = self.0 as f64;
        (f as i128 == self.0).then_some(f / SCALE as f64)
    }
    pub fn error_numerator(self, nominal_mm: i64) -> Option<i128> {
        if nominal_mm.unsigned_abs() > MAX_MM as u64 {
            return None;
        }
        self.0
            .checked_mul(1000)?
            .checked_sub(i128::from(nominal_mm) * SCALE)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn mm(n: i64) -> Q {
        Q::from_native_mm(n, n as f64 / 1000.0).unwrap()
    }
    #[test]
    fn signed_canonical_values_and_wrong_raw_encodings() {
        assert_eq!(Q::from_native_mm(0, -0.0), Some(Q::ZERO));
        assert_eq!(mm(-MAX_MM).checked_add(mm(MAX_MM)), Some(Q::ZERO));
        let x = 0.2_f64;
        assert_eq!(
            Q::from_native_mm(200, f64::from_bits(x.to_bits() + 1)),
            None
        );
        assert_eq!(
            Q::from_native_mm(200, f64::from_bits(x.to_bits() - 1)),
            None
        );
        assert_eq!(Q::from_native_mm(200, f64::NAN), None);
        assert_eq!(
            Q::from_native_mm(MAX_MM + 1, (MAX_MM + 1) as f64 / 1000.0),
            None
        );
        assert_eq!(mm(200).error_numerator(200), Some(51_200));
        assert_eq!(mm(240).error_numerator(240), Some(-40_960));
        assert_eq!(mm(-240).error_numerator(-240), Some(40_960));
    }
    #[test]
    fn nominal_touch_can_be_exact_native_contact_overlap_or_gap() {
        let true_top = mm(200).checked_add(mm(240)).unwrap();
        assert_eq!(true_top, mm(440));
        let overlap_top = mm(10).checked_add(mm(200)).unwrap();
        assert_eq!(overlap_top.checked_sub(mm(210)), Some(Q(88)));
        assert_eq!(overlap_top.exact_metres(), None);
        let gap_top = mm(10).checked_add(mm(240)).unwrap();
        assert_eq!(gap_top.checked_sub(mm(250)), Some(Q(-40)));
    }
    #[test]
    fn repeated_composition_refuses_bounded_integer_overflow() {
        let limit = Q(MAX_Q as i128);
        let negative = Q(-(MAX_Q as i128));
        assert_eq!(limit.checked_add(Q(1)), None);
        assert_eq!(negative.checked_sub(Q(1)), None);
        assert_eq!(limit.checked_add(negative), Some(Q::ZERO));
    }
}
