//! Windows のファイル操作（IFileOperation）。エクスプローラーと同じ仕組みなので、大きいファイルの
//! 移動やコピーでは進み具合の画面が出て、ごみ箱へ送ったものは元に戻せる。

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use windows::Win32::Foundation::{E_ABORT, HWND};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT, FOF_WANTNUKEWARNING,
    FOFX_ADDUNDORECORD, FOFX_RECYCLEONDELETE, FOFX_SHOWELEVATIONPROMPT, FileOperation,
    IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
    SHCreateItemFromParsingName, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows::core::{HRESULT, HSTRING, PCWSTR, Ref, Result, implement};

/// 移動やコピーで、進み具合の画面を出す大きさ（バイト）。
const PROGRESS_BYTES: u64 = 256 * 1024 * 1024;

/// 何をするか。パスは、行き先のファイル（名前が元と違ってもよい）。
#[derive(Debug, Clone, Copy)]
pub enum Operation<'a> {
    Move(&'a Path),
    Copy(&'a Path),
    Trash,
}

/// 操作の結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// 使う人が途中でやめた。
    Canceled,
    /// ごみ箱に入れられない場所なので、何もしなかった。
    NoTrash,
}

/// `path` のファイルを操作する。同じ名前のファイルは、確かめずに上書きする（先に確かめておくこと）。
/// `owner` は、画面を出すときの親のウィンドウ（無ければ 0）。
pub fn run(
    path: &Path,
    operation: Operation,
    owner: isize,
) -> std::result::Result<Outcome, String> {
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

/// 移動やコピーに時間がかかりそうなので、進み具合の画面を出すか。
/// `FOF_SILENT` を付けないと、すぐに終わるときも、見えないうちに入力の受け手がその画面に移り、
/// 続けて押したキーが届かなくなる。エラーや確認の画面は、付けても出る。
fn is_large(path: &Path) -> bool {
    path.metadata().is_ok_and(|m| m.len() >= PROGRESS_BYTES)
}

/// # Safety
/// COM を使い始めたスレッドで呼ぶこと。
unsafe fn perform(path: &Path, operation: Operation, owner: isize) -> Result<Outcome> {
    let base = FOF_NOCONFIRMATION | FOFX_ADDUNDORECORD | FOFX_SHOWELEVATIONPROMPT;
    let flags: FILEOPERATION_FLAGS = match operation {
        Operation::Move(_) | Operation::Copy(_) if is_large(path) => base,
        Operation::Move(_) | Operation::Copy(_) => base | FOF_SILENT,
        // ごみ箱に入れられない場所（USBメモリーなど）では、`TrashOnly` が止める。大きすぎて入らない
        // ときなど、そこで分からなかったものは、完全に消してよいかを Windows が尋ねる。
        Operation::Trash => {
            base | FOF_SILENT | FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING
        }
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
        // 行き先の、フォルダーと名前。
        let place = |to: &Path| -> Result<(IShellItem, HSTRING)> {
            let dir = item(to.parent().unwrap_or(Path::new("")))?;
            Ok((dir, HSTRING::from(to.file_name().unwrap_or_default())))
        };
        let refused = Rc::new(Cell::new(false));
        match operation {
            Operation::Move(to) => {
                let (dir, name) = place(to)?;
                op.MoveItem(&source, &dir, &name, None)?;
            }
            Operation::Copy(to) => {
                let (dir, name) = place(to)?;
                op.CopyItem(&source, &dir, &name, None)?;
            }
            Operation::Trash => {
                let sink: IFileOperationProgressSink = TrashOnly(refused.clone()).into();
                op.DeleteItem(&source, &sink)?;
            }
        }
        let result = op.PerformOperations();
        if refused.get() {
            return Ok(Outcome::NoTrash);
        }
        result?;
        Ok(if op.GetAnyOperationsAborted()?.as_bool() {
            Outcome::Canceled
        } else {
            Outcome::Done
        })
    }
}

/// ごみ箱に入らず完全に消えるときは、消す前に止めて、そのことを覚える。
#[implement(IFileOperationProgressSink)]
struct TrashOnly(Rc<Cell<bool>>);

impl IFileOperationProgressSink_Impl for TrashOnly_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Result<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            self.0.set(true);
            return Err(E_ABORT.into());
        }
        Ok(())
    }

    // ほかの知らせは使わない。
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> Result<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PostDeleteItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
}
