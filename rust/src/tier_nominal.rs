//! Explicit selected-tier nominal reconstruction. All members on one station
//! share the same native transform. This module is not a live edit authority.
use crate::types::{ErrorCode, Fault, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
type M = [i64; 3];
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Sections {
    pub datum_mm: M,
    pub source_extent_mm: M,
    pub bottom_offset_mm: [i64; 2],
    pub bottom_size_mm: [i64; 2],
    pub top_offset_mm: [i64; 2],
    pub top_size_mm: [i64; 2],
}
fn xyz(p: [f64; 3]) -> Value {
    json!({"x":p[0],"y":p[1],"z":p[2]})
}
fn m(n: i64) -> f64 {
    n as f64 / 1000.
}
impl Sections {
    pub fn validate(&self) -> Result<()> {
        if self
            .datum_mm
            .iter()
            .chain(self.source_extent_mm.iter())
            .chain(self.bottom_offset_mm.iter())
            .chain(self.top_offset_mm.iter())
            .chain(self.bottom_size_mm.iter())
            .chain(self.top_size_mm.iter())
            .any(|n| n.unsigned_abs() > 1_000_000_000)
            || self
                .source_extent_mm
                .iter()
                .chain(self.bottom_size_mm.iter())
                .chain(self.top_size_mm.iter())
                .any(|&n| n <= 0)
        {
            return Err(bad("bounded positive nominal tier sections required"));
        }
        Ok(())
    }
    /// Deterministic shared transform coefficients, evaluated once by the
    /// same expression for a station. Approximate authoring controls only:
    /// actual output is subsequently cold-proved and deviation disclosed.
    fn station(&self, z: i64) -> Result<([f64; 3], [f64; 3], [f64; 3])> {
        let t = z - self.datum_mm[2];
        let h = self.source_extent_mm[2];
        if !(0..=h).contains(&t) {
            return Err(bad("member lies outside tier station interval"));
        }
        let a = t as f64 / h as f64;
        let interp = |b: i64, c: i64| b as f64 + (c - b) as f64 * a;
        let scale = [
            interp(self.bottom_size_mm[0], self.top_size_mm[0]) / self.source_extent_mm[0] as f64,
            interp(self.bottom_size_mm[1], self.top_size_mm[1]) / self.source_extent_mm[1] as f64,
            1.,
        ];
        let shift = [
            interp(self.bottom_offset_mm[0], self.top_offset_mm[0]) / 1000.,
            interp(self.bottom_offset_mm[1], self.top_offset_mm[1]) / 1000.,
            0.,
        ];
        Ok((
            [m(self.datum_mm[0]), m(self.datum_mm[1]), m(z)],
            scale,
            shift,
        ))
    }
    /// Author a replacement with the same body identifier and native box
    /// topology, in definition-local canonical nominal coordinates. No source
    /// project rewrite. Both caps can be non-identity and share their station
    /// transform with adjacent leaves. Geometry must be checked cold.
    pub fn commands(&self, id: &str, lo: M, hi: M) -> Result<Vec<Value>> {
        self.validate()?;
        if id.is_empty()
            || (0..3).any(|k| {
                hi[k] <= lo[k]
                    || lo[k].unsigned_abs() > 1_000_000_000
                    || hi[k].unsigned_abs() > 1_000_000_000
            })
        {
            return Err(bad("positive bounded source box required"));
        }
        let mut out = vec![json!({"type":"box_bounds_mm","id":id,"min_mm":lo,"max_mm":hi})];
        for (face, z) in [("f0", lo[2]), ("f1", hi[2])] {
            let (pivot, scale, shift) = self.station(z)?;
            let target = json!({"kind":"face","body":id,"face":face});
            if scale != [1., 1., 1.] {
                out.push(json!({"type":"transform_subobject","target":target,"transform":{"kind":"scale","world_pivot":xyz(pivot),"factors":xyz(scale)}}));
            }
            if shift != [0.; 3] {
                out.push(json!({"type":"transform_subobject","target":target,"transform":{"kind":"move","world_displacement":xyz(shift)}}));
            }
        }
        Ok(out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::raw_rect_loft::{from_native_archive, mapped_mm_error_upper};
    #[test]
    fn common_station_coefficients_are_identical_for_neighbours() {
        let s = Sections {
            datum_mm: [0; 3],
            source_extent_mm: [4000, 3000, 4000],
            bottom_offset_mm: [0; 2],
            bottom_size_mm: [4000, 3000],
            top_offset_mm: [500, 300],
            top_size_mm: [3000, 2400],
        };
        let a = s.commands("a", [0, 0, 240], [240, 240, 4000]).unwrap();
        let b = s.commands("b", [240, 0, 240], [3760, 240, 4000]).unwrap();
        // Exclude only the selected body ID, not transformation coefficients.
        for (x, y) in a.iter().skip(1).zip(b.iter().skip(1)) {
            assert_eq!(x["transform"], y["transform"]);
        }
    }
    #[test]
    #[ignore = "actual pinned native CLI; local decimal seed and raw geometry proof"]
    fn actual_decimal_shared_station_native_seeds_and_raw_intersection() {
        use std::{fs, path::PathBuf, process::Command};
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let out = PathBuf::from(std::env::var_os("TOMOAI_RAW_TIER_SEEDS_OUT").unwrap());
        use sha2::{Digest, Sha256};
        let sha = Sha256::digest(&fs::read(&native).unwrap())
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect::<String>();
        assert_eq!(sha, pin);
        fs::create_dir(&out).unwrap();
        let s = Sections {
            datum_mm: [0; 3],
            source_extent_mm: [4000, 3000, 4000],
            bottom_offset_mm: [0; 2],
            bottom_size_mm: [4000, 3000],
            top_offset_mm: [500, 300],
            top_size_mm: [3000, 2400],
        };
        let source = [
            ("floor", [0, 0, 0], [4000, 3000, 240]),
            ("col", [0, 0, 240], [240, 240, 4000]),
            ("glass", [240, 0, 240], [3760, 240, 4000]),
            ("void", [240, 240, 240], [3760, 2760, 4000]),
        ];
        let mut commands = Vec::new();
        for (id, lo, hi) in source {
            commands.extend(s.commands(id, lo, hi).unwrap());
        }
        let batch = out.join("decimal-seed.batch.json");
        let cp = out.join("decimal-seed.checkpoint.json");
        fs::write(&batch,serde_json::to_vec(&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":commands})).unwrap()).unwrap();
        let o = Command::new(native)
            .args(["kernel", "apply", "--commands"])
            .arg(&batch)
            .arg("--checkpoint-out")
            .arg(&cp)
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "native refused decimal seed: {}",
            String::from_utf8_lossy(&o.stdout)
        );
        fs::write(out.join("native-receipt.json"), o.stdout).unwrap();
        let v: Value = serde_json::from_slice(&fs::read(cp).unwrap()).unwrap();
        let mut shapes = Vec::new();
        let mut residual = 0f64;
        for row in v["current"].as_array().unwrap() {
            let raw: Value = serde_json::from_str(
                v["snapshots"][row.as_u64().unwrap() as usize]["archive"]
                    .as_str()
                    .unwrap(),
            )
            .unwrap();
            let id = raw["id"].as_str().unwrap();
            let (_, lo, hi) = source.iter().find(|(k, _, _)| *k == id).unwrap();
            let shape = from_native_archive(&raw, [0.; 3]).unwrap();
            let pts = raw["vertices"].as_array().unwrap();
            // Recover raw cap vertex correspondence from the actual two
            // axis-aligned rectangle rings (the topology proof above checked all owners).
            for &z in &[lo[2], hi[2]] {
                let ring = pts
                    .iter()
                    .filter(|p| p["position"]["z"].as_f64() == Some(m(z)))
                    .collect::<Vec<_>>();
                assert_eq!(ring.len(), 4);
                for axis in 0..2 {
                    let key = if axis == 0 { "x" } else { "y" };
                    let values = ring
                        .iter()
                        .map(|p| p["position"][key].as_f64().unwrap())
                        .collect::<Vec<_>>();
                    let a = values.iter().copied().fold(f64::INFINITY, f64::min);
                    let b = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    for (x, raw) in [(lo[axis], a), (hi[axis], b)] {
                        residual = residual.max(
                            mapped_mm_error_upper(
                                [raw, 0., 0.],
                                s.datum_mm[axis],
                                x,
                                s.source_extent_mm[axis],
                                s.source_extent_mm[2],
                                z - s.datum_mm[2],
                                [s.bottom_offset_mm[axis], s.top_offset_mm[axis]],
                                [s.bottom_size_mm[axis], s.top_size_mm[axis]],
                            )
                            .unwrap(),
                        );
                    }
                }
            }
            shapes.push((id.to_owned(), shape));
        }
        assert_eq!(shapes.len(), 4);
        for (i, (id, a)) in shapes.iter().enumerate() {
            for (other, b) in &shapes[..i] {
                assert!(
                    !a.overlaps(b),
                    "actual raw positive-volume overlap: {id} with {other}"
                );
            }
        }
        fs::write(out.join("raw-material-proof.json"),serde_json::to_vec_pretty(&json!({"actual_native_closed_bodies":4,"concept_material_bodies":3,"temporary_native_void_witnesses":1,"positive_overlaps":0,"maximum_nominal_endpoint_deviation_mm_upper_bound":residual,"nominal_reencoding_exact_claimed":false,"source_geometry_measured":false,"execution_authorized":false})).unwrap()).unwrap();
    }
}
