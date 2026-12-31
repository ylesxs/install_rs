//! Update only links and registry values whose targets match the verified source.
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use install_rs_bundle::UNINSTALLER_EXE;
use windows::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_CommonStartup, FOLDERID_Desktop, FOLDERID_Programs,
    FOLDERID_PublicDesktop, FOLDERID_Startup,
};
use windows::core::{PCWSTR, w};

use super::{
    IntegrationResult, LAUNCH_ARGUMENT, LinkChoice, Package, Registration, UNINSTALL_KEY,
    shell_path,
};
use crate::i18n::tr;
use crate::installation::directory::{known_folder, wide_path};
use crate::installation::install::Changes;
use crate::installation::upgrade::{Previous, Scope, Source, direct_link, regular};

impl Package {
    pub(in crate::installation) fn relocate_integration(
        &self,
        previous: &Previous,
        key: &Registration,
        changes: &mut Changes,
    ) -> IntegrationResult {
        let scope = previous.scope;
        let legacy = matches!(previous.source, Source::Nsis(_)) || key.migrated_nsis()?;
        if matches!(previous.source, Source::InstallRs(_)) {
            let launcher = previous.root.join(UNINSTALLER_EXE);
            let owns = |path: &Path| {
                regular(path, false)
                    && Self::link_matches(
                        path,
                        &launcher,
                        Some(&self.link_description()),
                        LAUNCH_ARGUMENT,
                    )
                    .unwrap_or(false)
            };
            if !legacy {
                let menu = self.menu_link()?;
                if owns(&menu) {
                    changes.save_link(&menu)?;
                    self.write_link(&menu)?;
                    changes.created_link(&menu);
                }
            }
            for choice in LinkChoice::ALL {
                let Some(original) = key.get(choice.value())? else {
                    continue;
                };
                let link = Path::new(&original);
                let folder = match choice {
                    LinkChoice::Desktop => &FOLDERID_Desktop,
                    LinkChoice::Startup => &FOLDERID_Startup,
                };
                let directory =
                    known_folder(folder).map_err(|_| tr("link.find_directory").to_owned())?;
                let new_link = directory.join(self.link_filename());
                let name = match choice {
                    LinkChoice::Desktop => "DesktopLink",
                    LinkChoice::Startup => "StartupLink",
                };
                let owned = link.parent() == Some(directory.as_path()) && owns(link);
                if owned {
                    changes.save_link(link)?;
                    self.write_link(&new_link)?;
                    changes.created_link(&new_link);
                }
                if !owned || new_link != link {
                    let value_key = Registration::open(scope, &self.key_path(UNINSTALL_KEY), true)?
                        .ok_or_else(|| tr("registry.open").to_owned())?;
                    changes.replace_value(
                        value_key,
                        OsStr::new(name),
                        original,
                        owned.then_some(new_link.as_os_str()),
                    )?;
                }
            }
        }
        if legacy {
            self.relocate_legacy(previous, changes)?;
        }
        Ok(())
    }

    fn relocate_legacy(&self, previous: &Previous, changes: &mut Changes) -> IntegrationResult {
        let settings = &self.receipt.settings;
        let mismatch = || tr("registry.installation_mismatch").to_owned();
        let exe = settings.app_exe.as_deref().ok_or_else(mismatch)?;
        let guid = settings.app_guid.as_deref().ok_or_else(mismatch)?;
        let old = previous.root.join(exe);
        let new = shell_path(&self.root.join(exe));
        let name = &settings.product_name;
        let scope = previous.scope;
        let link_name = format!("{name}.lnk");
        let mut links = Vec::<PathBuf>::new();
        for folder in [
            FOLDERID_Desktop,
            FOLDERID_Startup,
            FOLDERID_PublicDesktop,
            FOLDERID_CommonStartup,
        ] {
            if scope == Scope::User
                && (folder == FOLDERID_PublicDesktop || folder == FOLDERID_CommonStartup)
            {
                continue;
            }
            if let Ok(folder) = known_folder(&folder) {
                links.push(folder.join(&link_name));
            }
        }
        let menu = if scope == Scope::User {
            FOLDERID_Programs
        } else {
            FOLDERID_CommonPrograms
        };
        if let Ok(folder) = known_folder(&menu) {
            links.push(folder.join(&link_name));
            let group = folder.join(name);
            if regular(&group, true) {
                links.push(group.join(&link_name));
                if let Source::Nsis(uninstaller) = &previous.source {
                    for prefix in ["卸载 ", "卸载"] {
                        let link = group.join(format!("{prefix}{name}.lnk"));
                        if direct_link(&link, &previous.root.join(uninstaller), false)? {
                            changes.save_link(&link)?;
                        }
                    }
                }
            }
        }
        for link in links {
            if direct_link(&link, &old, false)? {
                changes.save_link(&link)?;
                self.write_link_to(&link, &new, "")?;
                changes.created_link(&link);
            }
        }

        const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
        if let Some(run) = Registration::open(Scope::User, RUN, false)? {
            for value in [name.as_str(), exe] {
                let wide = wide_path(Path::new(value));
                if let Some(command) = run.get(PCWSTR(wide.as_ptr()))?
                    && (command.eq_ignore_ascii_case(&old)
                        || command
                            .eq_ignore_ascii_case(OsStr::new(&format!("\"{}\"", old.display()))))
                {
                    let writable =
                        Registration::open(Scope::User, RUN, true)?.ok_or_else(mismatch)?;
                    let replacement = OsString::from(format!("\"{}\"", new.display()));
                    changes.replace_value(
                        writable,
                        OsStr::new(value),
                        command,
                        Some(&replacement),
                    )?;
                }
            }
        }
        let path = format!(r"Software\{guid}");
        if let Some(legacy) = Registration::open(scope, &path, false)?
            && let Some(location) = legacy.get(w!("InstallLocation"))?
            && previous.same_folder(Path::new(&location))
        {
            let writable = Registration::open(scope, &path, true)?.ok_or_else(mismatch)?;
            changes.replace_value(
                writable,
                OsStr::new("InstallLocation"),
                location,
                Some(shell_path(&self.root).as_os_str()),
            )?;
        }
        Ok(())
    }
}
