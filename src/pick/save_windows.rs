//! Windows の「名前を付けて保存」。OS の上書きの確認は、暗い画面でも明るいまま出るので出させず、
//! 選んだあとでアプリが確かめる（rfd では止められないので、IFileSaveDialog を直接使う）。

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FileSaveDialog, IFileSaveDialog, IShellItem,
    SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};
use windows::core::{HRESULT, HSTRING, PCWSTR, Result};

pub struct Request {
    pub owner: isize,
    pub title: String,
    pub name: String,
    pub folder: Option<PathBuf>,
    /// 形式の名前と、その拡張子。先頭のものを選んでおく。
    pub filters: Vec<(String, Vec<String>)>,
}

/// 画面を出し、閉じるまで待つ。やめたときは `Ok(None)`、出せなければ `Err`。
/// 今あるファイルを選んでも確かめないので、呼んだ側で必ず確かめること。
pub fn choose(request: &Request) -> Result<Option<PathBuf>> {
    // SAFETY: このスレッドで COM を使い始め、成功したときだけ終わらせる。
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let result = prepare(request).and_then(|dialog| show(&dialog, request.owner));
        CoUninitialize();
        result
    }
}

/// # Safety
/// COM を使い始めたスレッドで呼ぶこと。
unsafe fn prepare(request: &Request) -> Result<IFileSaveDialog> {
    // 並びの中のポインターが指すものを、SetFileTypes が終わるまで残しておく。
    let filters: Vec<(HSTRING, HSTRING)> = request
        .filters
        .iter()
        .map(|(name, extensions)| {
            let all: Vec<String> = extensions.iter().map(|e| format!("*.{e}")).collect();
            (HSTRING::from(name), HSTRING::from(all.join(";")))
        })
        .collect();
    let specs: Vec<COMDLG_FILTERSPEC> = filters
        .iter()
        .map(|(name, spec)| COMDLG_FILTERSPEC {
            pszName: PCWSTR(name.as_ptr()),
            pszSpec: PCWSTR(spec.as_ptr()),
        })
        .collect();
    // SAFETY: 渡す文字列は、どれも呼び出しが終わるまで残る。
    unsafe {
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        let options = dialog.GetOptions()? & !FOS_OVERWRITEPROMPT;
        dialog.SetOptions(options | FOS_FORCEFILESYSTEM)?;
        dialog.SetTitle(&HSTRING::from(&request.title))?;
        dialog.SetFileTypes(&specs)?;
        if let Some(extension) = request.filters.first().and_then(|f| f.1.first()) {
            dialog.SetDefaultExtension(&HSTRING::from(extension))?;
        }
        dialog.SetFileName(&HSTRING::from(&request.name))?;
        if let Some(folder) = &request.folder {
            let text = folder.to_string_lossy();
            let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
            // 開けないフォルダーなら、OS が決めた所から始める。
            if let Ok(item) =
                SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(text), None)
            {
                dialog.SetFolder(&item)?;
            }
        }
        Ok(dialog)
    }
}

/// # Safety
/// `dialog` を作ったスレッドで呼ぶこと。
unsafe fn show(dialog: &IFileSaveDialog, owner: isize) -> Result<Option<PathBuf>> {
    let owner = (owner != 0).then_some(HWND(owner as *mut _));
    // SAFETY: 受け取った文字列は、写してから1回だけ解放する。
    unsafe {
        if let Err(e) = dialog.Show(owner) {
            let canceled = e.code() == HRESULT::from_win32(ERROR_CANCELLED.0);
            return if canceled { Ok(None) } else { Err(e) };
        }
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let text = OsString::from_wide(path.as_wide());
        CoTaskMemFree(Some(path.0 as *const _));
        Ok(Some(PathBuf::from(text)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::Duration;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IDOK, PostMessageW, WM_COMMAND};

    /// 実際に画面を出して、今あるファイルのまま「保存」を押す。OS が確かめないので、すぐに閉じる。
    #[test]
    #[ignore = "画面を出すので、CI で1つだけ動かす"]
    fn choosing_an_existing_file_is_not_asked_by_windows() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("already here.png");
        std::fs::write(&file, b"x").unwrap();
        let title = format!("SabiNekoView save test {}", std::process::id());
        let request = Request {
            owner: 0,
            title: title.clone(),
            name: "already here.png".to_owned(),
            folder: Some(dir.path().to_path_buf()),
            filters: vec![("PNG".to_owned(), vec!["png".to_owned()])],
        };
        let (tx, rx) = channel();
        std::thread::spawn(move || tx.send(choose(&request)));
        let mut picked = None;
        for _ in 0..30 {
            if let Ok(result) = rx.recv_timeout(Duration::from_secs(1)) {
                picked = Some(result);
                break;
            }
            // SAFETY: 自分で出した画面に、「保存」を押したと伝えるだけ。
            unsafe {
                if let Ok(window) = FindWindowW(None, &HSTRING::from(&title)) {
                    let ok = WPARAM(IDOK.0 as usize);
                    let _ = PostMessageW(Some(window), WM_COMMAND, ok, LPARAM(0));
                }
            }
        }
        let picked = picked.expect("閉じない（OS が確かめている？）").unwrap();
        let picked = picked.expect("やめたことになった");
        assert_eq!(picked.file_name(), file.file_name());
        assert!(picked.exists());
    }
}
