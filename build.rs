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
    println!("cargo::rerun-if-env-changed=INSTALL_RS_RELEASE_RESOURCE");
    if env::var("CARGO_CFG_TARGET_ENV").ok().as_deref() != Some("msvc") {
        return Ok(());
    }

    if let Some(resource) = env::var_os("INSTALL_RS_RELEASE_RESOURCE").map(PathBuf::from) {
        println!("cargo::rerun-if-changed={}", resource.display());
        // The release resource already contains the process manifest.
        println!("cargo::rustc-link-arg-bin=install-rs=/MANIFEST:NO");
        println!(
            "cargo::rustc-link-arg-bin=install-rs={}",
            resource.display()
        );
    } else {
        // A manifest also declares the per-user execution level for builds run by Cargo.
        println!("cargo::rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo::rustc-link-arg=/MANIFESTUAC:level='asInvoker'");
        println!(concat!(
            "cargo::rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' ",
            "name='Microsoft.Windows.Common-Controls' version='6.0.0.0' ",
            "processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        ));
    }
    Ok(())
}
