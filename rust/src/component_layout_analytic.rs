//! Planning only: exact, vertical analytic solids and protected volumes in integer mm.
//! Contact without positive-volume intersection is permitted. No tessellation or
//! AABB substitute for material overlap; this module does not execute native CAD.
use crate::planar_region::{self, PlanarRegion};
use crate::profile_prism::{self, Outline};
use crate::simple_profile::{self, SimpleOutline};
use crate::{
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_INPUT: usize = 512 * 1024;
const LIMIT: i64 = 1_000_000_000;
pub(crate) const MAX_ANALYTIC_BODIES: usize = 2048;
pub(crate) const MAX_ANALYTIC_OCCURRENCES: usize = 2048;
pub(crate) const MAX_ANALYTIC_VOIDS: usize = 1024;
pub(crate) const MAX_NATIVE_COMMANDS_PER_BATCH: usize =
    crate::reference_runner::MAX_NATIVE_KERNEL_BATCH_COMMANDS;
type V3 = [i64; 3];
const AXES: [&str; 3] = ["x", "y", "z"];
pub(crate) const ROUNDED_FOOTPRINT_METHOD:&str="exact_affine_station_and_concentric_radial_separation_for_curved_pairs_and_existing_planar_proofs";

fn default_region_axis() -> usize {
    2
}
fn is_default_region_axis(axis: &usize) -> bool {
    *axis == 2
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AnalyticShape {
    RoundedCornerBandLoft {
        center_mm: [i64; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scale_datum_mm: Option<[i64; 2]>,
        base_mm: i64,
        height_mm: i64,
        inner_radius_mm: i64,
        outer_radius_mm: i64,
        top_inner_radius_mm: i64,
        top_outer_radius_mm: i64,
        quadrant: u8,
    },
    RectangularLoft {
        origin_mm: V3,
        bottom_size_mm: [i64; 2],
        top_offset_mm: [i64; 2],
        top_size_mm: [i64; 2],
        height_mm: i64,
    },
    ProfilePrism {
        origin_mm: V3,
        axis: usize,
        outline_mm: Outline,
        depth_mm: i64,
    },
    SimpleProfilePrism {
        origin_mm: V3,
        axis: usize,
        outline_mm: SimpleOutline,
        depth_mm: i64,
    },
    /// Straight-edge region prism; horizontal is the original default wire form.
    PlanarPlatePrism {
        origin_mm: V3,
        #[serde(
            default = "default_region_axis",
            skip_serializing_if = "is_default_region_axis"
        )]
        axis: usize,
        profile: PlanarRegion,
        depth_mm: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        side_opening: Option<crate::wall_side_opening::SideOpening>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        top_plane_mm: Option<crate::pitched_plate::TopPlane>,
    },
    /// Cardinal profile chart extruded along its signed normal to a source plane.
    ProfileToPlanePrism {
        origin_mm: V3,
        axis: usize,
        direction: i8,
        profile: PlanarRegion,
        target_plane_mm: crate::pitched_plate::TopPlane,
    },
    SlopedColumnPrism {
        origin_mm: V3,
        outline_mm: Outline,
        top_plane_mm: crate::pitched_plate::TopPlane,
        #[serde(
            default,
            skip_serializing_if = "crate::sloped_column::ConstructionMode::is_strict"
        )]
        construction_mode: crate::sloped_column::ConstructionMode,
    },
    RectPrism {
        origin_mm: V3,
        size_mm: V3,
    },
    DiskPrism {
        center_mm: [i64; 2],
        base_mm: i64,
        height_mm: i64,
        radius_mm: i64,
    },
    RingPrism {
        center_mm: [i64; 2],
        base_mm: i64,
        height_mm: i64,
        inner_radius_mm: i64,
        outer_radius_mm: i64,
    },
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Role {
    Pilotis,
    Floor,
    Core,
    Wall,
    FacadeFrame,
    BalconyRail,
    Glazing,
    ColorPanel,
    Roof,
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Basis {
    ExplicitConceptAssumption,
    ReferenceImageEstimate,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Evidence {
    ExplicitConcept,
    DeclaredPhoto { source_id: String, sha256: String },
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Repeat {
    axis: usize,
    count: u8,
    pitch_mm: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    key: String,
    role: Role,
    material: String,
    basis: Basis,
    photo_region_note: String,
    shape: AnalyticShape,
    repeats: Vec<Repeat>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prototype {
    key: String,
    #[serde(default)]
    local_min_mm: V3,
    extent_mm: V3,
    parts: Vec<Part>,
    protected_voids: Vec<AnalyticShape>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Instance {
    key: String,
    prototype: String,
    group: String,
    origin_mm: V3,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Material {
    key: String,
    rgb: [u8; 3],
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    destination: String,
    units: String,
    building_key: String,
    evidence: Evidence,
    materials: Vec<Material>,
    prototypes: Vec<Prototype>,
    instances: Vec<Instance>,
    #[serde(default)]
    world_protected_voids: Vec<AnalyticShape>,
}

fn bad(s: impl Into<String>) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn capped(s: impl Into<String>) -> Fault {
    Fault::new(ErrorCode::LimitExceeded, s)
}
fn key(s: &str) -> bool {
    (1..=16).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn valid_length(x: i64) -> bool {
    (1..=LIMIT).contains(&x)
}
fn bounded(x: i64) -> bool {
    (-LIMIT..=LIMIT).contains(&x)
}

#[derive(Clone, Copy)]
struct Bounds {
    low: V3,
    high: V3,
}

impl Bounds {
    const WORLD: Self = Self {
        low: [-LIMIT; 3],
        high: [LIMIT; 3],
    };
    fn check(low: [i128; 3], high: [i128; 3], allowed: Self, label: &str) -> Result<Self> {
        for i in 0..3 {
            if low[i] < i128::from(allowed.low[i]) || high[i] > i128::from(allowed.high[i]) {
                return Err(bad(format!(
                    "{label}: axis {} actual [{}, {}] mm, expected within [{}, {}] mm",
                    AXES[i], low[i], high[i], allowed.low[i], allowed.high[i]
                )));
            }
        }
        // The allowed bounds are always within the integer-mm world.
        Ok(Self {
            low: low.map(|n| n as i64),
            high: high.map(|n| n as i64),
        })
    }
    fn rect(origin_mm: V3, size_mm: V3, label: &str) -> Result<Self> {
        if let Some(i) = size_mm.iter().position(|&n| !valid_length(n)) {
            return Err(bad(format!(
                "{label}: axis {} size {} mm, expected [1, {LIMIT}] mm",
                AXES[i], size_mm[i]
            )));
        }
        let lo = origin_mm.map(i128::from);
        let hi = std::array::from_fn(|i| lo[i] + i128::from(size_mm[i]));
        Self::check(lo, hi, Self::WORLD, label)
    }
    fn within(self, allowed: Self, label: &str) -> Result<Self> {
        Self::check(
            self.low.map(i128::from),
            self.high.map(i128::from),
            allowed,
            label,
        )
    }
    fn json(self) -> Value {
        json!({"min_mm":self.low,"max_mm":self.high})
    }
}

#[derive(Clone, Copy)]
enum Footprint {
    Rect { lo: [i64; 2], hi: [i64; 2] },
    Annulus { c: [i64; 2], inner: i64, outer: i64 },
}
/// Same positive homothety for both radii; no rounding or independent thickness drift.
pub(crate) fn rounded_band_scale(
    inner: i64,
    outer: i64,
    top_inner: i64,
    top_outer: i64,
    q: u8,
) -> Result<f64> {
    if q > 3
        || ![inner, outer, top_inner, top_outer]
            .into_iter()
            .all(valid_length)
        || inner >= outer
        || top_inner >= top_outer
        || i128::from(inner) * i128::from(top_outer) != i128::from(outer) * i128::from(top_inner)
    {
        return Err(bad("corner band needs two positive concentric radii with one common top scale and quadrant 0..3"));
    }
    let (mut a, mut b) = (outer, top_outer);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    if !((outer / a) as u64).is_power_of_two() {
        return Err(Fault::new(
            ErrorCode::Unsupported,
            "corner band scale must be exactly binary representable; no rounding",
        ));
    }
    Ok(top_outer as f64 / outer as f64)
}
pub(crate) fn rounded_band(shape: AnalyticShape) -> bool {
    matches!(shape, AnalyticShape::RoundedCornerBandLoft { .. })
}

pub(crate) fn moving_rounded_band(shape: AnalyticShape) -> bool {
    matches!(
        shape,
        AnalyticShape::RoundedCornerBandLoft {
            scale_datum_mm: Some(_),
            ..
        }
    )
}
/// The optional datum is shared by all stations of a native homothety. Derived
/// top center is exact integer mm, not a rounded floating-point estimate.
pub(crate) fn rounded_band_top_center(
    center: [i64; 2],
    datum: Option<[i64; 2]>,
    outer: i64,
    top_outer: i64,
) -> Result<[i64; 2]> {
    let d = datum.unwrap_or(center);
    if outer <= 0 || top_outer <= 0 || !center.into_iter().chain(d).all(bounded) {
        return Err(bad("corner band center/datum outside bounded coordinates"));
    }
    let mut top = [0; 2];
    for k in 0..2 {
        let delta = (center[k] as i128 - d[k] as i128) * top_outer as i128;
        if delta % outer as i128 != 0 {
            return Err(Fault::new(
                ErrorCode::Unsupported,
                "derived corner band top center is fractional mm; no rounding",
            ));
        }
        top[k] = i64::try_from(d[k] as i128 + delta / outer as i128)
            .map_err(|_| bad("corner band top center overflow"))?;
    }
    if !top.into_iter().all(bounded) {
        return Err(bad("corner band top center outside bounded coordinates"));
    }
    Ok(top)
}
fn quadrant_xy(center: [i64; 2], r: i64, q: u8) -> ([i128; 2], [i128; 2]) {
    let [x, y] = center.map(i128::from);
    let r = r as i128;
    let (xl, xh) = if q == 0 || q == 3 {
        (x, x + r)
    } else {
        (x - r, x)
    };
    let (yl, yh) = if q <= 1 { (y, y + r) } else { (y - r, y) };
    ([xl, yl], [xh, yh])
}
impl AnalyticShape {
    pub(crate) fn nominal_bounds(self) -> Result<[[i64; 3]; 2]> {
        let b = self.bounds("floor material shape")?;
        Ok([b.low, b.high])
    }
    fn bounds(self, label: &str) -> Result<Bounds> {
        match self {
            Self::RoundedCornerBandLoft {
                center_mm,
                scale_datum_mm,
                base_mm,
                height_mm,
                inner_radius_mm,
                outer_radius_mm,
                top_inner_radius_mm,
                top_outer_radius_mm,
                quadrant,
            } => {
                rounded_band_scale(
                    inner_radius_mm,
                    outer_radius_mm,
                    top_inner_radius_mm,
                    top_outer_radius_mm,
                    quadrant,
                ).map_err(|e|Fault::new(e.code,format!("{label}: requested radii bottom [{inner_radius_mm},{outer_radius_mm}] top [{top_inner_radius_mm},{top_outer_radius_mm}] mm; {}",e.message)))?;
                let top = rounded_band_top_center(
                    center_mm,
                    scale_datum_mm,
                    outer_radius_mm,
                    top_outer_radius_mm,
                )?;
                if !valid_length(height_mm) {
                    return Err(bad("corner band height must be positive and bounded"));
                }
                let (lo0, hi0) = quadrant_xy(center_mm, outer_radius_mm, quadrant);
                let (lo1, hi1) = quadrant_xy(top, top_outer_radius_mm, quadrant);
                Bounds::check(
                    [lo0[0].min(lo1[0]), lo0[1].min(lo1[1]), base_mm as i128],
                    [
                        hi0[0].max(hi1[0]),
                        hi0[1].max(hi1[1]),
                        base_mm as i128 + height_mm as i128,
                    ],
                    Bounds::WORLD,
                    label,
                )
            }
            Self::RectangularLoft {
                origin_mm,
                bottom_size_mm,
                top_offset_mm,
                top_size_mm,
                height_mm,
            } => {
                let (lo, hi) = profile_prism::bounds(&profile_prism::rectangular_loft(
                    origin_mm,
                    bottom_size_mm,
                    top_offset_mm,
                    top_size_mm,
                    height_mm,
                )?);
                Bounds::check(lo, hi, Bounds::WORLD, label)
            }
            Self::ProfilePrism {
                origin_mm,
                axis,
                outline_mm,
                depth_mm,
            } => {
                let vertices = profile_prism::vertices(origin_mm, axis, outline_mm, depth_mm)?;
                let (lo, hi) = profile_prism::bounds(&vertices);
                Bounds::check(lo, hi, Bounds::WORLD, label)
            }
            Self::SimpleProfilePrism {
                origin_mm,
                axis,
                outline_mm,
                depth_mm,
            } => {
                let vs = simple_profile::vertices(origin_mm, axis, outline_mm.slice(), depth_mm)?;
                let (lo, hi) = profile_prism::bounds(&vs);
                Bounds::check(lo, hi, Bounds::WORLD, label)
            }
            Self::PlanarPlatePrism {
                origin_mm,
                axis,
                profile,
                depth_mm,
                side_opening,
                top_plane_mm,
            } => {
                if let Some(p) = top_plane_mm {
                    if axis != 2 || side_opening.is_some() {
                        return Err(bad(
                            "pitched plate uses XY footprint and no wall side aperture",
                        ));
                    }
                    let (lo, hi) = crate::pitched_plate::bounds(origin_mm, profile, p, depth_mm)?;
                    return Bounds::check(lo, hi, Bounds::WORLD, label);
                }
                if let Some(o) = side_opening {
                    crate::wall_side_opening::validate(axis, profile, depth_mm, o)?;
                }
                let vs = simple_profile::vertices(origin_mm, axis, profile.ring(0), depth_mm)?;
                let (lo, hi) = profile_prism::bounds(&vs);
                Bounds::check(lo, hi, Bounds::WORLD, label)
            }
            Self::ProfileToPlanePrism {
                origin_mm,
                axis,
                direction,
                profile,
                target_plane_mm,
            } => {
                let (lo, hi) = crate::profile_to_plane::bounds(
                    origin_mm,
                    axis,
                    direction,
                    profile,
                    target_plane_mm,
                )?;
                Bounds::check(lo, hi, Bounds::WORLD, label)
            }
            Self::SlopedColumnPrism {
                origin_mm,
                outline_mm,
                top_plane_mm,
                ..
            } => {
                let (lo, hi) = crate::sloped_column::bounds(origin_mm, outline_mm, top_plane_mm)?;
                Bounds::check(lo, hi, Bounds::WORLD, label)
            }
            Self::RectPrism { origin_mm, size_mm } => Bounds::rect(origin_mm, size_mm, label),
            Self::DiskPrism {
                center_mm,
                base_mm,
                height_mm,
                radius_mm,
            } => circle_bounds(center_mm, base_mm, height_mm, 0, radius_mm, label),
            Self::RingPrism {
                center_mm,
                base_mm,
                height_mm,
                inner_radius_mm,
                outer_radius_mm,
            } => {
                if !valid_length(inner_radius_mm) {
                    return Err(bad(format!(
                        "{label}: inner radius must be positive; use disk_prism for no hole"
                    )));
                }
                circle_bounds(
                    center_mm,
                    base_mm,
                    height_mm,
                    inner_radius_mm,
                    outer_radius_mm,
                    label,
                )
            }
        }
    }
    fn footprint(self, b: Bounds) -> Footprint {
        match self {
            Self::RoundedCornerBandLoft { .. }
            | Self::ProfilePrism { .. }
            | Self::SimpleProfilePrism { .. }
            | Self::ProfileToPlanePrism { .. }
            | Self::SlopedColumnPrism { .. }
            | Self::PlanarPlatePrism { .. }
            | Self::RectangularLoft { .. } => {
                unreachable!("profile/loft uses separate intersection proof")
            }
            Self::RectPrism { .. } => Footprint::Rect {
                lo: [b.low[0], b.low[1]],
                hi: [b.high[0], b.high[1]],
            },
            Self::DiskPrism {
                center_mm,
                radius_mm,
                ..
            } => Footprint::Annulus {
                c: center_mm,
                inner: 0,
                outer: radius_mm,
            },
            Self::RingPrism {
                center_mm,
                inner_radius_mm,
                outer_radius_mm,
                ..
            } => Footprint::Annulus {
                c: center_mm,
                inner: inner_radius_mm,
                outer: outer_radius_mm,
            },
        }
    }
    fn move_checked(self, delta: V3, label: &str) -> Result<(Self, Bounds)> {
        let add = |a: i64, k: usize| {
            a.checked_add(delta[k])
                .ok_or_else(|| bad(format!("{label}: axis {} translation overflow", AXES[k])))
        };
        let next = match self {
            Self::RoundedCornerBandLoft {
                center_mm,
                scale_datum_mm,
                base_mm,
                height_mm,
                inner_radius_mm,
                outer_radius_mm,
                top_inner_radius_mm,
                top_outer_radius_mm,
                quadrant,
            } => Self::RoundedCornerBandLoft {
                center_mm: [add(center_mm[0], 0)?, add(center_mm[1], 1)?],
                scale_datum_mm: match scale_datum_mm {
                    Some([x, y]) => Some([add(x, 0)?, add(y, 1)?]),
                    None => None,
                },
                base_mm: add(base_mm, 2)?,
                height_mm,
                inner_radius_mm,
                outer_radius_mm,
                top_inner_radius_mm,
                top_outer_radius_mm,
                quadrant,
            },
            Self::RectangularLoft {
                origin_mm,
                bottom_size_mm,
                top_offset_mm,
                top_size_mm,
                height_mm,
            } => Self::RectangularLoft {
                origin_mm: [
                    add(origin_mm[0], 0)?,
                    add(origin_mm[1], 1)?,
                    add(origin_mm[2], 2)?,
                ],
                bottom_size_mm,
                top_offset_mm,
                top_size_mm,
                height_mm,
            },
            Self::ProfilePrism {
                origin_mm,
                axis,
                outline_mm,
                depth_mm,
            } => Self::ProfilePrism {
                origin_mm: [
                    add(origin_mm[0], 0)?,
                    add(origin_mm[1], 1)?,
                    add(origin_mm[2], 2)?,
                ],
                axis,
                outline_mm,
                depth_mm,
            },
            Self::SimpleProfilePrism {
                origin_mm,
                axis,
                outline_mm,
                depth_mm,
            } => Self::SimpleProfilePrism {
                origin_mm: [
                    add(origin_mm[0], 0)?,
                    add(origin_mm[1], 1)?,
                    add(origin_mm[2], 2)?,
                ],
                axis,
                outline_mm,
                depth_mm,
            },
            Self::PlanarPlatePrism {
                origin_mm,
                axis,
                profile,
                depth_mm,
                side_opening,
                top_plane_mm,
            } => Self::PlanarPlatePrism {
                origin_mm: [
                    add(origin_mm[0], 0)?,
                    add(origin_mm[1], 1)?,
                    add(origin_mm[2], 2)?,
                ],
                axis,
                profile,
                depth_mm,
                side_opening,
                top_plane_mm,
            },
            Self::ProfileToPlanePrism {
                origin_mm,
                axis,
                direction,
                profile,
                target_plane_mm,
            } => Self::ProfileToPlanePrism {
                origin_mm: [
                    add(origin_mm[0], 0)?,
                    add(origin_mm[1], 1)?,
                    add(origin_mm[2], 2)?,
                ],
                axis,
                direction,
                profile,
                target_plane_mm,
            },
            Self::SlopedColumnPrism {
                origin_mm,
                outline_mm,
                top_plane_mm,
                construction_mode,
            } => Self::SlopedColumnPrism {
                origin_mm: [
                    add(origin_mm[0], 0)?,
                    add(origin_mm[1], 1)?,
                    add(origin_mm[2], 2)?,
                ],
                outline_mm,
                top_plane_mm,
                construction_mode,
            },
            Self::RectPrism { origin_mm, size_mm } => Self::RectPrism {
                origin_mm: [
                    add(origin_mm[0], 0)?,
                    add(origin_mm[1], 1)?,
                    add(origin_mm[2], 2)?,
                ],
                size_mm,
            },
            Self::DiskPrism {
                center_mm,
                base_mm,
                height_mm,
                radius_mm,
            } => Self::DiskPrism {
                center_mm: [add(center_mm[0], 0)?, add(center_mm[1], 1)?],
                base_mm: add(base_mm, 2)?,
                height_mm,
                radius_mm,
            },
            Self::RingPrism {
                center_mm,
                base_mm,
                height_mm,
                inner_radius_mm,
                outer_radius_mm,
            } => Self::RingPrism {
                center_mm: [add(center_mm[0], 0)?, add(center_mm[1], 1)?],
                base_mm: add(base_mm, 2)?,
                height_mm,
                inner_radius_mm,
                outer_radius_mm,
            },
        };
        Ok((next, next.bounds(label)?))
    }
}

/// Translate an already bounded, representable analytical shape, returning only
/// the exact validated world parameters. Both the source and result are checked.
pub(crate) fn translate_shape(shape: AnalyticShape, delta: V3) -> Result<AnalyticShape> {
    shape.bounds("source analytical shape")?;
    checked_point(delta, "analytical translation")?;
    Ok(shape.move_checked(delta, "translated analytical shape")?.0)
}

/// Verify a strictly positive-volume material intersection. Invalid parameters
/// are errors, not a non-intersection certificate.
pub(crate) fn shapes_overlap(a: AnalyticShape, b: AnalyticShape) -> Result<bool> {
    let x = a.bounds("first analytical shape")?;
    let y = b.bounds("second analytical shape")?;
    overlap_checked(a, x, b, y)
}

fn overlap_checked(a: AnalyticShape, x: Bounds, b: AnalyticShape, y: Bounds) -> Result<bool> {
    if (0..3).any(|i| x.low[i].max(y.low[i]) >= x.high[i].min(y.high[i])) {
        return Ok(false);
    }
    for (s, sb, o, ob) in [(a, x, b, y), (b, y, a, x)] {
        if let AnalyticShape::ProfileToPlanePrism {
            origin_mm,
            axis,
            direction,
            profile,
            target_plane_mm,
        } = s
        {
            let (top, bottom) = crate::profile_to_plane::interval(
                origin_mm,
                axis,
                direction,
                profile,
                target_plane_mm,
            )?;
            let chart_origin =
                crate::profile_to_plane::chart(origin_mm, profile_prism::axes(axis)?);
            return affine_overlap(
                axis,
                profile.world_rings(chart_origin),
                top,
                bottom,
                sb,
                o,
                ob,
            );
        }
    }
    if let AnalyticShape::SlopedColumnPrism {
        origin_mm,
        outline_mm,
        top_plane_mm,
        ..
    } = a
    {
        return affine_overlap(
            2,
            planar_region::outer_world(outline_mm.slice(), origin_mm),
            crate::pitched_plate::Height::from_points(top_plane_mm, origin_mm)?,
            crate::pitched_plate::Height::constant(origin_mm[2]),
            x,
            b,
            y,
        );
    }
    if let AnalyticShape::SlopedColumnPrism {
        origin_mm,
        outline_mm,
        top_plane_mm,
        ..
    } = b
    {
        return affine_overlap(
            2,
            planar_region::outer_world(outline_mm.slice(), origin_mm),
            crate::pitched_plate::Height::from_points(top_plane_mm, origin_mm)?,
            crate::pitched_plate::Height::constant(origin_mm[2]),
            y,
            a,
            x,
        );
    }
    if let AnalyticShape::PlanarPlatePrism {
        origin_mm,
        profile,
        depth_mm,
        top_plane_mm: Some(p),
        ..
    } = a
    {
        return pitched_overlap(origin_mm, profile, depth_mm, p, x, b, y);
    }
    if let AnalyticShape::PlanarPlatePrism {
        origin_mm,
        profile,
        depth_mm,
        top_plane_mm: Some(p),
        ..
    } = b
    {
        return pitched_overlap(origin_mm, profile, depth_mm, p, y, a, x);
    }
    if let AnalyticShape::PlanarPlatePrism {
        origin_mm,
        axis,
        profile,
        depth_mm,
        side_opening: Some(o),
        ..
    } = a
    {
        return side_overlap(origin_mm, axis, profile, depth_mm, o, x, b, y);
    }
    if let AnalyticShape::PlanarPlatePrism {
        origin_mm,
        axis,
        profile,
        depth_mm,
        side_opening: Some(o),
        ..
    } = b
    {
        return side_overlap(origin_mm, axis, profile, depth_mm, o, y, a, x);
    }
    if let AnalyticShape::PlanarPlatePrism {
        origin_mm,
        axis,
        profile,
        depth_mm,
        side_opening,
        ..
    } = a
    {
        if let Some(o) = side_opening {
            return side_overlap(origin_mm, axis, profile, depth_mm, o, x, b, y);
        }
        return plate_overlap(origin_mm, axis, profile, depth_mm, x, b, y);
    }
    if let AnalyticShape::PlanarPlatePrism {
        origin_mm,
        axis,
        profile,
        depth_mm,
        side_opening,
        ..
    } = b
    {
        if let Some(o) = side_opening {
            return side_overlap(origin_mm, axis, profile, depth_mm, o, y, a, x);
        }
        return plate_overlap(origin_mm, axis, profile, depth_mm, y, a, x);
    }
    // The analytic quarter-annulus control hull is fully within the exact
    // quadrant/station envelope above. A separating coordinate plane proves
    // no positive-volume intersection. Overlapping envelopes prove nothing.
    if rounded_band(a) || rounded_band(b) {
        // A moving corner and a tangent planar member can overlap static world
        // envelopes while separated by a single plane sloping in Z. Compare
        // exact affine station boundaries at both overlap endpoints.
        if linear_station_separated(a, x, b, y)? {
            return Ok(false);
        }
        if let Some(overlap) = concentric_band_overlap(a, b)? {
            return Ok(overlap);
        }
        return Err(Fault::new(ErrorCode::Unsupported,"rounded corner band pair lacks a certified separating coordinate plane; no curved boolean inferred"));
    }
    if matches!(a, AnalyticShape::SimpleProfilePrism { .. })
        || matches!(b, AnalyticShape::SimpleProfilePrism { .. })
    {
        let pieces = |s, bb: Bounds| -> Result<Vec<Vec<[i128; 3]>>> {
            match s {
                AnalyticShape::SimpleProfilePrism {
                    origin_mm,
                    axis,
                    outline_mm,
                    depth_mm,
                } => simple_profile::pieces(origin_mm, axis, outline_mm, depth_mm),
                AnalyticShape::ProfilePrism {
                    origin_mm,
                    axis,
                    outline_mm,
                    depth_mm,
                } => Ok(vec![profile_prism::vertices(
                    origin_mm, axis, outline_mm, depth_mm,
                )?]),
                AnalyticShape::RectangularLoft {
                    origin_mm,
                    bottom_size_mm,
                    top_offset_mm,
                    top_size_mm,
                    height_mm,
                } => Ok(vec![profile_prism::rectangular_loft(
                    origin_mm,
                    bottom_size_mm,
                    top_offset_mm,
                    top_size_mm,
                    height_mm,
                )?]),
                AnalyticShape::RectPrism { .. } => Ok(vec![profile_prism::rect(bb.low, bb.high)]),
                _ => Err(Fault::new(
                    ErrorCode::Unsupported,
                    "simple profile/round material overlap is not admitted when bounds overlap",
                )),
            }
        };
        return Ok(simple_profile::positive_overlap(
            &pieces(a, x)?,
            &pieces(b, y)?,
        ));
    }
    let profile = |s| {
        matches!(
            s,
            AnalyticShape::ProfilePrism { .. }
                | AnalyticShape::SimpleProfilePrism { .. }
                | AnalyticShape::ProfileToPlanePrism { .. }
                | AnalyticShape::SlopedColumnPrism { .. }
                | AnalyticShape::PlanarPlatePrism { .. }
                | AnalyticShape::RectangularLoft { .. }
        )
    };
    if profile(a) || profile(b) {
        let verts = |s, bb: Bounds| match s {
            AnalyticShape::RectangularLoft {
                origin_mm,
                bottom_size_mm,
                top_offset_mm,
                top_size_mm,
                height_mm,
            } => profile_prism::rectangular_loft(
                origin_mm,
                bottom_size_mm,
                top_offset_mm,
                top_size_mm,
                height_mm,
            ),
            AnalyticShape::ProfilePrism {
                origin_mm,
                axis,
                outline_mm,
                depth_mm,
            } => profile_prism::vertices(origin_mm, axis, outline_mm, depth_mm),
            AnalyticShape::RectPrism { .. } => Ok(profile_prism::rect(bb.low, bb.high)),
            _ => Err(Fault::new(
                ErrorCode::Unsupported,
                "profile/round material intersection not admitted when bounds overlap",
            )),
        };
        return Ok(profile_prism::overlap(&verts(a, x)?, &verts(b, y)?));
    }
    Ok(footprint_overlap(a.footprint(x), b.footprint(y)))
}

// Pitched roof occupies an affine vertical interval over its exact XY region.
// Adjacent slope polygons may meet at a ridge without material intersection.
fn pitched_overlap(
    origin: V3,
    profile: PlanarRegion,
    depth: i64,
    p: crate::pitched_plate::TopPlane,
    x: Bounds,
    other: AnalyticShape,
    y: Bounds,
) -> Result<bool> {
    use crate::pitched_plate::Height;
    let rings = profile.world_rings(origin);
    let top = Height::from_points(p, origin)?;
    affine_overlap(2, rings, top, top.lower(depth), x, other, y)
}
fn affine_overlap(
    axis: usize,
    rings: Vec<Vec<[i64; 2]>>,
    top: crate::pitched_plate::Height,
    bottom: crate::pitched_plate::Height,
    x: Bounds,
    other: AnalyticShape,
    y: Bounds,
) -> Result<bool> {
    use crate::pitched_plate::{ordered, Height};
    let axes = profile_prism::axes(axis)?;
    let chart = |v| crate::profile_to_plane::chart(v, axes);
    let yl = chart(y.low);
    let yh = chart(y.high);
    let mut exact = true;
    let (r, ot, ob) = match other {
        AnalyticShape::ProfileToPlanePrism {
            origin_mm,
            axis: other_axis,
            direction,
            profile,
            target_plane_mm,
        } if other_axis == axis => {
            let (t, b) = crate::profile_to_plane::interval(
                origin_mm,
                axis,
                direction,
                profile,
                target_plane_mm,
            )?;
            (profile.world_rings(chart(origin_mm)), t, b)
        }

        AnalyticShape::SlopedColumnPrism {
            origin_mm,
            outline_mm,
            top_plane_mm,
            ..
        } if axis == 2 => (
            planar_region::outer_world(outline_mm.slice(), origin_mm),
            Height::from_points(top_plane_mm, origin_mm)?,
            Height::constant(origin_mm[2]),
        ),
        AnalyticShape::PlanarPlatePrism {
            origin_mm,
            axis: 2,
            profile,
            depth_mm,
            top_plane_mm: Some(p),
            ..
        } if axis == 2 => {
            let t = Height::from_points(p, origin_mm)?;
            (profile.world_rings(origin_mm), t, t.lower(depth_mm))
        }
        AnalyticShape::PlanarPlatePrism {
            origin_mm,
            axis: other_axis,
            profile,
            side_opening,
            top_plane_mm: None,
            ..
        } if other_axis == axis => {
            exact = side_opening.is_none();
            (
                profile.world_rings(chart(origin_mm)),
                Height::constant(yh[2]),
                Height::constant(yl[2]),
            )
        }
        AnalyticShape::SimpleProfilePrism {
            origin_mm,
            axis: other_axis,
            outline_mm,
            ..
        } if other_axis == axis => (
            planar_region::outer_world(outline_mm.slice(), chart(origin_mm)),
            Height::constant(yh[2]),
            Height::constant(yl[2]),
        ),
        AnalyticShape::ProfilePrism {
            origin_mm,
            axis: other_axis,
            outline_mm,
            ..
        } if other_axis == axis => (
            planar_region::outer_world(outline_mm.slice(), chart(origin_mm)),
            Height::constant(yh[2]),
            Height::constant(yl[2]),
        ),
        AnalyticShape::RectPrism { .. } => (
            planar_region::rect([yl[0], yl[1]], [yh[0], yh[1]]),
            Height::constant(yh[2]),
            Height::constant(yl[2]),
        ),
        _ => {
            exact = false;
            (
                planar_region::rect([yl[0], yl[1]], [yh[0], yh[1]]),
                Height::constant(yh[2]),
                Height::constant(yl[2]),
            )
        }
    };
    if !planar_region::positive_overlap(&rings, &r) {
        return Ok(false);
    }
    let xl = chart(x.low);
    let xh = chart(x.high);
    let lo = std::array::from_fn(|i| xl[i].max(yl[i]));
    let hi = std::array::from_fn(|i| xh[i].min(yh[i]));
    if ordered(top, ob, lo, hi, false)? || ordered(ot, bottom, lo, hi, false)? {
        return Ok(false);
    }
    if exact && ordered(bottom, ot, lo, hi, true)? && ordered(ob, top, lo, hi, true)? {
        return Ok(true);
    }
    Err(Fault::new(ErrorCode::Unsupported,"pitched plate mixed intersection is not certified over the shared footprint; retain separate exact slope/adjacent member boundaries"))
}

// A side aperture removes an exact rectangular through-volume. Certify fully
// contained fills; otherwise use the stock proof if the overlap misses the hole.
// Never label an ambiguous mixed intersection as a collision-free result.
fn side_overlap(
    origin: V3,
    axis: usize,
    profile: PlanarRegion,
    depth: i64,
    o: crate::wall_side_opening::SideOpening,
    x: Bounds,
    other: AnalyticShape,
    y: Bounds,
) -> Result<bool> {
    let lo: V3 = std::array::from_fn(|i| origin[i] + o.origin_mm[i]);
    let hi: V3 = std::array::from_fn(|i| lo[i] + o.size_mm[i]);
    let il: V3 = std::array::from_fn(|i| x.low[i].max(y.low[i]));
    let ih: V3 = std::array::from_fn(|i| x.high[i].min(y.high[i]));
    if (0..3).all(|i| lo[i] <= il[i] && hi[i] >= ih[i]) {
        return Ok(false);
    }
    let overlap = plate_overlap(origin, axis, profile, depth, x, other, y)?;
    if !overlap || (0..3).any(|i| lo[i].max(il[i]) >= hi[i].min(ih[i])) {
        return Ok(overlap);
    }
    Err(Fault::new(ErrorCode::Unsupported,"mixed material intersection crosses a side aperture; use separate exact fill members inside the opening"))
}

/// Exact material intersection for parallel polygon regions, plus ordinary
/// boxes. For mixed axes use actual conservative projection first, then the
/// existing convex/concave volume proof when no hole might hide intersection.
fn plate_overlap(
    origin: V3,
    axis: usize,
    region: PlanarRegion,
    depth: i64,
    x: Bounds,
    other: AnalyticShape,
    y: Bounds,
) -> Result<bool> {
    let [u, v, _] = profile_prism::axes(axis)?;
    let project_origin = |o: V3| [o[u], o[v], 0];
    let rings = region.world_rings(project_origin(origin));
    let projected_rect = || planar_region::rect([y.low[u], y.low[v]], [y.high[u], y.high[v]]);
    let parallel = match other {
        AnalyticShape::PlanarPlatePrism {
            origin_mm,
            axis: a,
            profile,
            ..
        } if a == axis => Some(profile.world_rings(project_origin(origin_mm))),
        AnalyticShape::SimpleProfilePrism {
            origin_mm,
            axis: a,
            outline_mm,
            ..
        } if a == axis => Some(planar_region::outer_world(
            outline_mm.slice(),
            project_origin(origin_mm),
        )),
        AnalyticShape::ProfilePrism {
            origin_mm,
            axis: a,
            outline_mm,
            ..
        } if a == axis => Some(planar_region::outer_world(
            outline_mm.slice(),
            project_origin(origin_mm),
        )),
        AnalyticShape::RectPrism { .. } => Some(projected_rect()),
        _ => None,
    };
    if let Some(r) = parallel {
        return Ok(planar_region::positive_overlap(&rings, &r));
    }
    let projection = projected_rect();
    if !planar_region::positive_overlap(&rings, &projection) {
        return Ok(false);
    }
    let hole_possible = rings[1..].iter().any(|r| {
        planar_region::positive_overlap(&planar_region::outer_world(r, [0, 0, 0]), &projection)
    });
    let simple = AnalyticShape::SimpleProfilePrism {
        origin_mm: origin,
        axis,
        outline_mm: SimpleOutline::try_from(region.ring(0).to_vec()).map_err(bad)?,
        depth_mm: depth,
    };
    let outer = overlap_checked(simple, x, other, y)?;
    if !outer || !hole_possible {
        return Ok(outer);
    }
    Err(Fault::new(ErrorCode::Unsupported,"mixed analytic shape crosses the profile's hole projection; no exact material intersection proof yet"))
} // Return [lo,hi] XY envelope at lower and upper stations. Non-loft
  // shapes use their already conservative full constant enclosure.
fn endpoint_xy(s: AnalyticShape, b: Bounds) -> Result<[[[i128; 2]; 2]; 2]> {
    let r = match s {
        AnalyticShape::RoundedCornerBandLoft {
            center_mm,
            scale_datum_mm,
            outer_radius_mm,
            top_outer_radius_mm,
            quadrant,
            ..
        } => {
            let top = rounded_band_top_center(
                center_mm,
                scale_datum_mm,
                outer_radius_mm,
                top_outer_radius_mm,
            )?;
            let (a, c) = quadrant_xy(center_mm, outer_radius_mm, quadrant);
            let (d, e) = quadrant_xy(top, top_outer_radius_mm, quadrant);
            [[a, c], [d, e]]
        }
        AnalyticShape::RectangularLoft {
            origin_mm,
            bottom_size_mm,
            top_offset_mm,
            top_size_mm,
            ..
        } => {
            let l = [origin_mm[0] as i128, origin_mm[1] as i128];
            let u = std::array::from_fn(|k| l[k] + top_offset_mm[k] as i128);
            [
                [l, std::array::from_fn(|k| l[k] + bottom_size_mm[k] as i128)],
                [u, std::array::from_fn(|k| u[k] + top_size_mm[k] as i128)],
            ]
        }
        _ => {
            let e = [
                [b.low[0] as i128, b.low[1] as i128],
                [b.high[0] as i128, b.high[1] as i128],
            ];
            [e, e]
        }
    };
    Ok(r)
}
fn linear_station_separated(
    a: AnalyticShape,
    x: Bounds,
    b: AnalyticShape,
    y: Bounds,
) -> Result<bool> {
    let lo = x.low[2].max(y.low[2]) as i128;
    let hi = x.high[2].min(y.high[2]) as i128;
    if lo >= hi {
        return Ok(true);
    }
    let (aa, bb) = (endpoint_xy(a, x)?, endpoint_xy(b, y)?);
    let (hx, hy) = (
        (x.high[2] - x.low[2]) as i128,
        (y.high[2] - y.low[2]) as i128,
    );
    let at = |v: [[[i128; 2]; 2]; 2], base: i64, h: i128, z: i128, side: usize, axis: usize| {
        let t = z - base as i128;
        v[0][side][axis] * (h - t) + v[1][side][axis] * t
    };
    // All positions within ±1e9 mm and heights within 2e9 mm, so exact
    // numerator cross-products are safely within i128.
    for axis in 0..2 {
        if [lo, hi].iter().all(|&z| {
            at(aa, x.low[2], hx, z, 1, axis) * hy <= at(bb, y.low[2], hy, z, 0, axis) * hx
        }) || [lo, hi].iter().all(|&z| {
            at(bb, y.low[2], hy, z, 1, axis) * hx <= at(aa, x.low[2], hx, z, 0, axis) * hy
        }) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Same two affine center stations, same positive height, arbitrary admitted
/// radii. Different quadrants have disjoint interior. In one quadrant their
/// radial material intervals must overlap at some interior Z; no sampling.
fn concentric_band_overlap(a: AnalyticShape, b: AnalyticShape) -> Result<Option<bool>> {
    let unpack = |s| -> Result<Option<([i64; 2], [i64; 2], i64, i64, [i64; 2], [i64; 2], u8)>> {
        let AnalyticShape::RoundedCornerBandLoft {
            center_mm,
            scale_datum_mm,
            base_mm,
            height_mm,
            inner_radius_mm,
            outer_radius_mm,
            top_inner_radius_mm,
            top_outer_radius_mm,
            quadrant,
        } = s
        else {
            return Ok(None);
        };
        Ok(Some((
            center_mm,
            rounded_band_top_center(
                center_mm,
                scale_datum_mm,
                outer_radius_mm,
                top_outer_radius_mm,
            )?,
            base_mm,
            height_mm,
            [inner_radius_mm, top_inner_radius_mm],
            [outer_radius_mm, top_outer_radius_mm],
            quadrant,
        )))
    };
    let (Some((ac, at, az, ah, ai, ao, aq)), Some((bc, bt, bz, bh, bi, bo, bq))) =
        (unpack(a)?, unpack(b)?)
    else {
        return Ok(None);
    };
    if (ac, at, az, ah) != (bc, bt, bz, bh) {
        return Ok(None);
    };
    if aq != bq {
        return Ok(Some(false));
    }
    // Intersection of the open solution intervals of two linear inequalities.
    // Fractions are nonnegative and bounded by 2e9: cross products fit i128.
    let mut lower = (0i128, 1i128);
    let mut upper = (1i128, 1i128);
    let lt = |a: (i128, i128), b: (i128, i128)| a.0 * b.1 < b.0 * a.1;
    for (p, q) in [(ao, bi), (bo, ai)] {
        let [u, v] = std::array::from_fn::<_, 2, _>(|j| p[j] as i128 - q[j] as i128);
        match (u > 0, v > 0) {
            (false, false) => return Ok(Some(false)),
            (true, true) => {}
            (false, true) => {
                let bound = (-u, v - u);
                if lt(lower, bound) {
                    lower = bound;
                }
            }
            (true, false) => {
                let bound = (u, u - v);
                if lt(bound, upper) {
                    upper = bound;
                }
            }
        }
    }
    Ok(Some(lt(lower, upper)))
}

fn circle_bounds(
    c: [i64; 2],
    base: i64,
    h: i64,
    inner: i64,
    outer: i64,
    label: &str,
) -> Result<Bounds> {
    if !valid_length(h) || !valid_length(outer) || inner < 0 || inner >= outer {
        return Err(bad(format!(
            "{label}: expected positive z height and 0 <= inner radius < outer radius <= {LIMIT} mm"
        )));
    }
    let x = i128::from(c[0]);
    let y = i128::from(c[1]);
    let z = i128::from(base);
    let r = i128::from(outer);
    Bounds::check(
        [x - r, y - r, z],
        [x + r, y + r, z + i128::from(h)],
        Bounds::WORLD,
        label,
    )
}

fn sq(x: i128) -> i128 {
    x * x
}
fn sq_dist(a: [i64; 2], b: [i64; 2]) -> i128 {
    (0..2)
        .map(|i| sq(i128::from(a[i]) - i128::from(b[i])))
        .sum()
}
fn footprint_overlap(a: Footprint, b: Footprint) -> bool {
    match (a, b) {
        (Footprint::Rect { lo: a, hi: b }, Footprint::Rect { lo: c, hi: d }) => {
            (0..2).all(|i| a[i].max(c[i]) < b[i].min(d[i]))
        }
        (Footprint::Rect { lo, hi }, Footprint::Annulus { c, inner, outer })
        | (Footprint::Annulus { c, inner, outer }, Footprint::Rect { lo, hi }) => {
            let closest = std::array::from_fn(|i| c[i].clamp(lo[i], hi[i]));
            // Across a closed rectangle, the radial range runs from this
            // closest distance to its farthest corner, continuously.
            let far_sq: i128 = (0..2)
                .map(|i| {
                    let x = i128::from(c[i]);
                    sq(x - i128::from(lo[i])).max(sq(x - i128::from(hi[i])))
                })
                .sum();
            sq_dist(c, closest) < sq(i128::from(outer)) && far_sq > sq(i128::from(inner))
        }
        (
            Footprint::Annulus {
                c: a,
                inner: ai,
                outer: ao,
            },
            Footprint::Annulus {
                c: b,
                inner: bi,
                outer: bo,
            },
        ) => {
            let d = sq_dist(a, b);
            let beyond = |difference: i64| difference < 0 || d > sq(i128::from(difference));
            // All three radial intervals must share a strict triangle:
            // d < ao+bo, and d+ao > bi, d+bo > ai. For d=0 the last
            // two inequalities reduce to strict overlap of radial intervals.
            d < sq(i128::from(ao) + i128::from(bo)) && beyond(bi - ao) && beyond(ai - bo)
        }
    }
}
#[derive(Clone)]
struct Placed {
    label: String,
    shape: AnalyticShape,
    bounds: Bounds,
}
impl Placed {
    fn overlaps(&self, other: &Self) -> Result<bool> {
        overlap_checked(self.shape,self.bounds,other.shape,other.bounds).map_err(|e| {
            let describe=|p:&Placed| {
                let station=endpoint_xy(p.shape,p.bounds).ok();
                match p.shape {
                    AnalyticShape::RoundedCornerBandLoft{inner_radius_mm,outer_radius_mm,top_inner_radius_mm,top_outer_radius_mm,quadrant,center_mm,scale_datum_mm,..}=>format!("{} center {:?} datum {:?} quadrant {} radii [{},{}]->[{},{}] mm z={:?} endpoint_xy={:?}",p.label,center_mm,scale_datum_mm,quadrant,inner_radius_mm,outer_radius_mm,top_inner_radius_mm,top_outer_radius_mm,[p.bounds.low[2],p.bounds.high[2]],station),
                    _=>format!("{} z={:?} endpoint_xy={:?}",p.label,[p.bounds.low[2],p.bounds.high[2]],station)
                }
            };
            Fault::new(e.code,format!("{}; pair: {} with {}",e.message,describe(self),describe(other)))
        })
    }
}

struct Seed {
    stage: V3,
    local_min: V3,
    parts: Vec<(String, String, AnalyticShape)>,
    voids: Vec<AnalyticShape>,
}

fn checked_point(a: V3, label: &str) -> Result<V3> {
    if let Some(i) = a.iter().position(|&q| !bounded(q)) {
        return Err(bad(format!(
            "{label}: axis {} coordinate {} mm, expected within [{}, {LIMIT}] mm",
            AXES[i], a[i], -LIMIT
        )));
    }
    Ok(a)
}
fn repeat_offsets(part: &Part, max: usize, label: &str) -> Result<Vec<V3>> {
    let mut repeats = part.repeats.clone();
    repeats.sort_by_key(|r| r.axis);
    if repeats.len() > 2
        || repeats.windows(2).any(|w| w[0].axis == w[1].axis)
        || repeats.iter().any(|r| {
            r.axis > 2 || !(2..=32).contains(&r.count) || (!bounded(r.pitch_mm) || r.pitch_mm == 0)
        })
    {
        return Err(bad(format!(
            "{label}: invalid independent signed nonzero orthogonal repeats"
        )));
    }
    let requested = repeats.iter().map(|r| r.count as usize).product::<usize>();
    if requested > max {
        return Err(capped(format!("{label}: native definition body budget exceeded: requested {requested}, used {}, remaining {max}, limit {MAX_ANALYTIC_BODIES}; reuse Blocks for identical placed units, or reduce explicit repeat expansion",MAX_ANALYTIC_BODIES-max)));
    }
    let mut offsets = vec![[0; 3]];
    for repeat in repeats {
        offsets = offsets
            .iter()
            .flat_map(|&d| {
                (0..repeat.count).map(move |j| {
                    let mut d = d;
                    d[repeat.axis] = i64::from(j) * repeat.pitch_mm;
                    d
                })
            })
            .collect();
    }
    Ok(offsets)
}
fn named(v: &Value) -> bool {
    fn rows(v: &Value) -> Option<&Vec<Value>> {
        v.as_array().filter(|a| a.iter().all(Value::is_object))
    }
    v.is_object()
        && v["evidence"].is_object()
        && rows(&v["materials"]).is_some()
        && rows(&v["instances"]).is_some()
        && v.get("world_protected_voids")
            .is_none_or(|a| rows(a).is_some())
        && rows(&v["prototypes"]).is_some_and(|ps| {
            ps.iter().all(|p| {
                rows(&p["protected_voids"]).is_some()
                    && rows(&p["parts"]).is_some_and(|rs| {
                        rs.iter()
                            .all(|r| r["shape"].is_object() && rows(&r["repeats"]).is_some())
                    })
            })
        })
}

pub fn prepare_analytic_component_layout(input: &[u8]) -> Result<Value> {
    let mut v = strict_json_bounded(input, MAX_INPUT)
        .map_err(|_| bad("strict analytic component layout JSON required"))?;
    crate::component_layout::normalize_identifiers(&mut v)?;
    let stair_plate_families = crate::stair_plate_family::expand(&mut v)?;
    let switchback_stair_families = crate::switchback_stair_family::expand(&mut v)?;
    let wall_opening_families = crate::wall_opening_family::expand(&mut v)?;
    let door_families = crate::door_family::expand(&mut v, true)?;
    let curtain_families = crate::curtain_wall_family::expand(&mut v, true)?;
    let railing_families = crate::railing_family::expand(&mut v, true)?;
    if !named(&v) {
        return Err(bad("named analytic layout records required"));
    }
    let mut r: Request =
        serde_json::from_value(v).map_err(|_| bad("invalid analytic component layout fields"))?;
    if r.schema != "tomoai.component-layout/2"
        || r.units != "mm"
        || r.destination != "new_isolated_checkpoint"
        || !key(&r.building_key)
    {
        return Err(bad(
            "unsupported analytic layout schema, units, destination or key",
        ));
    }
    let (evidence, photo) = match &r.evidence {
        Evidence::ExplicitConcept => (json!({"state":"explicit_concept"}), false),
        Evidence::DeclaredPhoto { source_id, sha256 }
            if (1..=96).contains(&source_id.len())
                && source_id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                && sha256.len() == 64
                && sha256
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) =>
        {
            (
                json!({"state":"declared_only","source_id":source_id,"sha256":sha256}),
                true,
            )
        }
        _ => return Err(bad("invalid declared photo source or digest")),
    };
    // Logical prototype and placement capacity is bounded by actual analytic
    // definition and occurrence limits. Flat document assembly may compact
    // these logical edits into one physical native command.
    if !(1..=32).contains(&r.materials.len())
        || !(1..=MAX_ANALYTIC_BODIES).contains(&r.prototypes.len())
        || !(1..=MAX_ANALYTIC_OCCURRENCES).contains(&r.instances.len())
        || r.world_protected_voids.len() > 32
    {
        return Err(capped(format!(
            "analytic layout budget: {} prototypes, {} placements (individual limit {}), {} materials (limit 32), {} world voids (limit 32)",
            r.prototypes.len(), r.instances.len(), MAX_ANALYTIC_OCCURRENCES,
            r.materials.len(), r.world_protected_voids.len()
        )));
    }
    r.materials.sort_by(|a, b| a.key.cmp(&b.key));
    r.prototypes.sort_by(|a, b| a.key.cmp(&b.key));
    r.instances.sort_by(|a, b| a.key.cmp(&b.key));
    let mut mat = BTreeSet::new();
    let mut material_rows = Vec::new();
    for m in &r.materials {
        if !key(&m.key) || !mat.insert(&m.key) {
            return Err(bad("invalid or duplicate material key"));
        }
        material_rows.push(json!({"key":m.key,"rgb":m.rgb}));
    }

    let mut seeds = BTreeMap::new();
    let mut stage = [0; 3];
    let mut native = Vec::new();
    let mut bindings = Vec::new();
    let mut source_notes = Vec::new();
    for p in &mut r.prototypes {
        let label = format!("prototype '{}'", p.key);
        if !key(&p.key)
            || seeds.contains_key(&p.key)
            || !(1..=256).contains(&p.parts.len())
            || p.protected_voids.len() > 32
        {
            return Err(bad(format!("{label}: invalid keys or part/void bounds")));
        }
        let local = Bounds::rect(p.local_min_mm, p.extent_mm, &label)?;
        let staged = Bounds::rect(stage, p.extent_mm, &format!("{label} staging"))?;
        let delta = std::array::from_fn(|i| stage[i] - p.local_min_mm[i]);
        let mut seed = Seed {
            stage,
            local_min: p.local_min_mm,
            parts: Vec::new(),
            voids: p.protected_voids.clone(),
        };
        stage[0] = staged.high[0];
        for (i, s) in p.protected_voids.iter().enumerate() {
            let note = format!("{label} protected void {i}");
            s.bounds(&note)?.within(local,&note).map_err(|e|Fault::new(e.code,format!("{}; prototype protected_voids are local and repeated per instance; world=local+instance.origin_mm. A clear volume intentionally spanning Blocks belongs in top-level world_protected_voids (explicit world coordinates), not this prototype.",e.message)))?;
        }
        p.parts.sort_by(|a, b| a.key.cmp(&b.key));
        let mut seen = BTreeSet::new();
        for a in &p.parts {
            let part_label = format!("{label} part '{}'", a.key);
            if !key(&a.key)
                || !seen.insert(&a.key)
                || !mat.contains(&a.material)
                || (!photo && a.basis != Basis::ExplicitConceptAssumption)
                || a.photo_region_note.trim().is_empty()
                || a.photo_region_note.len() > 256
                || a.photo_region_note.chars().any(char::is_control)
            {
                return Err(bad(format!(
                    "{part_label}: invalid material, basis, key or description"
                )));
            }
            let base = a.shape.bounds(&part_label)?.within(local, &part_label)?;
            for (i, d) in repeat_offsets(a, MAX_ANALYTIC_BODIES - native.len(), &part_label)?
                .into_iter()
                .enumerate()
            {
                let occurrence = format!("{part_label} repeat {i}");
                let explain = |e: Fault| {
                    let hints = a
                        .repeats
                        .iter()
                        .filter_map(|r| {
                            crate::component_layout::repeat_repair_hint(
                                base.low, base.high, local.low, local.high, r.axis, r.count,
                                r.pitch_mm,
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("; ");
                    Fault::new(e.code, format!("{}; {}", e.message, hints))
                };
                let (shape, bounds) = a.shape.move_checked(d, &occurrence).map_err(explain)?;
                bounds.within(local, &occurrence).map_err(explain)?;
                let (native_shape, stage_bounds) = shape.move_checked(delta, &occurrence)?;
                stage_bounds.within(staged, &occurrence)?;
                let id = format!("p{}-{}-{}-{i:03}-000-000", p.key.len(), p.key, a.key);
                native.push(json!({"id":id,"shape":native_shape}));
                bindings.push(json!({"body":id,"material":a.material}));
                source_notes.push(json!({"body":id,"role":a.role,"basis":a.basis,"photo_region_note":a.photo_region_note}));
                seed.parts
                    .push((id, format!("part '{}' repeat {i}", a.key), shape));
            }
        }
        seeds.insert(p.key.clone(), seed);
    }

    let mut instances = BTreeMap::<&str, Vec<Value>>::new();
    let mut groups = BTreeMap::<&str, Vec<&str>>::new();
    let mut world = Vec::<Placed>::new();
    let mut protected = Vec::<Placed>::new();
    let mut world_rows = Vec::new();
    let mut protected_rows = Vec::new();
    let mut seen = BTreeSet::new();
    for i in &r.instances {
        let label = format!("instance '{}' prototype '{}'", i.key, i.prototype);
        if !key(&i.key) || !key(&i.group) || !seen.insert(&i.key) {
            return Err(bad(format!("{label}: invalid key or group")));
        }
        let seed = seeds
            .get(&i.prototype)
            .ok_or_else(|| bad(format!("{label}: unknown prototype")))?;
        if world.len() + seed.parts.len() > MAX_ANALYTIC_OCCURRENCES {
            return Err(capped(format!("{label}: placed body budget: requested {}, used {}, remaining {}, limit {MAX_ANALYTIC_OCCURRENCES}",seed.parts.len(),world.len(),MAX_ANALYTIC_OCCURRENCES-world.len())));
        }
        if protected.len() + seed.voids.len() > MAX_ANALYTIC_VOIDS {
            return Err(capped(format!("{label}: protected void budget: requested {}, used {}, remaining {}, limit {MAX_ANALYTIC_VOIDS}",seed.voids.len(),protected.len(),MAX_ANALYTIC_VOIDS-protected.len())));
        }
        checked_point(i.origin_mm, &label)?;
        let translation = checked_point(
            std::array::from_fn(|k| i.origin_mm[k] + seed.local_min[k] - seed.stage[k]),
            &format!("{label} staged translation"),
        )?;
        instances
            .entry(&i.prototype)
            .or_default()
            .push(json!({"key":i.key,"translation_mm":translation}));
        groups.entry(&i.group).or_default().push(&i.key);
        for (idx, s) in seed.voids.iter().enumerate() {
            let note = format!("{label} protected void {idx}");
            let (shape, bounds) = s.move_checked(i.origin_mm, &note)?;
            protected.push(Placed {
                label: note,
                shape,
                bounds,
            });
            protected_rows.push(
                json!({"instance":i.key,"void_index":idx,"shape":shape,"bounds_mm":bounds.json()}),
            );
        }
        for (id, part_label, local_shape) in &seed.parts {
            let note = format!("{label} {part_label}");
            let (shape, bounds) = local_shape.move_checked(i.origin_mm, &note)?;
            let next = Placed {
                label: note,
                shape,
                bounds,
            };
            for previous in &world {
                if next.overlaps(previous)? {
                    return Err(bad(format!(
                        "positive volume overlap: {} with {}",
                        next.label, previous.label
                    )));
                }
            }
            world.push(next);
            world_rows.push(json!({"instance":i.key,"definition_body":id,"group":i.group,"shape":shape,"bounds_mm":bounds.json()}));
        }
    }
    // Explicit world clear volumes are not copied into every prototype. They
    // protect all placed material, including a shaft through multiple Blocks.
    if protected.len() + r.world_protected_voids.len() > MAX_ANALYTIC_VOIDS {
        return Err(capped(format!("world protected void budget: requested {}, used {}, remaining {}, limit {MAX_ANALYTIC_VOIDS}",r.world_protected_voids.len(),protected.len(),MAX_ANALYTIC_VOIDS-protected.len())));
    }
    for (idx, shape) in r.world_protected_voids.iter().copied().enumerate() {
        let label = format!("world protected void {idx}");
        let bounds = shape.bounds(&label)?;
        protected.push(Placed {
            label,
            shape,
            bounds,
        });
        protected_rows.push(
            json!({"scope":"world","void_index":idx,"shape":shape,"bounds_mm":bounds.json()}),
        );
    }
    for a in &world {
        for v in &protected {
            if a.overlaps(v)? {
                return Err(bad(format!(
                    "protected void intrusion: {} into {}",
                    a.label, v.label
                )));
            }
        }
    }
    if instances.len() != seeds.len() {
        return Err(bad("unused analytic prototype"));
    }
    let has_simple_profile = world.iter().chain(protected.iter()).any(|p| {
        matches!(
            p.shape,
            AnalyticShape::SimpleProfilePrism { .. }
                | AnalyticShape::ProfileToPlanePrism { .. }
                | AnalyticShape::SlopedColumnPrism { .. }
                | AnalyticShape::PlanarPlatePrism { .. }
        )
    });
    let has_profile = world.iter().chain(protected.iter()).any(|p| {
        matches!(
            p.shape,
            AnalyticShape::ProfilePrism { .. }
                | AnalyticShape::SimpleProfilePrism { .. }
                | AnalyticShape::ProfileToPlanePrism { .. }
                | AnalyticShape::SlopedColumnPrism { .. }
                | AnalyticShape::PlanarPlatePrism { .. }
                | AnalyticShape::RectangularLoft { .. }
        )
    });
    let has_loft = world
        .iter()
        .chain(protected.iter())
        .any(|p| matches!(p.shape, AnalyticShape::RectangularLoft { .. }));
    let has_rounded_band = world
        .iter()
        .chain(protected.iter())
        .any(|p| rounded_band(p.shape));
    let group_rows = groups
        .into_iter()
        .map(|(key, members)| json!({"key":key,"members":members}))
        .collect::<Vec<_>>();
    let prototype_rows = seeds
        .iter()
        .map(|(k, s)| {
            let members = s.parts.iter().map(|(id, _, _)| id).collect::<Vec<_>>();
            json!({"key":k,"members":members,"instances":instances[k.as_str()]})
        })
        .collect::<Vec<_>>();
    let mut plan = json!({"schema":"tomoai.component-layout-analytic-plan/1","scope":if has_rounded_band {"rounded_corner_band_component_concept"} else if has_loft {"two_station_rectangular_loft_component_concept"} else if has_simple_profile {"simple_profile_component_concept"} else if has_profile {"cardinal_profile_analytic_component_concept"} else {"vertical_analytic_component_concept"},"evidence":evidence,
        "footprint_method":if has_rounded_band {ROUNDED_FOOTPRINT_METHOD} else {"exact_integer_positive_volume"},"native_bodies":native,"world_components":world_rows,"world_protected_voids":protected_rows,"body_provenance":source_notes,
        "document_manifest_template":{"schema":"tomoai.reference-document-assembly/1","building_key":r.building_key,"checkpoint_sha256":null,"materials":material_rows,"bindings":bindings,"prototypes":prototype_rows,"groups":group_rows},
        "survey_verified":false,"actual_geometry_generated":false,"native_document_written":false,"execution_authorized":false});
    if let Some(f) = wall_opening_families {
        plan["straight_wall_opening_families"] = f;
    }
    if let Some(f) = door_families {
        plan["single_leaf_door_families"] = f;
    }
    if let Some(f) = curtain_families {
        plan["rectangular_curtain_wall_families"] = f;
    }
    if let Some(f) = railing_families {
        plan["rectangular_railing_families"] = f;
    }
    if let Some(f) = stair_plate_families {
        plan["stair_plate_families"] = f;
    }
    if let Some(f) = switchback_stair_families {
        plan["switchback_stair_families"] = f;
    }
    crate::switchback_stair_family::verify_plan(&plan)?;
    Ok(plan)
}

pub fn analytic_layout_schema() -> Value {
    fn obj(p: Value) -> Value {
        let required = p.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        json!({"type":"object","properties":p,"required":required,"additionalProperties":false})
    }
    fn arr(items: Value, min: usize, max: usize) -> Value {
        json!({"type":"array","items":items,"minItems":min,"maxItems":max})
    }
    fn int(min: i64, max: i64) -> Value {
        json!({"type":"integer","minimum":min,"maximum":max})
    }
    let k = json!({"type":"string","pattern":"^[a-zA-Z0-9_-]{1,64}$"});
    let c = int(-LIMIT, LIMIT);
    let s = int(1, LIMIT);
    let xyz = arr(c.clone(), 3, 3);
    let positive = arr(s.clone(), 3, 3);
    let xy = arr(c.clone(), 2, 2);
    let shape = json!({"oneOf":[
        obj(json!({"kind":{"const":"rect_prism"},"origin_mm":xyz,"size_mm":positive})),
        obj(json!({"kind":{"const":"disk_prism"},"center_mm":xy,"base_mm":c,"height_mm":s,"radius_mm":s})),
        obj(json!({"kind":{"const":"rectangular_loft"},"origin_mm":xyz,"bottom_size_mm":arr(s.clone(),2,2),"top_offset_mm":{"type":"array","items":c,"minItems":2,"maxItems":2,"description":"Top rectangle minimum XY corner relative to bottom minimum XY, signed."},"top_size_mm":arr(s.clone(),2,2),"height_mm":s})),
        obj(json!({"kind":{"const":"profile_prism"},"origin_mm":xyz,"axis":{"type":"integer","minimum":0,"maximum":2,"description":"Positive extrusion axis: 0=X with YZ outline, 1=Y with ZX outline, 2=Z with XY outline."},"outline_mm":{"type":"array","items":xy,"minItems":3,"maxItems":16,"description":"Ordered strictly convex 2D vertices, relative to origin_mm, no repeated closing point. Coordinates follow the named cyclic axes."},"depth_mm":s})),
        obj(json!({"kind":{"const":"profile_to_plane_prism"},"origin_mm":xyz,"axis":int(0,2),"direction":{"type":"integer","enum":[-1,1],"description":"Signed ray direction along profile axis; 0=X/YZ,1=Y/ZX,2=Z/XY."},"profile":obj(json!({"outer_mm":{"type":"array","minItems":3,"maxItems":256,"items":xy},"holes_mm":{"type":"array","maxItems":32,"items":{"type":"array","minItems":3,"maxItems":256,"items":xy}}})),"target_plane_mm":{"type":"array","minItems":3,"maxItems":3,"items":xyz,"description":"Three non-collinear source points in local XYZ mm relative to origin. Explicitly requires native extrude_profile_to_plane carrier; no fallback/snap."}})),
        obj(json!({"kind":{"const":"sloped_column_prism"},"origin_mm":xyz,"outline_mm":{"type":"array","items":xy,"minItems":3,"maxItems":16,"description":"Ordered strictly convex XY footprint relative to flat bottom origin; no repeated closing vertex."},"top_plane_mm":crate::sloped_column::schema()})),
        obj(json!({"kind":{"const":"planar_plate_prism"},"origin_mm":xyz,"profile":obj(json!({"outer_mm":{"type":"array","minItems":3,"maxItems":256,"items":xy},"holes_mm":{"type":"array","maxItems":32,"items":{"type":"array","minItems":3,"maxItems":256,"items":xy}}})),"depth_mm":s})),
        obj(json!({"kind":{"const":"simple_profile_prism"},"origin_mm":xyz,"axis":int(0,2),"outline_mm":{"type":"array","items":xy,"minItems":3,"maxItems":simple_profile::MAX_POINTS,"description":"Ordered simple planar closed polygon, no repeated final vertex. Axis 0/1/2 means YZ/ZX/XY. Concave allowed; nominal integer mm checked against actual native boundary."},"depth_mm":s})),
        obj(json!({"kind":{"const":"rounded_corner_band_loft"},"center_mm":xy,"base_mm":c,"height_mm":s,"inner_radius_mm":s,"outer_radius_mm":s,"top_inner_radius_mm":s,"top_outer_radius_mm":s,"quadrant":{"type":"integer","minimum":0,"maximum":3,"description":"0:+X to +Y; then counterclockwise quarter turns. Center fixed unless scale_datum_mm supplied; both radii share exact positive binary top scale. Curved pairs require exact affine station separation or same-center/same-height concentric radial proof."}})),
        obj(json!({"kind":{"const":"ring_prism"},"center_mm":xy,"base_mm":c,"height_mm":s,"inner_radius_mm":s,"outer_radius_mm":s}))
    ]});
    let shape = {
        let mut shape = shape;
        let bands = shape["oneOf"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|v| v["properties"]["kind"]["const"] == "rounded_corner_band_loft")
            .unwrap();
        bands["properties"]["scale_datum_mm"] = json!({"type":"array","items":c,"minItems":2,"maxItems":2,"description":"Optional common XY homothety datum. Top center = datum + (bottom center - datum) * top_outer_radius/outer_radius exactly; omitted fixes center. Both radii scale identically."});
        bands["properties"]["quadrant"]["description"]=json!("0:+X to +Y; counterclockwise quarter turns. Same exact binary top scale for radii and optional common datum. Curved pairs require exact separating planes.");
        let plate = shape["oneOf"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|v| v["properties"]["kind"]["const"] == "planar_plate_prism")
            .unwrap();
        plate["properties"]["axis"] = json!({"type":"integer","minimum":0,"maximum":2,"description":"Optional cardinal extrusion axis 0=X/YZ, 1=Y/ZX, 2=Z/XY default; legacy horizontal plate unchanged."});
        plate["properties"]["side_opening"] = crate::wall_side_opening::schema();
        plate["properties"]["top_plane_mm"] = crate::pitched_plate::schema();
        let column = shape["oneOf"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|v| v["properties"]["kind"]["const"] == "sloped_column_prism")
            .unwrap();
        column["properties"]["construction_mode"] = crate::sloped_column::mode_schema();

        shape
    };
    let repeat = obj(
        json!({"axis":int(0,2),"count":int(2,32),"pitch_mm":{"oneOf":[int(-LIMIT,-1),int(1,LIMIT)],"description":"Signed nonzero local mm step; negative walks toward lower coordinates. Base repeat 0; last=base+(count-1)*pitch."}}),
    );
    let part = obj(
        json!({"key":k,"role":{"enum":["pilotis","floor","core","wall","facade_frame","balcony_rail","glazing","color_panel","roof","other"]},
        "material":k,"basis":{"enum":["explicit_concept_assumption","reference_image_estimate"]},"photo_region_note":{"type":"string","minLength":1,"maxLength":256},"shape":shape,"repeats":arr(repeat,0,2)}),
    );
    let mut prototype = obj(
        json!({"key":k,"extent_mm":positive,"parts":arr(part,1,256),"protected_voids":arr(shape.clone(),0,32)}),
    );
    prototype["properties"]["local_min_mm"] = json!({"type":"array","items":c,"minItems":3,"maxItems":3,"description":"Optional prototype-local lower bound, default zero. Envelope = local_min_mm..local_min_mm+extent_mm, contains every local part/repeat/void. Instance origin places local zero, not lower bound; world=local+origin_mm."});
    prototype["properties"]["extent_mm"]["description"]=json!("Positive local envelope SIZE, not maximum world coordinate. Envelope high=local_min_mm+extent_mm.");
    let mut instance = obj(json!({"key":k,"prototype":k,"group":k,"origin_mm":xyz}));
    instance["properties"]["origin_mm"]["description"]=json!("World position of prototype LOCAL ZERO. world=local+origin_mm; not the position of local_min_mm.");
    let material = obj(json!({"key":k,"rgb":arr(int(0,255),3,3)}));
    let evidence = json!({"oneOf":[obj(json!({"kind":{"const":"explicit_concept"}})),obj(json!({"kind":{"const":"declared_photo"},"source_id":{"type":"string","pattern":"^[a-zA-Z0-9_-]{1,96}$"},"sha256":{"type":"string","pattern":"^[0-9a-f]{64}$"}}))]});
    prototype["properties"]["protected_voids"]["description"]=json!("Prototype-local clear shapes, copied per instance and inside local envelope. Not world coordinates. Use top-level world_protected_voids for a shaft spanning Blocks.");
    let mut request = obj(
        json!({"schema":{"const":"tomoai.component-layout/2"},"destination":{"const":"new_isolated_checkpoint"},"units":{"const":"mm"},"building_key":k,"evidence":evidence,"materials":arr(material,1,32),"prototypes":arr(prototype,1,MAX_ANALYTIC_BODIES),"instances":arr(instance,1,MAX_ANALYTIC_OCCURRENCES)}),
    );
    request["properties"]["world_protected_voids"] = arr(shape, 0, 32);
    request["properties"]["stair_plate_families"] = crate::stair_plate_family::schema();
    request["properties"]["switchback_stair_families"] = crate::switchback_stair_family::schema();
    request["properties"]["wall_opening_families"] = crate::wall_opening_family::schema();
    request["properties"]["hosted_door_families"] = crate::door_family::schema();
    request["properties"]["curtain_wall_families"] = crate::curtain_wall_family::schema();
    request["properties"]["railing_families"] = crate::railing_family::schema();
    request["properties"]["prototypes"]["minItems"] = json!(0);
    request["properties"]["instances"]["minItems"] = json!(0);
    request["allOf"] = json!([{"if":{"not":{"anyOf":[{"required":["stair_plate_families"]},{"required":["switchback_stair_families"]},{"required":["wall_opening_families"]},{"required":["hosted_door_families"]},{"required":["curtain_wall_families"]},{"required":["railing_families"]}]}},"then":{"properties":{"prototypes":{"minItems":1},"instances":{"minItems":1}}}}]);
    request["properties"]["world_protected_voids"]["description"]=json!("Optional explicit WORLD-coordinate clear shapes spanning one or multiple Blocks. Not repeated; no geometry authored. Checked against all placed solids, never silently clipped.");
    request
}

#[cfg(test)]
mod retained_analytic_layout_budget_tests {
    use super::*;
    #[test]
    #[ignore = "actual pinned source-bound wall layout; no native or source writes"]
    fn actual_retained_large_wall_repartition_analytic_plan() {
        let path = std::path::PathBuf::from(std::env::var("TOMOAI_ACTUAL_WALL_LAYOUT").unwrap());
        let sha = std::env::var("TOMOAI_ACTUAL_WALL_LAYOUT_SHA").unwrap();
        assert_eq!(
            crate::reference_runner::digest_file(&path, MAX_INPUT as u64).unwrap(),
            sha
        );
        let bytes = std::fs::read(path).unwrap();
        let req: Value = serde_json::from_slice(&bytes).unwrap();
        let plan = prepare_analytic_component_layout(&bytes).unwrap();
        let manifest = &plan["document_manifest_template"];
        let number = manifest["prototypes"].as_array().unwrap().len();
        let bodies = plan["native_bodies"].as_array().unwrap().len();
        let placements = plan["world_components"].as_array().unwrap().len();
        let families = plan["straight_wall_opening_families"]["families"]
            .as_array()
            .unwrap();
        assert_eq!(
            families.len(),
            req["wall_opening_families"].as_array().unwrap().len()
        );
        assert!(number > 128 && bodies > 128);
        assert!(placements <= MAX_ANALYTIC_OCCURRENCES && bodies <= MAX_ANALYTIC_BODIES);
        eprintln!("retained source wall layout: {number} prototypes, {bodies} native bodies, {placements} placed bodies, {} wall families",families.len());
    }
}
