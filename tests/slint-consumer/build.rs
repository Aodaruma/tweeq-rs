use std::{collections::HashMap, env, error::Error, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let entry = tweeq_slint_build::export_ui(&output.join("tweeq-ui"))?;
    let config = || {
        slint_build::CompilerConfiguration::new()
            .with_library_paths(HashMap::from([("tweeq".into(), entry.clone())]))
    };
    slint_build::compile_with_config("app.slint", config())?;
    let directory = PathBuf::from(
        env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets the manifest directory"),
    );
    for example in ["viewport", "modal", "app-tools", "app-shell"] {
        let source = directory.join(format!("{example}.slint"));
        let generated = output.join(format!("{example}.rs"));
        for dependency in slint_build::compile_with_output_path(source, generated, config())? {
            println!("cargo:rerun-if-changed={}", dependency.display());
        }
    }
    Ok(())
}
