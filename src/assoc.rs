//! ファイルの関連付け（Windows）。
//!
//! 管理者権限の要らない HKEY_CURRENT_USER に、このアプリで開ける形式を登録する。
//! 既定のアプリにするのは、Windows の設定の画面で使う人が選ぶ（Windows 10 以降の決まりで、
//! アプリからは決められない）。登録には実行ファイルの場所が入るので、移したら登録し直す。

// Linux では、まだ画面を出さないので使わない。
#![cfg_attr(not(windows), allow(dead_code))]

use std::path::Path;

use crate::app_info::{APP_ID, APP_NAME};
use crate::file_list::IMAGE_EXTENSIONS;

/// この OS で関連付けの画面を出すか。Linux は段階6で入れる。
pub const SUPPORTED: bool = cfg!(windows);

const CLASSES: &str = r"Software\Classes";
const REGISTERED_APPLICATIONS: &str = r"Software\RegisteredApplications";

/// 今の登録の様子。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Status {
    /// `IMAGE_EXTENSIONS` と同じ順で、登録してあるか。
    pub registered: Vec<bool>,
    /// 登録が、今動いている実行ファイルとは別の場所を指している。
    pub other_exe: bool,
}

impl Status {
    pub fn any(&self) -> bool {
        self.registered.contains(&true)
    }
}

/// レジストリに書く値（HKEY_CURRENT_USER から）。名前が空なら、キーの既定の値。
#[derive(Debug, Clone, PartialEq)]
struct Entry {
    key: String,
    name: String,
    value: String,
}

fn prog_id(ext: &str) -> String {
    format!("{APP_NAME}.{ext}")
}

fn app_key() -> String {
    format!(r"Software\{APP_NAME}")
}

fn capabilities_key() -> String {
    format!(r"{}\Capabilities", app_key())
}

/// 「PCでアプリを選択する」で選んだときに Windows が使うキー。場所ではなくファイル名で決まるので、
/// 前の場所のまま残っていると、同じ名前の実行ファイルを選び直しても開けない。
fn application_key(exe: &Path) -> String {
    let name = exe
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| format!("{APP_ID}.exe"));
    format!(r"{CLASSES}\Applications\{name}")
}

fn open_with_key(ext: &str) -> String {
    format!(r"{CLASSES}\.{ext}\OpenWithProgids")
}

fn open_command(exe: &Path) -> String {
    format!("\"{}\" \"%1\"", exe.display())
}

fn entries(exe: &Path, extensions: &[&str]) -> Vec<Entry> {
    let entry = |key: &str, name: &str, value: &str| Entry {
        key: key.to_owned(),
        name: name.to_owned(),
        value: value.to_owned(),
    };
    let command = open_command(exe);
    let icon = format!("\"{}\",0", exe.display());
    let app = application_key(exe);
    let capabilities = capabilities_key();

    let mut out = vec![
        entry(&app, "FriendlyAppName", APP_NAME),
        entry(&format!(r"{app}\shell\open\command"), "", &command),
        entry(&capabilities, "ApplicationName", APP_NAME),
        entry(&capabilities, "ApplicationDescription", APP_NAME),
        entry(&capabilities, "ApplicationIcon", &icon),
        entry(REGISTERED_APPLICATIONS, APP_NAME, &capabilities),
    ];
    for ext in extensions {
        let id = prog_id(ext);
        let class = format!(r"{CLASSES}\{id}");
        out.extend([
            entry(&class, "", &format!("{} - {APP_NAME}", ext.to_uppercase())),
            entry(&format!(r"{class}\DefaultIcon"), "", &icon),
            entry(&format!(r"{class}\shell\open\command"), "", &command),
            entry(&open_with_key(ext), &id, ""),
            entry(
                &format!(r"{capabilities}\FileAssociations"),
                &format!(".{ext}"),
                &id,
            ),
            entry(&format!(r"{app}\SupportedTypes"), &format!(".{ext}"), ""),
        ]);
    }
    out
}

#[cfg(windows)]
pub use win::{open_settings, register, status, unregister};

#[cfg(not(windows))]
mod other {
    use super::Status;

    pub fn status() -> Status {
        Status {
            registered: vec![false; super::IMAGE_EXTENSIONS.len()],
            other_exe: false,
        }
    }

    fn unsupported<T>() -> Result<T, String> {
        Err("not supported on this OS yet".to_owned())
    }

    pub fn register(_extensions: &[&str]) -> Result<(), String> {
        unsupported()
    }

    pub fn unregister() -> Result<(), String> {
        unsupported()
    }

    pub fn open_settings() -> Result<(), String> {
        unsupported()
    }
}
#[cfg(not(windows))]
pub use other::{open_settings, register, status, unregister};

#[cfg(windows)]
mod win {
    use std::path::PathBuf;

    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW,
        RegSetKeyValueW,
    };
    use windows::Win32::UI::Shell::{
        SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, ShellExecuteW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{HSTRING, PCWSTR, w};

    use super::*;

    fn exe() -> Result<PathBuf, String> {
        std::env::current_exe().map_err(|e| e.to_string())
    }

    /// 無いものを消そうとしたときは、消えているので成功とみなす。
    fn check(result: WIN32_ERROR, key: &str) -> Result<(), String> {
        if result == ERROR_SUCCESS || result == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        Err(format!("{key}: {}", result.to_hresult().message()))
    }

    fn write(e: &Entry) -> Result<(), String> {
        let value: Vec<u16> = e.value.encode_utf16().chain([0]).collect();
        // SAFETY: value は呼び出しの間有効で、大きさは終わりの 0 を含むバイト数。
        let result = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(&e.key),
                &HSTRING::from(&e.name),
                REG_SZ.0,
                Some(value.as_ptr().cast()),
                (value.len() * 2) as u32,
            )
        };
        if result == ERROR_FILE_NOT_FOUND {
            return Err(format!("{}: {}", e.key, result.to_hresult().message()));
        }
        check(result, &e.key)
    }

    fn read(key: &str, name: &str) -> Option<String> {
        let (key, name) = (HSTRING::from(key), HSTRING::from(name));
        let mut size = 0u32;
        // SAFETY: 1回目は大きさだけを尋ね、2回目はその大きさの領域に書かせる。
        unsafe {
            let get = |data: Option<*mut core::ffi::c_void>, size: &mut u32| {
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    &key,
                    &name,
                    RRF_RT_REG_SZ,
                    None,
                    data,
                    Some(size),
                )
            };
            if get(None, &mut size) != ERROR_SUCCESS {
                return None;
            }
            let mut buf = vec![0u16; (size as usize).div_ceil(2)];
            if get(Some(buf.as_mut_ptr().cast()), &mut size) != ERROR_SUCCESS {
                return None;
            }
            buf.truncate(size as usize / 2);
            Some(
                String::from_utf16_lossy(&buf)
                    .trim_end_matches('\0')
                    .to_owned(),
            )
        }
    }

    fn delete_tree(key: &str) -> Result<(), String> {
        // SAFETY: このアプリの名前の付いたキーだけを渡している。
        check(
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key)) },
            key,
        )
    }

    fn delete_value(key: &str, name: &str) -> Result<(), String> {
        // SAFETY: 文字列は呼び出しの間有効。
        let result = unsafe {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name))
        };
        check(result, key)
    }

    fn notify() {
        // SAFETY: SHCNE_ASSOCCHANGED は追加の情報を取らない。
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    }

    pub fn status() -> Status {
        let mut out = Status::default();
        let Ok(exe) = exe() else {
            out.registered = vec![false; IMAGE_EXTENSIONS.len()];
            return out;
        };
        let expected = open_command(&exe);
        let is_other =
            |command: Option<&String>| command.is_some_and(|c| !c.eq_ignore_ascii_case(&expected));
        // このアプリで登録していなくても、「PCでアプリを選択する」で選んだときの登録が残っていることがある。
        let chosen = read(
            &format!(r"{}\shell\open\command", application_key(&exe)),
            "",
        );
        out.other_exe = is_other(chosen.as_ref());
        for ext in IMAGE_EXTENSIONS {
            let id = prog_id(ext);
            let command = read(&format!(r"{CLASSES}\{id}\shell\open\command"), "");
            let listed = read(&open_with_key(ext), &id).is_some();
            out.registered.push(listed && command.is_some());
            out.other_exe |= is_other(command.as_ref());
        }
        out
    }

    /// 渡した拡張子だけを登録する。前に登録したほかの拡張子は外す。
    pub fn register(extensions: &[&str]) -> Result<(), String> {
        let exe = exe()?;
        remove_all(&exe)?;
        let result = entries(&exe, extensions).iter().try_for_each(write);
        notify();
        result
    }

    pub fn unregister() -> Result<(), String> {
        let result = remove_all(&exe()?);
        notify();
        result
    }

    fn remove_all(exe: &Path) -> Result<(), String> {
        for ext in IMAGE_EXTENSIONS {
            let id = prog_id(ext);
            delete_value(&open_with_key(ext), &id)?;
            delete_tree(&format!(r"{CLASSES}\{id}"))?;
        }
        delete_value(REGISTERED_APPLICATIONS, APP_NAME)?;
        delete_tree(&app_key())?;
        delete_tree(&application_key(exe))
    }

    /// Windows の「既定のアプリ」の設定を、このアプリの画面で開く。
    pub fn open_settings() -> Result<(), String> {
        let uri = HSTRING::from(format!(
            "ms-settings:defaultapps?registeredAppUser={APP_NAME}"
        ));
        // SAFETY: 文字列は呼び出しの間有効。
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &uri,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        // 32 以下はエラーの番号。
        if result.0 as isize > 32 {
            Ok(())
        } else {
            Err(format!("ShellExecute: {}", result.0 as isize))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// 本物のレジストリに書くので、ふだんは走らせない（Windows で手で確かめるためのもの）。
        #[test]
        #[ignore = "writes to the real registry"]
        fn register_and_unregister() {
            register(&["jpg", "png"]).unwrap();
            let s = status();
            assert!(!s.other_exe);
            for (ext, on) in IMAGE_EXTENSIONS.iter().zip(&s.registered) {
                assert_eq!(*on, ["jpg", "png"].contains(ext), "{ext}");
            }
            // 選び直すと、外した拡張子は消える。
            register(&["png"]).unwrap();
            assert_eq!(status().registered.iter().filter(|r| **r).count(), 1);
            let command = read(
                &format!(r"{CLASSES}\{}\shell\open\command", prog_id("png")),
                "",
            );
            assert_eq!(command, Some(open_command(&exe().unwrap())));

            unregister().unwrap();
            assert!(!status().any());
            assert_eq!(read(REGISTERED_APPLICATIONS, APP_NAME), None);
            unregister().unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_point_to_the_exe() {
        let all = entries(Path::new("sabinekoview.exe"), &["jpg"]);
        let get = |key: &str, name: &str| {
            all.iter()
                .find(|e| e.key == key && e.name == name)
                .map(|e| e.value.as_str())
        };
        let command = Some("\"sabinekoview.exe\" \"%1\"");
        assert_eq!(
            get(r"Software\Classes\SabiNekoView.jpg\shell\open\command", ""),
            command
        );
        assert_eq!(
            get(
                r"Software\Classes\Applications\sabinekoview.exe\shell\open\command",
                ""
            ),
            command
        );
        assert_eq!(
            get(r"Software\Classes\.jpg\OpenWithProgids", "SabiNekoView.jpg"),
            Some("")
        );
        assert_eq!(
            get(
                r"Software\SabiNekoView\Capabilities\FileAssociations",
                ".jpg"
            ),
            Some("SabiNekoView.jpg")
        );
        // ほかのアプリの設定になりうる「拡張子の既定の値」には書かない。
        assert_eq!(get(r"Software\Classes\.jpg", ""), None);
    }
}
