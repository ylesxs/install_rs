#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod directory;
mod install;
mod integration;
mod layout;
mod maintenance;
mod paint;
mod window;
mod wizard;

use std::process::ExitCode;

use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
use windows::core::{HSTRING, w};

static WELCOME_IMAGE: [u8; include_bytes!("../assets/welcome.png").len()] =
    *include_bytes!("../assets/welcome.png");

fn main() -> ExitCode {
    let result = maintenance::run_if_requested()
        .unwrap_or_else(|| window::run().map_err(|error| format!("无法打开安装向导：{error}")));
    if let Err(error) = result {
        let message = HSTRING::from(error);
        // SAFETY: The message and caption stay valid until the modal dialog returns.
        unsafe { MessageBoxW(None, &message, w!("安装向导"), MB_OK | MB_ICONERROR) };
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
