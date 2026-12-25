//! Certificate for the native exact quarter-annular two-station carrier.
//! Verifies rational controls, all ruled side nets, horizontal cap trim charts,
//! complete shell adjacency and actual placement. Never authors a BRep here.
use super::*;

struct Params {
    origin: V3,
    center: [f64; 2],
    top_center: [f64; 2],
    r: [f64; 2],
    top: [f64; 2],
    h: f64,
    scale: f64,
    q: u8,
    radii_mm: [i64; 4],
    height_mm: i64,
}
fn params(b: &AnalyticBody) -> Result<Params> {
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
    } = b.shape
    else {
        return Err(fail("expected rounded corner band parameters"));
    };
    let scale = crate::component_layout_analytic::rounded_band_scale(
        inner_radius_mm,
        outer_radius_mm,
        top_inner_radius_mm,
        top_outer_radius_mm,
        quadrant,
    )?;
    let r = [scalar(inner_radius_mm)?, scalar(outer_radius_mm)?];
    let top = [scalar(top_inner_radius_mm)?, scalar(top_outer_radius_mm)?];
    let h = scalar(height_mm)?;
    need(
        h > 0. && r[0] * scale == top[0] && r[1] * scale == top[1],
        "corner band native radii not exactly representable",
    )?;
    let datum = scale_datum_mm.unwrap_or(center_mm);
    let top_world = crate::component_layout_analytic::rounded_band_top_center(
        center_mm,
        scale_datum_mm,
        outer_radius_mm,
        top_outer_radius_mm,
    )?;
    let center = [
        scalar(center_mm[0] - datum[0])?,
        scalar(center_mm[1] - datum[1])?,
    ];
    let top_center = [
        scalar(top_world[0] - datum[0])?,
        scalar(top_world[1] - datum[1])?,
    ];
    need(
        center[0] * scale == top_center[0] && center[1] * scale == top_center[1],
        "corner band native top center not exactly representable",
    )?;
    Ok(Params {
        origin: m3([datum[0], datum[1], base_mm])?,
        center,
        top_center,
        r,
        top,
        h,
        scale,
        q: quadrant,
        radii_mm: [
            inner_radius_mm,
            outer_radius_mm,
            top_inner_radius_mm,
            top_outer_radius_mm,
        ],
        height_mm,
    })
}
pub(super) fn command(b: &AnalyticBody) -> Result<Value> {
    let p = params(b)?;
    Ok(
        json!({"type":"rounded_corner_band_loft","id":b.id,"placement":frame(p.origin),"center":p.center,"inner_radius":p.r[0],"outer_radius":p.r[1],"height":p.h,"top_scale":p.scale,"quadrant":p.q}),
    )
}
type Control = (V3, f64);
const K1: [f64; 4] = [0., 0., 1., 1.];
const K2: [f64; 6] = [0., 0., 0., 1., 1., 1.];
fn unit() -> Value {
    json!({"min":0.,"max":1.})
}
fn patch() -> Value {
    json!({"u":unit(),"v":unit()})
}
fn ctrl(c: Control) -> Value {
    json!({"pos":vec(c.0),"weight":c.1})
}
fn section(center: [f64; 2], r: [f64; 2], z: f64, q: u8) -> [Vec<Control>; 4] {
    let [i, o] = r;
    let c = |[x, y]: [f64; 2], w| {
        let [x, y] = match q {
            0 => [x, y],
            1 => [-y, x],
            2 => [-x, -y],
            _ => [y, -x],
        };
        ([center[0] + x, center[1] + y, z], w)
    };
    [
        vec![c([o, 0.], 1.), c([o, o], 1.), c([0., o], 2.)],
        vec![c([0., o], 1.), c([0., i], 1.)],
        vec![c([0., i], 2.), c([i, i], 1.), c([i, 0.], 1.)],
        vec![c([i, 0.], 1.), c([o, 0.], 1.)],
    ]
}
fn line3(a: V3, b: V3) -> Value {
    json!({"kind":"line","start":vec(a),"end":vec(b)})
}
fn arc3(c: &[Control]) -> Value {
    json!({"kind":"nurbs_curve","curve":{"degree":2,"knots":K2,"control_points":c.iter().copied().map(ctrl).collect::<Vec<_>>(),"closed":false}})
}
fn uv(a: [f64; 2], b: [f64; 2]) -> Value {
    json!({"kind":"line","start":a,"end":b,"domain":unit()})
}
fn cap_curve(c: &[Control], lower: bool) -> Value {
    let pts = if lower {
        c.iter().rev().copied().collect::<Vec<_>>()
    } else {
        c.to_vec()
    };
    let chart = |p: V3| if lower { [p[1], p[0]] } else { [p[0], p[1]] };
    if c.len() == 2 {
        uv(chart(pts[0].0), chart(pts[1].0))
    } else {
        json!({"kind":"nurbs_curve","degree":2,"knots":K2,"control_points":pts.iter().map(|(p,w)|json!({"position":chart(*p),"weight":w})).collect::<Vec<_>>(),"domain":unit()})
    }
}
fn row<'a>(table: &Refs<'a>, prefix: &str, i: usize) -> Result<&'a Value> {
    lookup(table, &format!("{prefix}{i}"))
}
pub(super) fn certify(bytes: &[u8], b: &Value, expected: &AnalyticBody) -> Result<Value> {
    let p = params(expected)?;
    need(
        b["schema"] == "tomo.brep/2"
            && b["id"] == expected.id
            && is_frame(&b["placement"], p.origin, Y, Z)?,
        "corner band actual placement/identity differs",
    )?;
    let vertices = table(&b["vertices"], 8)?;
    let edges = table(&b["edges"], 12)?;
    let faces = table(&b["faces"], 6)?;
    let loops = table(&b["loops"], 6)?;
    let coedges = table(&b["coedges"], 24)?;
    need(
        b["shells"] == json!([{"id":"s0","kind":"outer","faces":["f0","f1","f2","f3","f4","f5"]}]),
        "corner band outer shell differs",
    )?;
    let rings = [
        section(p.center, p.r, 0., p.q),
        section(p.top_center, p.top, p.h, p.q),
    ];
    for layer in 0..2 {
        for i in 0..4 {
            let num = layer * 4 + i;
            let c = &rings[layer][i];
            need(
                row(&vertices, "v", num)?
                    == &json!({"id":format!("v{num}"),"position":vec(c[0].0)}),
                "corner band vertex differs",
            )?;
            let curve = if c.len() == 2 {
                line3(c[0].0, c[1].0)
            } else {
                arc3(c)
            };
            need(
                row(&edges, "e", num)?
                    == &json!({"id":format!("e{num}"),"start":format!("v{num}"),"end":format!("v{}",layer*4+(i+1)%4),"curve":curve,"domain":unit()}),
                "corner band native rim differs",
            )?;
        }
    }
    for i in 0..4 {
        need(
            row(&edges, "e", 8 + i)?
                == &json!({"id":format!("e{}",8+i),"start":format!("v{i}"),"end":format!("v{}",4+i),"curve":line3(rings[0][i][0].0,rings[1][i][0].0),"domain":unit()}),
            "corner band native rail differs",
        )?;
    }
    let mut trims: Vec<(usize, bool, Value)> = Vec::new();
    for i in 0..6 {
        let (surface, domain) = if i < 4 {
            let lo = &rings[0][i];
            let hi = &rings[1][i];
            let degree = lo.len() - 1;
            let controls = lo
                .iter()
                .zip(hi)
                .flat_map(|(a, b)| [ctrl(*a), ctrl(*b)])
                .collect::<Vec<_>>();
            let j = (i + 1) % 4;
            trims.extend([
                (i, true, uv([0., 0.], [1., 0.])),
                (8 + j, true, uv([1., 0.], [1., 1.])),
                (4 + i, false, uv([1., 1.], [0., 1.])),
                (8 + i, false, uv([0., 1.], [0., 0.])),
            ]);
            (
                json!({"kind":"nurbs_surface","surface":{"degree_u":degree,"degree_v":1,"knots_u":if degree==1 {json!(K1)}else{json!(K2)},"knots_v":K1,"num_u":lo.len(),"num_v":2,"control_points":controls}}),
                patch(),
            )
        } else {
            let lower = i == 4;
            let layer = i - 4;
            let chart = |v: V3| if lower { [v[1], v[0]] } else { [v[0], v[1]] };
            let mut low = [f64::INFINITY; 2];
            let mut high = [f64::NEG_INFINITY; 2];
            for (point, _) in rings[layer].iter().flatten() {
                let a = chart(*point);
                for k in 0..2 {
                    low[k] = low[k].min(a[k]);
                    high[k] = high[k].max(a[k]);
                }
            }
            for j in 0..4 {
                let k = if lower { 3 - j } else { j };
                trims.push((layer * 4 + k, !lower, cap_curve(&rings[layer][k], lower)));
            }
            let frame = if lower {
                json!({"origin":vec(O),"x_axis":vec(Y),"y_axis":vec(X),"normal":vec(NZ)})
            } else {
                frame([0., 0., p.h])
            };
            (
                json!({"kind":"plane","frame":frame}),
                json!({"u":{"min":low[0],"max":high[0]},"v":{"min":low[1],"max":high[1]}}),
            )
        };
        let loop_id = format!("l{i}");
        need(
            row(&faces, "f", i)?
                == &json!({"id":format!("f{i}"),"surface":surface,"domain":domain,"orientation":"forward","outer_loop":loop_id,"inner_loops":[]}),
            "corner band complete native face control net differs",
        )?;
        need(
            row(&loops, "l", i)?
                == &json!({"id":loop_id,"coedges":(4*i..4*i+4).map(|n|format!("c{n}")).collect::<Vec<_>>()}),
            "corner band loop ordering differs",
        )?;
    }
    for (i, (edge, fwd, curve)) in trims.iter().enumerate() {
        let twins = trims
            .iter()
            .enumerate()
            .filter(|(_, (e, dir, _))| e == edge && dir != fwd)
            .map(|(j, _)| j)
            .collect::<Vec<_>>();
        need(twins.len() == 1, "corner band opposite coedge count")?;
        need(
            row(&coedges, "c", i)?
                == &json!({"id":format!("c{i}"),"edge":format!("e{edge}"),"twin":format!("c{}",twins[0]),"orientation":if *fwd{"forward"}else{"reversed"},"pcurve":curve}),
            "corner band trim or native twin differs",
        )?;
    }
    // Integrate (outer(z)^2-inner(z)^2) over height, quarter disk factor pi/4.
    let [i, o, ti, to] = p.radii_mm.map(i128::from);
    let numerator = p.height_mm as i128 * (o * o + o * to + to * to - i * i - i * ti - ti * ti);
    Ok(
        json!({"id":expected.id,"shape":expected.shape,"archive_sha256":hash(bytes),"vertices":8,"edges":12,"faces":6,"volume_m3":{"numerator":numerator.to_string(),"denominator":"12000000000","times_pi":true},"material_proof":if crate::component_layout_analytic::moving_rounded_band(expected.shape) {"exact_common_datum_homothetic_quarter_annulus_rational_control_and_trim_boundary"}else{"exact_fixed_center_homothetic_quarter_annulus_rational_control_and_trim_boundary"}}),
    )
}
