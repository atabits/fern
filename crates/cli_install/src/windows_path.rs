//! Preserve the registry value type and raw %VARIABLE% references. setx also
//! truncates long values, so write only HKCU\\Environment directly.
use std::path::Path;

use anyhow::{Context as _, Result, ensure};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, LPARAM, WPARAM};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_EXPAND_SZ,
    REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteValueW,
    RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};
use windows::core::{HSTRING, w};

use super::path_entries;

struct Environment(HKEY);

impl Drop for Environment {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

impl Environment {
    fn open(create: bool) -> Result<Option<Self>> {
        let mut key = HKEY::default();
        unsafe {
            if create {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    w!("Environment"),
                    None,
                    None,
                    REG_OPTION_NON_VOLATILE,
                    KEY_QUERY_VALUE | KEY_SET_VALUE,
                    None,
                    &mut key,
                    None,
                )
                .ok()?;
            } else {
                let code = RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    w!("Environment"),
                    None,
                    KEY_QUERY_VALUE,
                    &mut key,
                );
                if code == ERROR_FILE_NOT_FOUND {
                    return Ok(None);
                }
                code.ok()?;
            }
        }
        Ok(Some(Self(key)))
    }

    fn read(&self) -> Result<(REG_VALUE_TYPE, String)> {
        let mut kind = REG_VALUE_TYPE::default();
        let mut len = 0;
        unsafe {
            let code = RegQueryValueExW(
                self.0,
                w!("Path"),
                None,
                Some(&mut kind),
                None,
                Some(&mut len),
            );
            if code == ERROR_FILE_NOT_FOUND {
                return Ok((REG_EXPAND_SZ, String::new()));
            }
            code.ok()?;
        }
        ensure!(len <= 65536 && len % 2 == 0, "invalid user PATH length");
        let mut data = vec![0u16; len as usize / 2 + 1];
        unsafe {
            RegQueryValueExW(
                self.0,
                w!("Path"),
                None,
                Some(&mut kind),
                Some(data.as_mut_ptr().cast()),
                Some(&mut len),
            )
            .ok()?;
        }
        ensure!(
            kind == REG_EXPAND_SZ || kind == REG_SZ,
            "unexpected user PATH type"
        );
        data.truncate(len as usize / 2);
        let value = String::from_utf16(&data)?;
        let value = value.trim_end_matches('\0');
        ensure!(!value.contains('\0'), "invalid user PATH");
        Ok((kind, value.to_owned()))
    }

    fn write(&self, before: &(REG_VALUE_TYPE, String), value: &str) -> Result<()> {
        ensure!(
            &self.read()? == before,
            "user PATH changed during installation"
        );
        let bytes: Vec<_> = value
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        ensure!(bytes.len() <= 65534, "user PATH is too long");
        unsafe {
            if value.is_empty() {
                RegDeleteValueW(self.0, w!("Path")).ok()?;
            } else {
                RegSetValueExW(self.0, w!("Path"), None, before.0, Some(&bytes)).ok()?;
            }
            let _ = SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(w!("Environment").as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                1000,
                None,
            );
        }
        Ok(())
    }
}

fn includes((kind, value): &(REG_VALUE_TYPE, String), dir: &str) -> Result<bool> {
    if *kind == REG_SZ {
        return Ok(path_entries::contains(value, dir));
    }
    let mut buffer = vec![0u16; 32768];
    let len =
        unsafe { ExpandEnvironmentStringsW(&HSTRING::from(value), Some(&mut buffer)) } as usize;
    ensure!(len > 0 && len <= buffer.len(), "could not expand user PATH");
    Ok(path_entries::contains(
        &String::from_utf16(&buffer[..len - 1])?,
        dir,
    ))
}

pub(super) fn contains(dir: &Path) -> Result<bool> {
    let Some(key) = Environment::open(false)? else {
        return Ok(false);
    };
    includes(&key.read()?, dir.to_str().context("invalid CLI directory")?)
}

pub(super) fn add(dir: &Path) -> Result<bool> {
    let dir = dir.to_str().context("invalid CLI directory")?;
    ensure!(
        !dir.contains([';', '%']),
        "CLI directory cannot be represented in user PATH"
    );
    let key = Environment::open(true)?.context("missing user environment")?;
    let before = key.read()?;
    if includes(&before, dir)? {
        return Ok(false);
    }
    key.write(&before, &path_entries::append(&before.1, dir))?;
    Ok(true)
}

pub(super) fn remove(dir: &Path) -> Result<()> {
    let dir = dir.to_str().context("invalid CLI directory")?;
    let key = Environment::open(true)?.context("missing user environment")?;
    let before = key.read()?;
    if let Some(after) = path_entries::remove(&before.1, dir) {
        key.write(&before, &after)?;
    }
    Ok(())
}
