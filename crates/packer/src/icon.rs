use std::path::Path;
use std::slice;

use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{
    BeginUpdateResourceW, EndUpdateResourceW, EnumResourceNamesW, FindResourceW,
    LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE, LoadLibraryExW, LoadResource,
    LockResource, SizeofResource, UpdateResourceW,
};
use windows::Win32::UI::WindowsAndMessaging::{RT_GROUP_ICON, RT_ICON};
use windows::core::{BOOL, PCWSTR, Result};

use crate::wide_path;

const ICON_GROUP_ID: PCWSTR = PCWSTR(1_u16 as _);
const ICON_DIRECTORY_ENTRY_SIZE: usize = 14;

pub(crate) fn inherit(template: &Path, application: &Path) -> Result<()> {
    let application = wide_path(application);
    // SAFETY: The absolute path is NUL-terminated. Both flags map resources without
    // executing application code and allow reading either Windows architecture.
    let image = unsafe {
        LoadLibraryExW(
            PCWSTR(application.as_ptr()),
            None,
            LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
        )
    };
    let Ok(image) = image.map(ResourceModule) else {
        return Ok(());
    };
    let Some(group) = image.first_icon_group() else {
        return Ok(());
    };
    let Some(icons) = image.icon_frames(&group) else {
        return Ok(());
    };

    let template = wide_path(template);
    // SAFETY: The template is a closed staging file. The group and frame data stay
    // alive through EndUpdateResourceW, and the update handle is always released.
    unsafe {
        let update = BeginUpdateResourceW(PCWSTR(template.as_ptr()), false)?;
        let result = (|| {
            for (id, data) in icons {
                UpdateResourceW(
                    update,
                    RT_ICON,
                    id,
                    0,
                    Some(data.as_ptr().cast()),
                    data.len() as u32,
                )?;
            }
            UpdateResourceW(
                update,
                RT_GROUP_ICON,
                ICON_GROUP_ID,
                0,
                Some(group.as_ptr().cast()),
                group.len() as u32,
            )
        })();
        let finish = EndUpdateResourceW(update, result.is_err());
        result.and(finish)
    }
}

struct ResourceModule(HMODULE);

impl ResourceModule {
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
        // SAFETY: Names are resource IDs or Windows-owned pointers valid for this
        // call. The returned bytes belong to the module and live until it is freed.
        unsafe {
            let resource = FindResourceW(Some(self.0), name, kind);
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
