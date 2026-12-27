use std::path::PathBuf;

fn main() {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() != 5 {
        eprintln!("usage: dwg_reference_set SOURCE SOURCE_SHA NATIVE NATIVE_SHA NEW_OUT");
        std::process::exit(2);
    }
    let result = tomoai_core::dwg_reference_set::build_dwg_reference_set(
        &PathBuf::from(&args[0]),
        &args[1].to_string_lossy(),
        &PathBuf::from(&args[2]),
        &args[3].to_string_lossy(),
        &PathBuf::from(&args[4]),
        None,
    );
    match result {
        Ok(v) => println!(
            "{}",
            serde_json::to_string(&v).expect("reference-set result")
        ),
        Err(e) => {
            eprintln!("{e:?}");
            std::process::exit(1)
        }
    }
}
