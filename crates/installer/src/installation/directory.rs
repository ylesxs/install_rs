use std::cell::Cell;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::ErrorKind;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{self, Component, Path, PathBuf, Prefix};

use install_rs_bundle::Settings;
use windows::Win32::Foundation::{E_UNEXPECTED, ERROR_CANCELLED, HINSTANCE, HWND, WPARAM};
use windows::Win32::Graphics::Gdi::{self as gdi, HFONT, HGDIOBJ};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOS_DONTADDTORECENT, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST,
    FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem, KNOWN_FOLDER_FLAG,
    SHCreateItemFromParsingName, SHGetKnownFolderPath, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging as win;
use windows::core::{Error, GUID, HRESULT, PCWSTR, PWSTR, Result, w};

use crate::i18n::{tr, wide};
use crate::ui::layout::scale;

pub(crate) const EDIT_ID: u16 = 108;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DirectoryError {
    Empty,
    AbsoluteRequired,
    InvalidName,
    FileInPath,
    Inaccessible,
    PickerUnavailable,
}

impl DirectoryError {
    pub(crate) fn message(self) -> &'static str {
        tr(match self {
            Self::Empty => "directory.empty",
            Self::AbsoluteRequired => "directory.absolute",
            Self::InvalidName => "directory.invalid",
            Self::FileInPath => "directory.file_in_path",
            Self::Inaccessible => "directory.inaccessible",
            Self::PickerUnavailable => "directory.picker_unavailable",
        })
    }
}

pub(crate) fn validate(path: &Path) -> std::result::Result<(), DirectoryError> {
    resolve(path).map(|_| ())
}

pub(crate) struct ResolvedDirectory {
    pub(crate) path: PathBuf,
    pub(crate) existing_parent: PathBuf,
}

pub(crate) fn resolve(path: &Path) -> std::result::Result<ResolvedDirectory, DirectoryError> {
    check_path(path)?;
    let resolved = path::absolute(path).map_err(|_| DirectoryError::InvalidName)?;
    let normalized: PathBuf = resolved.components().collect();

    for candidate in normalized.ancestors().take_while(|path| path.is_absolute()) {
        match fs::metadata(candidate) {
            Ok(metadata) if metadata.is_dir() => {
                let existing_parent = candidate.to_owned();
                return Ok(ResolvedDirectory {
                    path: normalized,
                    existing_parent,
                });
            }
            Ok(_) => return Err(DirectoryError::FileInPath),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                if fs::symlink_metadata(candidate).is_ok() {
                    return Err(DirectoryError::Inaccessible);
                }
            }
            Err(error) if error.kind() == ErrorKind::NotADirectory => {
                return Err(DirectoryError::FileInPath);
            }
            Err(_) => return Err(DirectoryError::Inaccessible),
        }
    }
    Err(DirectoryError::Inaccessible)
}

fn check_path(path: &Path) -> std::result::Result<(), DirectoryError> {
    if path.as_os_str().to_string_lossy().trim().is_empty() {
        return Err(DirectoryError::Empty);
    }
    if !path.is_absolute() {
        return Err(DirectoryError::AbsoluteRequired);
    }
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return Err(DirectoryError::AbsoluteRequired);
    };
    match prefix.kind() {
        Prefix::Disk(_) | Prefix::VerbatimDisk(_) => {}
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
            if invalid_characters(server) || invalid_characters(share) {
                return Err(DirectoryError::InvalidName);
            }
        }
        _ => return Err(DirectoryError::AbsoluteRequired),
    }

    for component in components {
        if let Component::Normal(name) = component
            && invalid_name(name)
        {
            return Err(DirectoryError::InvalidName);
        }
        if prefix.kind().is_verbatim()
            && matches!(component, Component::CurDir | Component::ParentDir)
        {
            return Err(DirectoryError::InvalidName);
        }
    }
    Ok(())
}

fn invalid_characters(name: &OsStr) -> bool {
    name.is_empty()
        || name
            .to_string_lossy()
            .contains(|c| c <= '\u{1f}' || "<>:\"/\\|?*".contains(c))
}

fn invalid_name(name: &OsStr) -> bool {
    let text = name.to_string_lossy();
    if invalid_characters(name) || text.ends_with([' ', '.']) {
        return true;
    }
    let stem = text
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}

fn default_directory(settings: Option<&Settings>) -> Option<PathBuf> {
    if let Some(settings) = settings
        && let Some(configured) = &settings.default_install_path
        && let Some(path) = expand_directory(configured)
        && check_path(&path).is_ok()
    {
        return Some(path);
    }

    let folder = settings.map_or("InstallRs", |settings| settings.install_folder.as_str());
    known_folder(&FOLDERID_LocalAppData)
        .ok()
        .map(|path| path.join(folder))
}

fn expand_directory(configured: &str) -> Option<PathBuf> {
    let source = wide_path(Path::new(configured));
    let source = PCWSTR(source.as_ptr());
    // SAFETY: The source is NUL-terminated. Both calls use a buffer of the specified size.
    unsafe {
        let length = ExpandEnvironmentStringsW(source, None);
        if length == 0 || length > 32_768 {
            return None;
        }
        let mut buffer = vec![0; length as usize];
        let written = ExpandEnvironmentStringsW(source, Some(&mut buffer));
        if written == 0 || written > length {
            return None;
        }
        Some(OsString::from_wide(&buffer[..written as usize - 1]).into())
    }
}

pub(crate) fn known_folder(folder: &GUID) -> Result<PathBuf> {
    // SAFETY: Query the current user's known folder. The shell allocates the returned string.
    unsafe {
        let raw = SHGetKnownFolderPath(folder, KNOWN_FOLDER_FLAG(0), None)?;
        take_shell_path(raw).ok_or_else(|| Error::new(E_UNEXPECTED, tr("directory.empty_known")))
    }
}

pub(crate) fn browse(owner: HWND, current: &Path) -> Result<Option<PathBuf>> {
    let _apartment = Apartment::enter()?;
    // SAFETY: The installer invokes this on its UI thread, which owns the modal dialog.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let options = dialog.GetOptions()?;
        dialog.SetOptions(
            options
                | FOS_PICKFOLDERS
                | FOS_FORCEFILESYSTEM
                | FOS_PATHMUSTEXIST
                | FOS_DONTADDTORECENT,
        )?;
        dialog.SetTitle(wide("directory.choose"))?;
        dialog.SetOkButtonLabel(wide("directory.choose_button"))?;

        if let Ok(current) = resolve(current) {
            let name = wide_path(&current.existing_parent);
            if let Ok(folder) =
                SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(name.as_ptr()), None)
            {
                let _ = dialog.SetFolder(&folder);
            }
        }

        if let Err(error) = dialog.Show(Some(owner)) {
            return if error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
                Ok(None)
            } else {
                Err(error)
            };
        }
        let raw = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        take_shell_path(raw)
            .map(Some)
            .ok_or_else(|| Error::new(E_UNEXPECTED, tr("directory.empty_chosen")))
    }
}

pub(crate) struct Apartment(std::marker::PhantomData<*const ()>);

impl Apartment {
    pub(crate) fn enter() -> Result<Self> {
        // SAFETY: The guard holds a reference to the calling thread's COM apartment.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        Ok(Self(std::marker::PhantomData))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: This guard runs on the thread that initialized COM after its objects are released.
        unsafe { CoUninitialize() };
    }
}

// The string must be an owned, null-terminated allocation returned by a shell path API.
unsafe fn take_shell_path(raw: PWSTR) -> Option<PathBuf> {
    if raw.is_null() {
        return None;
    }
    // SAFETY: The allocation is read and freed with the shell's allocator exactly once.
    unsafe {
        let path = PathBuf::from(OsString::from_wide(raw.as_wide()));
        CoTaskMemFree(Some(raw.0.cast()));
        Some(path)
    }
}

pub(crate) fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub(crate) struct DirectoryEdit {
    pub(crate) hwnd: HWND,
    font: Cell<HFONT>,
}

impl DirectoryEdit {
    pub(crate) fn new(
        parent: HWND,
        instance: HINSTANCE,
        dpi: u32,
        settings: Option<&Settings>,
    ) -> Result<Self> {
        let initial_path = wide_path(&default_directory(settings).unwrap_or_default());
        // SAFETY: `parent` belongs to this UI thread and hmenu supplies a child control ID.
        let hwnd = unsafe {
            win::CreateWindowExW(
                win::WINDOW_EX_STYLE::default(),
                w!("EDIT"),
                PCWSTR(initial_path.as_ptr()),
                win::WS_CHILD | win::WS_TABSTOP | win::WINDOW_STYLE(win::ES_AUTOHSCROLL as u32),
                0,
                0,
                0,
                0,
                Some(parent),
                Some(win::HMENU(EDIT_ID as usize as *mut _)),
                Some(instance),
                None,
            )?
        };
        let edit = Self {
            hwnd,
            font: Cell::new(HFONT::default()),
        };
        edit.set_dpi(dpi);
        Ok(edit)
    }

    pub(crate) fn set_dpi(&self, dpi: u32) {
        // SAFETY: Switch the UI-thread edit to a new owned font before deleting its old font.
        unsafe {
            let font = gdi::CreateFontW(
                -scale(14, dpi),
                0,
                0,
                0,
                gdi::FW_NORMAL.0 as i32,
                0,
                0,
                0,
                gdi::DEFAULT_CHARSET,
                gdi::OUT_DEFAULT_PRECIS,
                gdi::CLIP_DEFAULT_PRECIS,
                gdi::CLEARTYPE_QUALITY,
                0,
                w!("Microsoft YaHei UI"),
            );
            if font.is_invalid() {
                return;
            }
            win::SendMessageW(
                self.hwnd,
                win::WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                None,
            );
            let previous = self.font.replace(font);
            if !previous.is_invalid() {
                let _ = gdi::DeleteObject(HGDIOBJ(previous.0));
            }
        }
    }

    pub(crate) fn path(&self) -> PathBuf {
        // SAFETY: The single-line edit is read on its owning thread.
        unsafe {
            let length = win::GetWindowTextLengthW(self.hwnd) as usize;
            let mut buffer = vec![0; length + 1];
            let count = win::GetWindowTextW(self.hwnd, &mut buffer) as usize;
            PathBuf::from(OsString::from_wide(&buffer[..count]))
        }
    }

    pub(crate) fn set_path(&self, path: &Path) -> Result<()> {
        let text = wide_path(path);
        // SAFETY: The UTF-16 buffer lives through the synchronous call on this edit HWND.
        unsafe { win::SetWindowTextW(self.hwnd, PCWSTR(text.as_ptr())) }
    }
}

impl Drop for DirectoryEdit {
    fn drop(&mut self) {
        let font = self.font.get();
        if !font.is_invalid() {
            // SAFETY: The installer destroys the parent and its edit before releasing their font.
            let _ = unsafe { gdi::DeleteObject(HGDIOBJ(font.0)) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_the_application_folder_under_local_app_data() {
        let local_app_data = known_folder(&FOLDERID_LocalAppData).unwrap();
        let settings = Settings::parse("product_name=示例应用 My App").unwrap();
        assert_eq!(
            default_directory(Some(&settings)),
            Some(local_app_data.join("示例应用 My App"))
        );

        let settings = Settings::parse("product_name=Demo\ninstall_folder=Custom Folder").unwrap();
        assert_eq!(
            default_directory(Some(&settings)),
            Some(local_app_data.join("Custom Folder"))
        );

        let settings =
            Settings::parse("product_name=Demo\ndefault_install_path=C:\\Apps\\Demo").unwrap();
        assert_eq!(
            default_directory(Some(&settings)),
            Some(PathBuf::from(r"C:\Apps\Demo"))
        );
    }

    #[test]
    fn accepts_chinese_spaces_and_unc_paths() {
        for path in [
            r"C:\安装应用\My App",
            r"\\server\share\安装 目录",
            r"\\?\C:\安装目录\My App",
        ] {
            assert_eq!(check_path(Path::new(path)), Ok(()), "{path}");
        }
    }

    #[test]
    fn rejects_relative_and_device_paths() {
        for path in [
            r"Apps\InstallRs",
            r"C:InstallRs",
            r"\InstallRs",
            r"\\.\C:\InstallRs",
        ] {
            assert_eq!(
                check_path(Path::new(path)),
                Err(DirectoryError::AbsoluteRequired),
                "{path}"
            );
        }
        assert_eq!(check_path(Path::new("   ")), Err(DirectoryError::Empty));
    }

    #[test]
    fn rejects_invalid_characters_and_reserved_names() {
        for path in [
            r"C:\Install?Rs",
            r"C:\Apps\NUL.txt",
            r"C:\Apps\COM¹",
            r"C:\Apps\name.",
            r"C:\Apps\name ",
        ] {
            assert_eq!(
                check_path(Path::new(path)),
                Err(DirectoryError::InvalidName),
                "{path}"
            );
        }
    }

    #[test]
    fn accepts_a_new_directory_under_an_existing_parent() -> std::io::Result<()> {
        let exe = std::env::current_exe()?;
        let folder = exe.with_file_name("安装目录 My App");
        assert_eq!(validate(&folder), Ok(()));
        Ok(())
    }

    #[test]
    fn rejects_a_file_as_the_directory_or_as_its_parent() -> std::io::Result<()> {
        let exe = std::env::current_exe()?;
        assert_eq!(validate(&exe), Err(DirectoryError::FileInPath));
        assert_eq!(
            validate(&exe.join("child")),
            Err(DirectoryError::FileInPath)
        );
        Ok(())
    }
}
