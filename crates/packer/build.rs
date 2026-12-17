use std::env;
use std::fs;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = PathBuf::from(env::var_os("OUT_DIR").ok_or("Cargo did not set OUT_DIR")?);
    let mut templates = String::new();
    for architecture in ["X86", "X64"] {
        let setting = format!("INSTALL_RS_TEMPLATE_{architecture}");
        println!("cargo::rerun-if-env-changed={setting}");
        let template = if let Some(path) = env::var_os(&setting).map(PathBuf::from) {
            println!("cargo::rerun-if-changed={}", path.display());
            format!("Some(include_bytes!({:?}))", path.to_string_lossy())
        } else {
            "None".to_owned()
        };
        templates.push_str(&format!(
            "const {architecture}: Option<&[u8]> = {template};\n"
        ));
    }
    fs::write(output.join("pack_templates.rs"), templates)?;
    if env::var("CARGO_CFG_TARGET_ENV").ok().as_deref() == Some("msvc") {
        println!("cargo::rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo::rustc-link-arg=/MANIFESTUAC:level='asInvoker'");
    }
    Ok(())
}
