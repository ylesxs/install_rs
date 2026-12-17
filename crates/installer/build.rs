use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo::rerun-if-env-changed=INSTALL_RS_RELEASE_RESOURCE");
    if env::var("CARGO_CFG_TARGET_ENV").ok().as_deref() != Some("msvc") {
        return;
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
}
