//! Exact positive-volume intersection for two horizontal-section rectangular
//! lofts, including boxes. Uses bounded error-free binary64 expansions,
//! as native planar trim predicates do. No sampled sections, tolerance band,
//! rounded world matrix, or generic large-integer dependency.
use crate::types::{ErrorCode, Fault, Result};
use std::cmp::Ordering;
fn bad() -> Fault {
    Fault::new(
        ErrorCode::Unsupported,
        "raw rectangular-section exact arithmetic outside bounded domain",
    )
}
#[derive(Clone, Debug, Default)]
struct E(Vec<f64>);
fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let s = a + b;
    let v = s - a;
    (s, (a - (s - v)) + (b - v))
}
impl E {
    fn grow(&mut self, mut x: f64) {
        for p in &mut self.0 {
            let (s, e) = two_sum(x, *p);
            x = s;
            *p = e;
        }
        self.0.retain(|&x| x != 0.);
        if x != 0. {
            self.0.push(x)
        }
    }
    /// Every permitted input's exact quantum is at least 2^-152, every
    /// expression below has degree at most six in these factors. Thus a
    /// nonzero exact result is at least 2^-912; no underflow occurs.
    /// Input magnitudes <=2^30 and fixed expression degree also avoid overflow.
    fn factor(x: f64) -> Result<Self> {
        if !x.is_finite() || x.abs() > 2f64.powi(30) || (x != 0. && x.abs() < 2f64.powi(-100)) {
            return Err(bad());
        }
        let mut e = Self::default();
        e.grow(x);
        Ok(e)
    }
    fn sum_factors(xs: &[f64]) -> Result<Self> {
        if xs.len() > 3 {
            return Err(bad());
        }
        let mut e = Self::default();
        for &x in xs {
            e = e.add(&Self::factor(x)?);
        }
        Ok(e)
    }
    fn add(&self, b: &Self) -> Self {
        let mut e = self.clone();
        for &x in &b.0 {
            e.grow(x)
        }
        e
    }
    fn sub(&self, b: &Self) -> Self {
        let mut e = self.clone();
        for &x in &b.0 {
            e.grow(-x)
        }
        e
    }
    fn mul(&self, b: &Self) -> Self {
        let mut e = Self::default();
        for &a in &self.0 {
            for &b in &b.0 {
                let p = a * b;
                e.grow(a.mul_add(b, -p));
                e.grow(p);
            }
        }
        e
    }
    fn sign(&self) -> Ordering {
        self.0
            .last()
            .copied()
            .unwrap_or(0.)
            .partial_cmp(&0.)
            .expect("bounded expansion")
    }
    fn cmp(&self, b: &Self) -> Ordering {
        self.sub(b).sign()
    }
    fn neg(&self) -> Self {
        Self(self.0.iter().map(|x| -x).collect())
    }
}
// Coordinates formed from at most three exact translation factors: local
// stored coordinate, body placement, and direct instance translation.
pub(crate) type Factors = [f64; 3];
#[derive(Clone, Debug)]
pub(crate) struct RawLoft {
    z: [E; 2],
    // [station][axis][low/high]
    rect: [[[E; 2]; 2]; 2],
}
#[derive(Debug)]
pub(crate) enum ConceptInterference {
    Disjoint,
    NumericalContact { thickness_upper_mm: f64 },
    Penetration,
}
struct OpenIntersection {
    z_width: E,
    low: (E, E),
    high: (E, E),
    deltas: Vec<(E, E)>,
    side_denominator: E,
}
impl RawLoft {
    /// Compare actual factorized world Z extrema without flattening.
    pub(crate) fn z_cmp(&self, b: &Self, upper: bool) -> Ordering {
        let i = usize::from(upper);
        self.z[i].cmp(&b.z[i])
    }
    pub(crate) fn z_station_relation(
        &self,
        station: i64,
        upper: bool,
    ) -> Result<(&'static str, f64)> {
        let i = usize::from(upper);
        let station = E::factor(station as f64 / 1000.)?;
        let delta = self.z[i].sub(&station);
        let relation = match delta.sign() {
            Ordering::Less => "below",
            Ordering::Equal => "equal",
            Ordering::Greater => "above",
        };
        Ok((relation, magnitude_upper(&delta.mul(&E::factor(1000.)?))))
    }
    pub(crate) fn new(z: [Factors; 2], rect: [[[Factors; 2]; 2]; 2]) -> Result<Self> {
        let z = [E::sum_factors(&z[0])?, E::sum_factors(&z[1])?];
        if z[0].cmp(&z[1]) != Ordering::Less {
            return Err(bad());
        }
        let mut a: [[[E; 2]; 2]; 2] =
            std::array::from_fn(|_| std::array::from_fn(|_| std::array::from_fn(|_| E::default())));
        for k in 0..2 {
            for axis in 0..2 {
                for side in 0..2 {
                    a[k][axis][side] = E::sum_factors(&rect[k][axis][side])?;
                }
                if a[k][axis][0].cmp(&a[k][axis][1]) != Ordering::Less {
                    return Err(bad());
                }
            }
        }
        Ok(Self { z, rect: a })
    }
    // Numerator of one side coordinate at z, with positive denominator
    // (height). Never evaluate the ratio in binary64.
    fn side_numerator(&self, axis: usize, side: usize, z: &E) -> E {
        self.rect[0][axis][side]
            .mul(&self.z[1].sub(z))
            .add(&self.rect[1][axis][side].mul(&z.sub(&self.z[0])))
    }
    fn height(&self) -> E {
        self.z[1].sub(&self.z[0])
    }
    fn side_delta(&self, b: &Self, axis: usize, z: &E) -> E {
        self.side_numerator(axis, 1, z)
            .mul(&b.height())
            .sub(&b.side_numerator(axis, 0, z).mul(&self.height()))
    }
    /// Positive intersection iff a common open-height interval satisfies all
    /// four strict linear inequalities (two opposed sides per XY axis).
    /// Equality/contact at any limiting endpoint is not material overlap.
    pub(crate) fn overlaps(&self, b: &Self) -> bool {
        self.open_intersection(b).is_some()
    }
    fn open_intersection(&self, b: &Self) -> Option<OpenIntersection> {
        for axis in 0..2 {
            let ext = |s: &Self| -> (E, E) {
                let lo = if s.rect[0][axis][0].cmp(&s.rect[1][axis][0]) == Ordering::Less {
                    s.rect[0][axis][0].clone()
                } else {
                    s.rect[1][axis][0].clone()
                };
                let hi = if s.rect[0][axis][1].cmp(&s.rect[1][axis][1]) == Ordering::Greater {
                    s.rect[0][axis][1].clone()
                } else {
                    s.rect[1][axis][1].clone()
                };
                (lo, hi)
            };
            let (al, ah) = ext(self);
            let (bl, bh) = ext(b);
            if ah.cmp(&bl) != Ordering::Greater || bh.cmp(&al) != Ordering::Greater {
                return None;
            }
        }
        let zlo = if self.z[0].cmp(&b.z[0]) == Ordering::Greater {
            &self.z[0]
        } else {
            &b.z[0]
        };
        let zhi = if self.z[1].cmp(&b.z[1]) == Ordering::Less {
            &self.z[1]
        } else {
            &b.z[1]
        };
        if zlo.cmp(zhi) != Ordering::Less {
            return None;
        }
        // Candidate roots t=-D0/(D1-D0) or D0/(D0-D1), exact positive denominators.
        // Compare roots by cross products, degree six, no floating division.
        let one = E(vec![1.]);
        let mut low = (E::default(), one.clone());
        let mut high = (one.clone(), one);
        let cmp = |a: &(E, E), b: &(E, E)| a.0.mul(&b.1).cmp(&b.0.mul(&a.1));
        let mut deltas = Vec::with_capacity(4);
        for axis in 0..2 {
            for (a, b) in [(self, b), (b, self)] {
                let d0 = a.side_delta(b, axis, zlo);
                let d1 = a.side_delta(b, axis, zhi);
                deltas.push((d0.clone(), d1.clone()));
                match (
                    d0.sign() == Ordering::Greater,
                    d1.sign() == Ordering::Greater,
                ) {
                    (false, false) => return None,
                    (true, true) => (),
                    (false, true) => {
                        let p = (d0.neg(), d1.sub(&d0));
                        if cmp(&p, &low) == Ordering::Greater {
                            low = p;
                        }
                    }
                    (true, false) => {
                        let p = (d0.clone(), d0.sub(&d1));
                        if cmp(&p, &high) == Ordering::Less {
                            high = p;
                        }
                    }
                }
                if cmp(&low, &high) != Ordering::Less {
                    return None;
                }
            }
        }
        Some(OpenIntersection {
            z_width: zhi.sub(zlo),
            low,
            high,
            deltas,
            side_denominator: self.height().mul(&b.height()),
        })
    }
    /// Concept-only numerical contact: exact raw positive overlap is retained.
    /// A fixed axis's thickness is bounded for ALL feasible heights, not a
    /// sampled or AABB-only collision estimate. Check both linear extrema
    /// exactly against 1nm = 1/1_000_000_000 metre.
    pub(crate) fn concept_interference(&self, b: &Self) -> ConceptInterference {
        let Some(overlap) = self.open_intersection(b) else {
            return ConceptInterference::Disjoint;
        };
        let billion = E(vec![1_000_000_000.]);
        let one = E(vec![1.]);
        let within = |n: &E, d: &E| {
            n.sign() != Ordering::Less
                && d.sign() == Ordering::Greater
                && n.mul(&billion).cmp(d) != Ordering::Greater
        };
        // Outward-rounded display bound only; the exact comparison above
        // controls acceptance. Degree≤6 in raw factors plus exact integer
        // scale, bounded expansion quantum unaffected.
        let upper = |n: &E, d: &E| -> Option<f64> {
            if !within(n, d) {
                return None;
            }
            let lo = d.0.iter().fold(0., |v, &x| (v + x).next_down());
            if lo <= 0. {
                return None;
            }
            let u = ((magnitude_upper(n) / lo).next_up() * 1000.).next_up();
            u.is_finite().then_some(u)
        };
        let mut best = upper(&overlap.z_width, &one);
        for (d0, d1) in &overlap.deltas {
            let eval = |t: &(E, E)| -> Option<f64> {
                let n = d0.mul(&t.1).add(&d1.sub(d0).mul(&t.0));
                let d = overlap.side_denominator.mul(&t.1);
                upper(&n, &d)
            };
            if let (Some(a), Some(b)) = (eval(&overlap.low), eval(&overlap.high)) {
                let u = a.max(b);
                best = Some(best.map_or(u, |v| v.min(u)));
            }
        }
        match best {
            Some(thickness_upper_mm) => {
                ConceptInterference::NumericalContact { thickness_upper_mm }
            }
            None => ConceptInterference::Penetration,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn f(x: f64) -> Factors {
        [x, 0., 0.]
    }
    fn loft(z: [f64; 2], r0: [[f64; 2]; 2], r1: [[f64; 2]; 2]) -> RawLoft {
        RawLoft::new(z.map(f), [r0.map(|r| r.map(f)), r1.map(|r| r.map(f))]).unwrap()
    }
    #[test]
    fn true_contact_and_ulp_intrusion_use_raw_factor_sum() {
        // Difference is much less than a mm, but positive/rationally exact.
        let a = loft([0., 1.], [[0., 0.21], [0., 1.]], [[0., 0.21], [0., 1.]]);
        let b = RawLoft::new(
            [f(0.), f(1.)],
            [[[[0.01, 0.2, 0.], [0.01, 1.2, 0.]], [f(0.), f(1.)]]; 2],
        )
        .unwrap();
        assert!(!a.overlaps(&b)); // raw 0.01+0.2 > raw 0.21
        let a = loft(
            [0., 1.],
            [[0., (0.21f64).next_up()], [0., 1.]],
            [[0., (0.21f64).next_up()], [0., 1.]],
        );
        assert!(a.overlaps(&b)); // now positive exact intrusion
        let c = loft([0., 1.], [[0., 0.21], [0., 1.]], [[0., 0.21], [0., 1.]]);
        let d = loft([0., 1.], [[0.21, 1.], [0., 1.]], [[0.21, 1.], [0., 1.]]);
        assert!(!c.overlaps(&d));
    }
    #[test]
    fn exact_z_interval_conflict_not_aabb_and_reversed_cases() {
        // A moves +X while B needs a different Y interval. X overlap can
        // occur only late, Y only early. Their 3D bounding boxes overlap.
        let a = loft([0., 1.], [[0., 1.], [0., 1.]], [[4., 5.], [4., 5.]]);
        let b = loft([0., 1.], [[3., 4.], [0., 1.]], [[3., 4.], [0., 1.]]);
        assert!(!a.overlaps(&b));
        assert!(!b.overlaps(&a));
        let c = loft([0., 1.], [[3., 4.], [2., 3.]], [[3., 4.], [2., 3.]]);
        assert!(a.overlaps(&c));
        assert!(c.overlaps(&a));
        let d = loft([1., 2.], [[4., 5.], [4., 5.]], [[4., 5.], [4., 5.]]);
        assert!(!a.overlaps(&d));
        // Same sides at the unique meeting section z=0.5.
        let e = loft([0., 1.], [[2., 3.], [0., 1.]], [[2., 3.], [0., 1.]]);
        let a = loft([0., 1.], [[0., 1.], [0., 1.]], [[2., 3.], [2., 3.]]);
        assert!(!a.overlaps(&e)); // X starts after half; Y ends at half
    }
    #[test]
    fn concept_numerical_contact_retains_raw_positive_and_rejects_real_penetration() {
        let left = loft([0., 1.], [[0., 1.], [0., 1.]], [[0., 1.], [0., 1.]]);
        let near = loft(
            [0., 1.],
            [[(1f64).next_down(), 2.], [0., 1.]],
            [[(1f64).next_down(), 2.], [0., 1.]],
        );
        assert!(left.overlaps(&near));
        match left.concept_interference(&near) {
            ConceptInterference::NumericalContact { thickness_upper_mm } => {
                assert!(thickness_upper_mm > 0. && thickness_upper_mm < 1e-6)
            }
            x => panic!("expected real raw numerical contact {x:?}"),
        }
        let penetrating = loft(
            [0., 1.],
            [[0.99999, 2.], [0., 1.]],
            [[0.99999, 2.], [0., 1.]],
        );
        assert!(matches!(
            left.concept_interference(&penetrating),
            ConceptInterference::Penetration
        ));
        let gap = loft([0., 1.], [[1., 2.], [0., 1.]], [[1., 2.], [0., 1.]]);
        assert!(matches!(
            left.concept_interference(&gap),
            ConceptInterference::Disjoint
        ));
    }
    #[test]
    fn mixed_height_fraction_and_large_datum() {
        let o = 100_000.125;
        let a = loft(
            [o, o + 3.],
            [[o, o + 1.], [0., 1.]],
            [[o + 3., o + 4.], [0., 1.]],
        );
        let touch = loft(
            [o + 1., o + 2.],
            [[o + 2., o + 3.], [1., 2.]],
            [[o + 2., o + 3.], [1., 2.]],
        );
        assert!(!a.overlaps(&touch));
        let b = loft(
            [o + 1., o + 2.],
            [[o + 2., o + 3.], [0.999, 2.]],
            [[o + 2., o + 3.], [0.999, 2.]],
        );
        assert!(a.overlaps(&b));
    }
}
/// Cold proof from actual coordinate rings, not a nominal recipe or AABB.
/// Every expected rectangle corner must have its own original Line master
/// and two oriented owners in the actual closed shell.
pub(crate) fn from_native_archive(body: &serde_json::Value, root: [f64; 3]) -> Result<RawLoft> {
    fn xyz(v: &serde_json::Value) -> Result<[f64; 3]> {
        let n = |k| v[k].as_f64().filter(|x| x.is_finite()).ok_or_else(bad);
        Ok([n("x")?, n("y")?, n("z")?])
    }
    let p = &body["placement"];
    if body["schema"] != "tomo.brep/2"
        || xyz(&p["x_axis"])? != [1., 0., 0.]
        || xyz(&p["y_axis"])? != [0., 1., 0.]
        || xyz(&p["normal"])? != [0., 0., 1.]
    {
        return Err(bad());
    }
    let origin = xyz(&p["origin"])?;
    let points = body["vertices"]
        .as_array()
        .ok_or_else(bad)?
        .iter()
        .map(|v| xyz(&v["position"]))
        .collect::<Result<Vec<_>>>()?;
    if points.len() != 8 {
        return Err(bad());
    }
    let z = [
        points.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min),
        points
            .iter()
            .map(|p| p[2])
            .fold(f64::NEG_INFINITY, f64::max),
    ];
    if z[0] >= z[1] || points.iter().any(|p| p[2] != z[0] && p[2] != z[1]) {
        return Err(bad());
    }
    let mut coords = Vec::new();
    let mut rect = [[[[0.; 3]; 2]; 2]; 2];
    for k in 0..2 {
        let subset = points.iter().filter(|v| v[2] == z[k]).collect::<Vec<_>>();
        if subset.len() != 4 {
            return Err(bad());
        }
        let mut lo = [0.; 2];
        let mut hi = [0.; 2];
        for axis in 0..2 {
            lo[axis] = subset.iter().map(|p| p[axis]).fold(f64::INFINITY, f64::min);
            hi[axis] = subset
                .iter()
                .map(|p| p[axis])
                .fold(f64::NEG_INFINITY, f64::max);
            if lo[axis] >= hi[axis] {
                return Err(bad());
            }
            rect[k][axis] = [
                [lo[axis], origin[axis], root[axis]],
                [hi[axis], origin[axis], root[axis]],
            ];
        }
        for (a, b) in [
            (lo[0], lo[1]),
            (hi[0], lo[1]),
            (hi[0], hi[1]),
            (lo[0], hi[1]),
        ] {
            coords.push([a, b, z[k]]);
        }
    }
    crate::analytic_native_runner::prove_planar_section_topology(body, &coords)?;
    RawLoft::new(
        [[z[0], origin[2], root[2]], [z[1], origin[2], root[2]]],
        rect,
    )
}
/// Conservative magnitude bound on a represented exact expansion, only for
/// disclosure (not material intersection).
fn magnitude_upper(e: &E) -> f64 {
    e.0.iter().fold(0., |s, x| (s + x.abs()).next_up())
}
pub(crate) fn integer_mm_error_upper(raw: Factors, nominal: i64) -> Result<f64> {
    let a = E::sum_factors(&raw)?.mul(&E::factor(1000.)?);
    if nominal.unsigned_abs() > 1_000_000_000 {
        return Err(bad());
    }
    Ok(magnitude_upper(&a.sub(&E::factor(nominal as f64)?)))
}
/// Compare a stored new native endpoint against the ideal rational station
/// map without claiming exact nominal re-encoding. All supplied dimensions
/// are bounded integers; the report uses an outward magnitude bound.
pub(crate) fn mapped_mm_error_upper(
    raw: Factors,
    datum: i64,
    x: i64,
    w: i64,
    h: i64,
    t: i64,
    offset: [i64; 2],
    size: [i64; 2],
) -> Result<f64> {
    if [datum, x, w, h, t, offset[0], offset[1], size[0], size[1]]
        .iter()
        .any(|v| v.unsigned_abs() > 1_000_000_000)
        || w <= 0
        || h <= 0
        || t < 0
        || t > h
    {
        return Err(bad());
    }
    let c = |v: i64| E::factor(v as f64);
    let den = c(w)?.mul(&c(h)?);
    let shift = c(offset[0])?
        .mul(&c(h - t)?)
        .add(&c(offset[1])?.mul(&c(t)?));
    let scale = c(size[0])?.mul(&c(h - t)?).add(&c(size[1])?.mul(&c(t)?));
    let exact_num = c(datum)?
        .mul(&den)
        .add(&shift.mul(&c(w)?))
        .add(&c(x - datum)?.mul(&scale));
    let actual = E::sum_factors(&raw)?.mul(&E::factor(1000.)?).mul(&den);
    // w,h <=1e9, their represented product's predecessor is a lower bound.
    let den_lower = (w as f64 * h as f64).next_down();
    Ok((magnitude_upper(&actual.sub(&exact_num)) / den_lower).next_up())
}

/// Cold containment of a real child rectangular-section body in its real parent.
/// Z bounds must be exact; XY outward residual at either endpoint is a
/// separately classified concept-only numerical contact (≤1nm). Since
/// sides are affine in height, no intermediate sample is needed.
pub(crate) fn verify_raw_profile_child(
    parent: &serde_json::Value,
    child: &serde_json::Value,
    root: [f64; 3],
) -> Result<serde_json::Value> {
    let p = from_native_archive(parent, root)?;
    let c = from_native_archive(child, root)?;
    if c.z[0].cmp(&p.z[0]) == Ordering::Less || c.z[1].cmp(&p.z[1]) == Ordering::Greater {
        return Err(Fault::new(
            ErrorCode::InvalidIntent,
            "native profile child exceeds exact parent Z interval",
        ));
    }
    let den = p.height();
    let billion = E(vec![1_000_000_000.]);
    let lower = den.0.iter().fold(0., |acc, &x| (acc + x).next_down());
    if lower <= 0. {
        return Err(bad());
    }
    let mut positive_count = 0usize;
    let mut max_upper = 0f64;
    for k in 0..2 {
        for axis in 0..2 {
            let left = p
                .side_numerator(axis, 0, &c.z[k])
                .sub(&c.rect[k][axis][0].mul(&den));
            let right = c.rect[k][axis][1]
                .mul(&den)
                .sub(&p.side_numerator(axis, 1, &c.z[k]));
            for n in [left, right] {
                if n.sign() == Ordering::Greater {
                    if n.mul(&billion).cmp(&den) == Ordering::Greater {
                        return Err(Fault::new(
                            ErrorCode::InvalidIntent,
                            "native profile child exceeds concept parent XY limit",
                        ));
                    }
                    positive_count += 1;
                    max_upper =
                        max_upper.max(((magnitude_upper(&n) / lower).next_up() * 1000.).next_up());
                }
            }
        }
    }
    Ok(
        serde_json::json!({"strict_raw_containment":positive_count==0,"concept_containment":true,"exact_parent_z_containment":true,"raw_outward_endpoint_side_count":positive_count,"max_raw_outward_thickness_mm_upper_bound":max_upper,"concept_contact_threshold_mm":0.000001,"protected_void_preservation_claimed":false}),
    )
}
