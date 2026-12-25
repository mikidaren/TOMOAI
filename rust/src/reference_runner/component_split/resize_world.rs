//! Exact factorized world occupancy for a one-member rectangular edit.
//! No flattened affine rounding or full-document geometry regeneration.
use super::*;
use crate::architectural_dyadic::{MAX_MM, Q};

#[derive(Clone, Copy)]
pub(super) struct Span {
    pub(super) lo: [Q; 3],
    pub(super) hi: [Q; 3],
}
fn plus(a: Q, b: Q) -> Result<Q> {
    a.checked_add(b)
        .ok_or_else(|| bad("exact world interval overflow"))
}
fn mm_q(mm: i64) -> Result<Q> {
    Q::from_native_mm(mm, mm as f64 / 1000.)
        .ok_or_else(|| bad("world mm factor outside exact range"))
}
fn raw_q(f: f64) -> Result<Q> {
    // Locate the candidate integer preimage; re-encoding must be bit-value
    // equal, exactly as the existing whole-mm native command contract.
    let m = (f * 1000.).round();
    if !m.is_finite() || m.abs() > MAX_MM as f64 {
        return Err(bad("native world factor outside integer-mm range"));
    }
    Q::from_native_mm(m as i64, f)
        .ok_or_else(|| bad("native world factor is not canonical integer-mm"))
}
pub(super) fn q3(a: Mm) -> Result<[Q; 3]> {
    Ok([mm_q(a[0])?, mm_q(a[1])?, mm_q(a[2])?])
}
fn raw3(a: [f64; 3]) -> Result<[Q; 3]> {
    Ok([raw_q(a[0])?, raw_q(a[1])?, raw_q(a[2])?])
}
pub(super) fn add3(a: [Q; 3], b: [Q; 3]) -> Result<[Q; 3]> {
    Ok([plus(a[0], b[0])?, plus(a[1], b[1])?, plus(a[2], b[2])?])
}
impl Span {
    pub(super) fn checked(lo: [Q; 3], hi: [Q; 3]) -> Result<Self> {
        if (0..3).any(|k| lo[k] >= hi[k]) {
            return Err(bad("nonpositive exact world interval"));
        }
        Ok(Self { lo, hi })
    }
    pub(super) fn translate(self, t: [Q; 3]) -> Result<Self> {
        Self::checked(add3(self.lo, t)?, add3(self.hi, t)?)
    }
    pub(super) fn positive_intersection(self, other: Self) -> Option<Self> {
        let lo = std::array::from_fn(|k| self.lo[k].max(other.lo[k]));
        let hi = std::array::from_fn(|k| self.hi[k].min(other.hi[k]));
        (0..3).all(|k| lo[k] < hi[k]).then_some(Self { lo, hi })
    }
    pub(super) fn contains(self, other: Self) -> bool {
        (0..3).all(|k| self.lo[k] <= other.lo[k] && self.hi[k] >= other.hi[k])
    }
}
fn not_added(old: Option<Span>, new: Option<Span>) -> bool {
    new.is_none_or(|n| old.is_some_and(|o| o.contains(n)))
}
pub(super) fn local(body: &Value) -> Result<Span> {
    // Reuse the current selected rectangle certificate on every actual leaf.
    // Preserve factors: body placement + local vertex bound, never flattened.
    old_bounds(body)?;
    let o = raw3(xyz(&body["placement"]["origin"])?)?;
    let mut lo = None::<[Q; 3]>;
    let mut hi = None::<[Q; 3]>;
    for v in rows(&body["vertices"])? {
        let q = raw3(xyz(&v["position"])?)?;
        lo = Some(lo.map_or(q, |a| std::array::from_fn(|k| a[k].min(q[k]))));
        hi = Some(hi.map_or(q, |a| std::array::from_fn(|k| a[k].max(q[k]))));
    }
    Span::checked(
        add3(o, lo.ok_or_else(|| bad("native box vertices absent"))?)?,
        add3(o, hi.ok_or_else(|| bad("native box vertices absent"))?)?,
    )
}
pub(super) fn translate(i: &Value) -> Result<[Q; 3]> {
    if i["native_transform"] != i["metre_transform"]
        || i["owner"]["kind"] != "model"
        || i["mode"] != "normal"
    {
        return Err(bad("world edit needs actual direct metric root instances"));
    }
    let tr = rows(&i["metre_transform"])?;
    if tr.len() != 4
        || rows(&tr[3])?.len() != 4
        || (0..4).any(|k| tr[3][k].as_f64() != Some(if k == 3 { 1. } else { 0. }))
    {
        return Err(bad("world edit requires affine root matrix"));
    }
    let mut v = [Q::ZERO; 3];
    for j in 0..3 {
        let row = rows(&tr[j])?;
        if row.len() != 4 || (0..3).any(|k| row[k].as_f64() != Some(if k == j { 1. } else { 0. })) {
            return Err(bad("world edit requires translation-only root matrix"));
        }
        v[j] = raw_q(
            row[3]
                .as_f64()
                .ok_or_else(|| bad("native translation factor"))?,
        )?;
    }
    Ok(v)
}
struct Occ {
    old: Span,
    new: Span,
    selected: bool,
    instance: String,
    object: String,
}
/// Proof on exact current native boxes and retained protected void factors.
/// Existing representational intersections are not expanded: the new
/// positive intersection must be a subset of the previous intersection.
pub(super) fn prove(h: &Head, c: &Value, bounds: (Mm, Mm)) -> Result<Value> {
    if h.candidate.get("spatial_scope_receipt").is_some() {
        return Err(bad(
            "extent edit with an explicit spatial-scope certificate needs a scope-aware successor",
        ));
    }
    let g = graph(&h.cp)?;
    if g["unit_system"] != 4
        || g["metres_per_unit"].as_f64() != Some(1.)
        || !rows(&g["source_omissions"])?.is_empty()
    {
        return Err(bad("world edit needs complete metric graph"));
    }
    let selected = str_key(c, "object_id")?;
    let replacement = Span::checked(q3(bounds.0)?, q3(bounds.1)?)?;
    let mut members = BTreeMap::new();
    for o in rows(&g["objects"])? {
        let id = str_key(o, "id")?;
        let def = str_key(&o["owner"], "id")?;
        if o["owner"]["kind"] != "definition"
            || o["mode"] != "definition_member"
            || o["geometry"]["kind"] != "definition_entity"
            || o["geometry"]["entity"]["kind"] != "body"
        {
            return Err(bad(
                "world edit supports complete rectangular definition leaves only",
            ));
        }
        let body: Value = serde_json::from_str(str_key(&o["geometry"]["entity"], "archive")?)
            .map_err(|_| bad("native world body archive"))?;
        if members.insert(id, (def, local(&body)?)).is_some() {
            return Err(bad("duplicate world object"));
        }
    }
    let mut defs = BTreeMap::new();
    for d in rows(&g["definitions"])? {
        if defs
            .insert(str_key(d, "id")?, rows(&d["members"])?)
            .is_some()
        {
            return Err(bad("duplicate world definition"));
        }
    }
    let mut placed = Vec::new();
    let mut seen = BTreeSet::new();
    let mut seen_objects = BTreeSet::new();
    for i in rows(&g["instances"])? {
        let iid = str_key(i, "id")?;
        let def = str_key(i, "definition")?;
        let tr = translate(i)?;
        for member in defs
            .get(def)
            .ok_or_else(|| bad("world root definition absent"))?
            .iter()
        {
            let oid = member
                .as_str()
                .ok_or_else(|| bad("native world member UUID"))?;
            let (owner, old) = members
                .get(oid)
                .ok_or_else(|| bad("native world member absent"))?;
            if *owner != def || !seen.insert((iid, oid)) {
                return Err(bad("native world membership differs"));
            }
            seen_objects.insert(oid);
            let chosen = oid == selected;
            placed.push(Occ {
                old: old.translate(tr)?,
                new: if chosen {
                    replacement.translate(tr)?
                } else {
                    old.translate(tr)?
                },
                selected: chosen,
                instance: iid.to_owned(),
                object: oid.to_owned(),
            });
        }
    }
    let count = placed.iter().filter(|p| p.selected).count();
    if placed.len() != h.placed
        || placed.len() > 1024
        || count == 0
        || c["occurrence_count"] != count
        || seen_objects.len() != members.len()
    {
        return Err(bad(
            "world occurrence inventory does not match current verified chain",
        ));
    }
    let voids = rows(&h.candidate["world_protected_voids"])?;
    if voids.len() > 4096 {
        return Err(bad("protected world void cap"));
    }
    let mut protected = Vec::new();
    for v in voids {
        // Same factors as verify_world: absolute nominal origin plus size.
        let lo = q3(mm(&v["bounds_mm"]["origin_mm"])?)?;
        let size = q3(mm(&v["bounds_mm"]["size_mm"])?)?;
        protected.push(Span::checked(lo, add3(lo, size)?)?);
    }
    let (mut pairs, mut old_pairs, mut void_pairs, mut old_void_pairs) = (0, 0, 0, 0);
    for (i, a) in placed.iter().enumerate() {
        for b in &placed[i + 1..] {
            if !a.selected && !b.selected {
                continue;
            }
            pairs += 1;
            let old = a.old.positive_intersection(b.old);
            let next = a.new.positive_intersection(b.new);
            if !not_added(old, next) {
                return Err(bad(format!(
                    "resize introduces positive world overlap between actual members {} / {} and {} / {}",
                    a.instance, a.object, b.instance, b.object
                )));
            }
            if next.is_some() {
                old_pairs += 1;
            }
        }
        if a.selected {
            for (j, v) in protected.iter().enumerate() {
                void_pairs += 1;
                let old = a.old.positive_intersection(*v);
                let next = a.new.positive_intersection(*v);
                if !not_added(old, next) {
                    return Err(bad(format!(
                        "resize introduces material in protected world void {j}"
                    )));
                }
                if next.is_some() {
                    old_void_pairs += 1;
                }
            }
        }
    }
    Ok(
        json!({"basis":"actual_factorized_binary64_native_box_and_translation_q_2^-62_m","world_occurrences":placed.len(),"selected_occurrences":count,"affected_body_pairs_checked":pairs,"affected_protected_void_pairs_checked":void_pairs,"protected_voids":protected.len(),"retained_preexisting_positive_body_intersections":old_pairs,"retained_preexisting_positive_void_intersections":old_void_pairs,"no_added_positive_body_or_void_intersection":true,"flattened_world_occurrence_query_verified":false,"structural_verified":false}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn span(a: Mm, b: Mm) -> Span {
        Span::checked(q3(a).unwrap(), q3(b).unwrap()).unwrap()
    }
    #[test]
    fn exact_intersection_not_added_distinguishes_contact_and_prior_overlap() {
        let a = span([0, 0, 0], [1000, 1000, 1000]);
        let b = span([1000, 0, 0], [2000, 1000, 1000]);
        let c = span([0, 0, 0], [1001, 1000, 1000]);
        assert!(not_added(
            a.positive_intersection(b),
            a.positive_intersection(b)
        ));
        assert!(!not_added(
            a.positive_intersection(b),
            c.positive_intersection(b)
        ));
        assert!(not_added(
            c.positive_intersection(b),
            c.positive_intersection(b)
        ));
    }
}
