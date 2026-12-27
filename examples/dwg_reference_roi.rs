use std::path::PathBuf;
fn main() {
    let a = std::env::args_os().skip(1).collect::<Vec<_>>();
    if a.len() != 9 {
        eprintln!("usage: dwg_reference_roi SOURCE SOURCE_SHA NATIVE NATIVE_SHA MANIFEST MANIFEST_SHA PARENT_ID XMIN,YMIN,XMAX,YMAX NEW_OUT");
        std::process::exit(2)
    }
    let v = |i: usize| a[i].to_string_lossy();
    let region: [f64; 4] = match v(7)
        .split(',')
        .map(str::parse::<f64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()
        .and_then(|r| r.try_into().ok())
    {
        Some(r) => r,
        None => {
            eprintln!("invalid raw source ROI bounds");
            std::process::exit(2)
        }
    };
    match tomoai_core::dwg_reference_set::project_dwg_reference_roi(
        &PathBuf::from(&a[0]),
        &v(1),
        &PathBuf::from(&a[2]),
        &v(3),
        &PathBuf::from(&a[4]),
        &v(5),
        &v(6),
        region,
        &PathBuf::from(&a[8]),
    ) {
        Ok(r) => println!("{}", serde_json::to_string(&r).unwrap()),
        Err(e) => {
            eprintln!("{e:?}");
            std::process::exit(1)
        }
    }
}
