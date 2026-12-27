use std::path::PathBuf;
fn main() {
    let a = std::env::args_os().skip(1).collect::<Vec<_>>();
    if a.len() != 10 {
        eprintln!("usage: dwg_reference_compare SOURCE SOURCE_SHA NATIVE NATIVE_SHA MANIFEST MANIFEST_SHA FIRST_ID SECOND_ID LAYER_OR_DASH NEW_OUT");
        std::process::exit(2)
    }
    let v = |i: usize| a[i].to_string_lossy();
    let layer = v(8);
    match tomoai_core::dwg_reference_set::compare_dwg_reference_sheets(
        &PathBuf::from(&a[0]),
        &v(1),
        &PathBuf::from(&a[2]),
        &v(3),
        &PathBuf::from(&a[4]),
        &v(5),
        &v(6),
        &v(7),
        if layer == "-" {
            None
        } else {
            Some(layer.as_ref())
        },
        &PathBuf::from(&a[9]),
    ) {
        Ok(r) => println!("{}", serde_json::to_string(&r).unwrap()),
        Err(e) => {
            eprintln!("{e:?}");
            std::process::exit(1)
        }
    }
}
