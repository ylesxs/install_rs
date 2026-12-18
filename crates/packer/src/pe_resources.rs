use std::io;
use std::path::Path;
use std::slice;

use windows::Win32::Foundation::{FreeLibrary, HMODULE, HRSRC};
use windows::Win32::System::LibraryLoader::{
    BeginUpdateResourceW, EndUpdateResourceW, EnumResourceNamesW, FindResourceExW, FindResourceW,
    LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE, LoadLibraryExW, LoadResource,
    LockResource, SizeofResource, UpdateResourceW,
};
use windows::Win32::UI::WindowsAndMessaging::{RT_GROUP_ICON, RT_ICON, RT_VERSION};
use windows::core::{BOOL, PCWSTR, Result};

use crate::{version_info, wide_path};

const ICON_GROUP_ID: PCWSTR = PCWSTR(1_u16 as _);
const ICON_DIRECTORY_ENTRY_SIZE: usize = 14;
const VERSION_ID: PCWSTR = PCWSTR(1_u16 as _);
// The distribution template declares LANGUAGE 9, 1 in package-windows.ps1.
const VERSION_LANGUAGE: u16 = 0x0409;

pub(crate) fn configure(
    template: &Path,
    application: Option<&Path>,
    app_name: Option<&str>,
) -> io::Result<()> {
    let image = application.and_then(|path| ResourceModule::open(path).ok());
    let group = image.as_ref().and_then(ResourceModule::first_icon_group);
    let icons = image
        .as_ref()
        .zip(group.as_deref())
        .and_then(|(image, group)| image.icon_frames(group))
        .zip(group.as_deref());
    let version = app_name
        .map(|name| {
            let module = ResourceModule::open(template)?;
            // SAFETY: The staging image is mapped for reading and both resource IDs are constants.
            let resource = unsafe {
                FindResourceExW(Some(module.0), RT_VERSION, VERSION_ID, VERSION_LANGUAGE)
            };
            let data = module.bytes(resource).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "installer template is missing its version resource",
                )
            })?;
            version_info::rename(data, name)
        })
        .transpose()?;
    if icons.is_none() && version.is_none() {
        return Ok(());
    }

    let template = wide_path(template);
    // SAFETY: The template is a closed staging file. Resource IDs are valid and
    // data stays live through EndUpdateResourceW, which releases the update handle.
    unsafe {
        let update = BeginUpdateResourceW(PCWSTR(template.as_ptr()), false)?;
        let write = |kind, name, language, data: &[u8]| {
            UpdateResourceW(
                update,
                kind,
                name,
                language,
                Some(data.as_ptr().cast()),
                data.len() as u32,
            )
        };
        let result = (|| -> Result<()> {
            if let Some((frames, group)) = icons {
                for (id, data) in frames {
                    write(RT_ICON, id, 0, data)?;
                }
                write(RT_GROUP_ICON, ICON_GROUP_ID, 0, group)?;
            }
            if let Some(data) = &version {
                write(RT_VERSION, VERSION_ID, VERSION_LANGUAGE, data)?;
            }
            Ok(())
        })();
        let finish = EndUpdateResourceW(update, result.is_err());
        result.and(finish).map_err(Into::into)
    }
}

struct ResourceModule(HMODULE);

impl ResourceModule {
    fn open(path: &Path) -> Result<Self> {
        let path = wide_path(path);
        // SAFETY: The absolute path is NUL-terminated. Both flags map resources without
        // executing code and allow reading either Windows architecture.
        unsafe {
            LoadLibraryExW(
                PCWSTR(path.as_ptr()),
                None,
                LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
            )
            .map(Self)
        }
    }

    fn first_icon_group(&self) -> Option<Vec<u8>> {
        let mut state = (self, None::<Vec<u8>>);
        // SAFETY: Windows calls the callback synchronously with the same state pointer.
        unsafe {
            let _ = EnumResourceNamesW(
                Some(self.0),
                RT_GROUP_ICON,
                Some(read_first_group),
                (&raw mut state) as isize,
            );
        }
        state.1
    }

    fn icon_frames(&self, group: &[u8]) -> Option<Vec<(PCWSTR, &[u8])>> {
        // A group icon begins with the reserved field, type, and frame count.
        let [0, 0, 1, 0, count_low, count_high, entries @ ..] = group else {
            return None;
        };
        let count = usize::from(u16::from_le_bytes([*count_low, *count_high]));
        let (entries, trailing) = entries.as_chunks::<ICON_DIRECTORY_ENTRY_SIZE>();
        if count == 0 || entries.len() != count || !trailing.is_empty() {
            return None;
        }

        entries
            .iter()
            .map(|entry| {
                let length = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]);
                let id = u16::from_le_bytes([entry[12], entry[13]]);
                if id == 0 {
                    return None;
                }
                let name = PCWSTR(id as _);
                let data = self.read(name, RT_ICON)?;
                (data.len() == length as usize).then_some((name, data))
            })
            .collect()
    }

    fn read(&self, name: PCWSTR, kind: PCWSTR) -> Option<&[u8]> {
        // SAFETY: Names are resource IDs or Windows-owned pointers valid for this call.
        let resource = unsafe { FindResourceW(Some(self.0), name, kind) };
        self.bytes(resource)
    }

    fn bytes(&self, resource: HRSRC) -> Option<&[u8]> {
        if resource.0.is_null() {
            return None;
        }
        // SAFETY: The resource belongs to this module and its data lives until it is freed.
        unsafe {
            let size = SizeofResource(Some(self.0), resource) as usize;
            if size == 0 || size > isize::MAX as usize {
                return None;
            }
            let memory = LoadResource(Some(self.0), resource).ok()?;
            let start = LockResource(memory).cast::<u8>();
            (!start.is_null()).then(|| slice::from_raw_parts(start, size))
        }
    }
}

impl Drop for ResourceModule {
    fn drop(&mut self) {
        // SAFETY: This handle is owned by ResourceModule and was obtained by LoadLibraryExW.
        let _ = unsafe { FreeLibrary(self.0) };
    }
}

unsafe extern "system" fn read_first_group(
    _: HMODULE,
    kind: PCWSTR,
    name: PCWSTR,
    state: isize,
) -> BOOL {
    // SAFETY: The caller gives Windows an exclusive reference to the tuple.
    let (module, group) = unsafe { &mut *(state as *mut (&ResourceModule, Option<Vec<u8>>)) };
    *group = module.read(name, kind).map(<[u8]>::to_vec);
    false.into()
}
