#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod config;
mod directory;
mod i18n;
mod install;
mod integration;
mod layout;
mod maintenance;
mod paint;
mod receipt;
mod slideshow;
mod theme;
mod window;
mod wizard;

use std::{process::ExitCode, sync::Arc};

use install_rs::bundle::Bundle;

static WELCOME_IMAGE: [u8; include_bytes!("../assets/welcome.png").len()] =
    *include_bytes!("../assets/welcome.png");

fn main() -> ExitCode {
    if let Err(error) = run() {
        i18n::show_dialog(None, &error, i18n::tr("app.title"), i18n::DialogKind::Error);
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

fn run() -> integration::IntegrationResult {
    let executable = std::env::current_exe()
        .map_err(|error| i18n::error("maintenance.locate_program", error))?;
    let bundle = Bundle::open(&executable)
        .map_err(|error| i18n::error("app.read_bundle", error))?
        .map(Arc::new);
    if let Some(result) = maintenance::run_if_requested(&executable, bundle.as_deref()) {
        return result;
    }
    let directory = executable.parent();
    let config = bundle.as_deref().map_or_else(
        || config::SetupConfig::load(directory),
        config::SetupConfig::load_bundle,
    );
    i18n::init_setup(directory, config.language.as_deref(), bundle.as_deref());
    window::run(None, &config.slideshow, bundle)
        .map_err(|error| i18n::error("app.open_failed", error))
}
