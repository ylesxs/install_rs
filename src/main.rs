#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod config;
mod directory;
mod i18n;
mod install;
mod integration;
mod layout;
mod maintenance;
mod paint;
mod slideshow;
mod theme;
mod window;
mod wizard;

use std::{path::Path, process::ExitCode};

static WELCOME_IMAGE: [u8; include_bytes!("../assets/welcome.png").len()] =
    *include_bytes!("../assets/welcome.png");

fn main() -> ExitCode {
    let result = maintenance::run_if_requested().unwrap_or_else(|| {
        let executable = std::env::current_exe().ok();
        let directory = executable.as_deref().and_then(Path::parent);
        let config = config::SetupConfig::load(directory);
        i18n::init_setup(directory, config.language.as_deref());
        window::run(None, &config.slideshow).map_err(|error| i18n::error("app.open_failed", error))
    });
    if let Err(error) = result {
        i18n::show_dialog(None, &error, i18n::tr("app.title"), i18n::DialogKind::Error);
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
