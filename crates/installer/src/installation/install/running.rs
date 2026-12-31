//! Gracefully close only the application at the verified upgrade location.
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use std::ptr::from_ref;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    ERROR_NO_MORE_FILES, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    QueryFullProcessImageNameW, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging as win;
use windows::core::{BOOL, HRESULT, Owned, PWSTR, Result};

use super::{Control, InstallError, InstallResult};

const EXIT_TIMEOUT: Duration = Duration::from_secs(12);

struct Process {
    id: u32,
    handle: Owned<HANDLE>,
}

impl Process {
    fn matching(id: u32, target: &Path) -> Option<Self> {
        if id == std::process::id() {
            return None;
        }
        // SAFETY: Only request query and wait access. The returned handle is owned here.
        let handle = unsafe {
            Owned::new(
                OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                    false,
                    id,
                )
                .ok()?,
            )
        };
        let mut image = vec![0; 32768];
        let mut len = image.len() as u32;
        // SAFETY: The buffer is writable for len UTF-16 units. The result excludes the NUL.
        unsafe {
            QueryFullProcessImageNameW(
                *handle,
                PROCESS_NAME_WIN32,
                PWSTR(image.as_mut_ptr()),
                &mut len,
            )
            .ok()?;
        }
        let path = OsString::from_wide(&image[..len as usize]);
        path.eq_ignore_ascii_case(target.as_os_str())
            .then_some(Self { id, handle })
    }

    fn exited(&self) -> bool {
        // SAFETY: This process handle has SYNCHRONIZE access and remains owned for the call.
        unsafe { WaitForSingleObject(*self.handle, 0) == WAIT_OBJECT_0 }
    }
}

fn instances(target: &Path) -> Result<Vec<Process>> {
    let mut found = Vec::new();
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: The snapshot remains owned throughout enumeration. The entry size is initialized.
    unsafe {
        let snapshot = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?);
        Process32FirstW(*snapshot, &mut entry)?;
        loop {
            let name = entry
                .szExeFile
                .split(|unit| *unit == 0)
                .next()
                .unwrap_or_default();
            // A basename match only narrows the search. Never message an unverified PID.
            if target
                .file_name()
                .is_some_and(|expected| expected.eq_ignore_ascii_case(OsString::from_wide(name)))
                && let Some(process) = Process::matching(entry.th32ProcessID, target)
            {
                found.push(process);
            }
            if let Err(error) = Process32NextW(*snapshot, &mut entry) {
                if error.code() == HRESULT::from_win32(ERROR_NO_MORE_FILES.0) {
                    break;
                }
                return Err(error);
            }
        }
    }
    Ok(found)
}

unsafe extern "system" fn request_close(hwnd: HWND, data: LPARAM) -> BOOL {
    // SAFETY: EnumWindows is synchronous and data borrows the process list for the call.
    let processes = unsafe { &*(data.0 as *const Vec<Process>) };
    let mut id = 0;
    // SAFETY: HWND is supplied by EnumWindows. The message carries no pointer or user data.
    unsafe {
        win::GetWindowThreadProcessId(hwnd, Some(&mut id));
        if processes
            .iter()
            .any(|process| process.id == id && !process.exited())
            && win::GetWindow(hwnd, win::GW_OWNER).is_err()
        {
            // Electron can keep its browser window hidden in the notification area.
            // Exclude hidden helper windows (e.g. COM) that are not browser windows.
            let mut class = [0; 64];
            let len = win::GetClassNameW(hwnd, &mut class) as usize;
            if win::IsWindowVisible(hwnd).as_bool()
                || class[..len]
                    .iter()
                    .copied()
                    .eq("Chrome_WidgetWin_1".encode_utf16())
            {
                let _ = win::PostMessageW(Some(hwnd), win::WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
    BOOL(1)
}

pub(super) fn close(target: &Path, control: &Control) -> InstallResult {
    let processes = instances(target).map_err(|_| InstallError::in_use())?;
    if processes.is_empty() {
        return Ok(());
    }
    control.checkpoint()?;
    // SAFETY: The process list and its handles outlive the synchronous callback.
    unsafe { win::EnumWindows(Some(request_close), LPARAM(from_ref(&processes) as isize)) }
        .map_err(|_| InstallError::in_use())?;

    // Give the application's own shutdown handlers time to flush data and exit.
    // Never force termination, including when a window vetoes the close request.
    let started = Instant::now();
    while !processes.iter().all(Process::exited) {
        control.checkpoint()?;
        if started.elapsed() >= EXIT_TIMEOUT {
            return Err(InstallError::in_use());
        }
        thread::sleep(Duration::from_millis(100));
    }
    if !instances(target)
        .map_err(|_| InstallError::in_use())?
        .is_empty()
    {
        return Err(InstallError::in_use());
    }
    Ok(())
}
