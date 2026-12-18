#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod config;
mod i18n;
mod installation;
mod ui;

use std::{process::ExitCode, sync::Arc};

use install_rs_bundle::Bundle;

use installation::{integration::IntegrationResult, maintenance};
use ui::window;

static WELCOME_IMAGE: [u8; include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/welcome.png"
))
.len()] = *include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/welcome.png"
));

fn main() -> ExitCode {
    if let Err(error) = run() {
        i18n::show_dialog(None, &error, i18n::tr("app.title"), i18n::DialogKind::Error);
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

fn run() -> IntegrationResult {
    let executable = std::env::current_exe()
        .map_err(|error| i18n::error("maintenance.locate_program", error))?;
    let bundle = Bundle::open(&executable)
        .map_err(|error| i18n::error("app.read_bundle", error))?
        .map(Arc::new);
    if let Some(result) = maintenance::run_if_requested(&executable, bundle.as_deref()) {
        return result;
    }
    let directory = executable.parent();
    let config = config::SetupConfig::load(bundle.as_deref());
    i18n::init_setup(directory, config.language.as_deref(), bundle.as_deref());
    let bundle = bundle.ok_or_else(|| i18n::tr("app.missing_bundle").to_owned())?;
    window::run(None, &config, Some(bundle)).map_err(|error| i18n::error("app.open_failed", error))
}
