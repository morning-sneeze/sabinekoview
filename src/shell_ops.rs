//! Windows のファイル操作（IFileOperation）。エクスプローラーと同じ仕組みなので、時間がかかるときは
//! 進み具合の画面が出て、ごみ箱へ送ったものは元に戻せる。

use std::path::Path;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_WANTNUKEWARNING,
    FOFX_ADDUNDORECORD, FOFX_RECYCLEONDELETE, FOFX_SHOWELEVATIONPROMPT, FileOperation,
    IFileOperation, IShellItem, SHCreateItemFromParsingName,
};
use windows::core::{HSTRING, PCWSTR, Result};

/// 何をするか。フォルダーは、移す先・コピーする先。
#[derive(Debug, Clone, Copy)]
pub enum Operation<'a> {
    Move(&'a Path),
    Copy(&'a Path),
    Trash,
}

/// `path` のファイルを操作する。同じ名前のファイルは、確かめずに上書きする（先に確かめておくこと）。
/// 使う人が途中でやめたら false。`owner` は、画面を出すときの親のウィンドウ（無ければ 0）。
pub fn run(path: &Path, operation: Operation, owner: isize) -> std::result::Result<bool, String> {
    // 終わりの点や空白は、シェルが取り除いて別のファイルとみなすことがある。
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if name.is_empty() || name.ends_with(['.', ' ']) {
        return Err(format!("unsupported file name: {name:?}"));
    }
    // SAFETY: このスレッドで COM を使い始め、成功したときだけ終わらせる。
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
            .ok()
            .map_err(|e| e.message())?;
        let result = perform(path, operation, owner);
        CoUninitialize();
        result.map_err(|e| e.message())
    }
}

/// # Safety
/// COM を使い始めたスレッドで呼ぶこと。
unsafe fn perform(path: &Path, operation: Operation, owner: isize) -> Result<bool> {
    let base = FOF_NOCONFIRMATION | FOFX_ADDUNDORECORD | FOFX_SHOWELEVATIONPROMPT;
    let flags: FILEOPERATION_FLAGS = match operation {
        Operation::Move(_) | Operation::Copy(_) => base,
        // ごみ箱に入れられない場所（USBメモリーなど）では、完全に消してよいかを Windows が尋ねる。
        Operation::Trash => base | FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING,
    };
    // SAFETY: 文字列とオブジェクトは、呼び出しの間有効。
    unsafe {
        let item = |p: &Path| -> Result<IShellItem> {
            SHCreateItemFromParsingName(&HSTRING::from(p.as_os_str()), None)
        };
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        op.SetOperationFlags(flags)?;
        if owner != 0 {
            op.SetOwnerWindow(HWND(owner as *mut _))?;
        }
        let source = item(path)?;
        match operation {
            Operation::Move(dir) => op.MoveItem(&source, &item(dir)?, PCWSTR::null(), None)?,
            Operation::Copy(dir) => op.CopyItem(&source, &item(dir)?, PCWSTR::null(), None)?,
            Operation::Trash => op.DeleteItem(&source, None)?,
        }
        op.PerformOperations()?;
        Ok(!op.GetAnyOperationsAborted()?.as_bool())
    }
}
