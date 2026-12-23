//! Windows の印刷：プリンターと用紙は OS の「プリンターの設定」で選び、GDI で印刷する。

use crate::settings_dialog::steady;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use windows::Win32::Foundation::{ERROR_CANCELLED, GetLastError, GlobalFree, HGLOBAL, HWND};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDCW, CreateICW, DEVMODEW, DIB_RGB_COLORS,
    DM_COPIES, DeleteDC, GET_DEVICE_CAPS_INDEX, GetDeviceCaps, HALFTONE, HDC, HORZRES, LOGPIXELSX,
    LOGPIXELSY, PHYSICALHEIGHT, PHYSICALOFFSETX, PHYSICALOFFSETY, PHYSICALWIDTH, SRCCOPY,
    SetBrushOrgEx, SetStretchBltMode, StretchDIBits, VERTRES,
};
use windows::Win32::Storage::Xps::{
    AbortDoc, DC_COPIES, DOCINFOW, DeviceCapabilitiesW, EndDoc, EndPage, StartDocW, StartPage,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::UI::Controls::Dialogs::{
    CommDlgExtendedError, DEVNAMES, PD_PRINTSETUP, PD_RETURNDEFAULT, PDERR_NODEFAULTPRN,
    PRINTDLGEX_FLAGS, PRINTDLGW, PrintDlgW,
};
use windows::core::{HSTRING, PCWSTR};

use super::{Done, Failure, Job, MM_PER_INCH, Paper, PrintSettings, labeled};
use crate::i18n::I18n;

/// プリンターに渡す細かさの上限。
const MAX_DPI: f32 = 600.0;

/// 部数。
pub type Copies = u16;

/// 選んだプリンターと、その設定。
#[derive(Clone)]
pub struct Printer {
    /// DEVMODE と DEVNAMES の中身。
    mode: Vec<u8>,
    names: Vec<u8>,
    pub name: String,
    pub paper: Paper,
    /// 用紙の呼び名（A4 など）。
    pub form: String,
}

/// 印刷の画面の、プリンターを選ぶところ。
pub struct Choice {
    printer: Option<Printer>,
    copies: Copies,
    /// プリンターを調べているか、OS の画面で選んでいる。
    asking: Option<Receiver<Result<Printer, Failure>>>,
    failure: Option<Failure>,
}

impl Choice {
    pub const PRINT_BUTTON: &str = "print-button";

    pub fn new(ctx: &egui::Context, printer: Option<Printer>) -> Self {
        let mut choice = Self {
            printer,
            copies: 1,
            asking: None,
            failure: None,
        };
        if choice.printer.is_none() {
            choice.ask(ctx, default_printer);
        }
        choice
    }

    fn ask(
        &mut self,
        ctx: &egui::Context,
        ask: impl FnOnce() -> Result<Printer, Failure> + Send + 'static,
    ) {
        let (tx, rx) = channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(ask());
            repaint.request_repaint();
        });
        self.asking = Some(rx);
        self.failure = None;
    }

    pub fn poll(&mut self) {
        let Some(rx) = &self.asking else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(Failure::Failed("stopped".to_owned())),
        };
        self.asking = None;
        match result {
            Ok(printer) => self.printer = Some(printer),
            Err(Failure::Canceled) => {}
            Err(failure) => self.failure = Some(failure),
        }
    }

    pub fn printer(&self) -> Option<&Printer> {
        self.printer.as_ref()
    }

    pub fn copies(&self) -> Copies {
        self.copies
    }

    /// 選んでいる間は、まだ決まっていないものとして扱う。
    pub fn paper(&self, _settings: &PrintSettings) -> Option<Paper> {
        let printer = self.printer.as_ref().filter(|_| self.asking.is_none())?;
        Some(printer.paper)
    }

    /// 用紙が決まるまでの知らせ。
    pub fn message(&self, i18n: &I18n) -> String {
        match (&self.asking, &self.failure) {
            (Some(_), _) if self.printer.is_some() => i18n.tr("print-choosing"),
            (Some(_), _) => i18n.tr("print-asking"),
            (_, Some(Failure::Failed(e))) => i18n.tr_args("print-error", &[("reason", e)]),
            _ => i18n.tr("print-no-printer"),
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        _settings: &mut PrintSettings,
        owner: isize,
    ) {
        let none = || i18n.tr("print-none");
        let (name, paper) = match &self.printer {
            Some(p) => {
                let key = match p.paper.width > p.paper.height {
                    true => "print-landscape",
                    false => "print-portrait",
                };
                (p.name.clone(), format!("{} {}", p.form, i18n.tr(key)))
            }
            None => (none(), none()),
        };
        labeled(ui, &i18n.tr("print-printer"), |ui| {
            ui.add(egui::Label::new(name).truncate());
        });
        labeled(ui, &i18n.tr("print-paper"), |ui| {
            ui.add(egui::Label::new(paper).truncate());
        });
        labeled(ui, "", |ui| {
            let button = egui::Button::new(i18n.tr("print-choose"));
            if ui.add_enabled(self.asking.is_none(), button).clicked() {
                let now = self.printer.clone();
                self.ask(ui.ctx(), move || choose(now.as_ref(), owner));
            }
        });
        if let Some(Failure::Failed(e)) = &self.failure {
            ui.label(i18n.tr_args("print-error", &[("reason", e)]));
        }
        labeled(ui, &i18n.tr("print-copies"), |ui| {
            steady(
                ui,
                "999",
                egui::DragValue::new(&mut self.copies)
                    .range(1..=999)
                    .speed(0.05),
            );
        });
    }
}

/// OS から受け取った、または OS に渡すメモリ。
struct Memory(HGLOBAL);

impl Memory {
    fn new(bytes: &[u8]) -> Result<Self, Failure> {
        // SAFETY: 確保した大きさだけ書く。
        unsafe {
            let memory = Self(GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(failed)?);
            let to = GlobalLock(memory.0);
            if to.is_null() {
                return Err(Failure::Failed("GlobalLock".to_owned()));
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), to.cast(), bytes.len());
            // 鍵が全部外れたときも「エラー」が返るので、見ない。
            let _ = GlobalUnlock(memory.0);
            Ok(memory)
        }
    }

    fn bytes(&self) -> Vec<u8> {
        if self.0.is_invalid() {
            return Vec::new();
        }
        // SAFETY: 大きさは OS に尋ねた分だけ読む。
        unsafe {
            let from = GlobalLock(self.0);
            if from.is_null() {
                return Vec::new();
            }
            let bytes = std::slice::from_raw_parts(from.cast::<u8>(), GlobalSize(self.0)).to_vec();
            let _ = GlobalUnlock(self.0);
            bytes
        }
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: このメモリの持ち主は自分だけ。
            let _ = unsafe { GlobalFree(Some(self.0)) };
        }
    }
}

fn failed(e: windows::core::Error) -> Failure {
    Failure::Failed(e.message())
}

/// 最後のエラーの説明。`what` は、失敗した機能の名前。
fn last_error(what: &str) -> Failure {
    // SAFETY: エラーの番号を読むだけ。
    match unsafe { GetLastError() } {
        ERROR_CANCELLED => Failure::Canceled,
        code => Failure::Failed(format!("{what}: {}", code.to_hresult().message())),
    }
}

/// いつものプリンター。プリンターに尋ねるので、時間がかかることがある。
pub fn default_printer() -> Result<Printer, Failure> {
    dialog(PD_RETURNDEFAULT, None, 0)
}

/// 「プリンターの設定」を出して、選んでもらう。選び終わるまで戻らない。
pub fn choose(now: Option<&Printer>, owner: isize) -> Result<Printer, Failure> {
    // 使えなくなったプリンターが入っていると画面が出ないので、そのときは入れずに出し直す。
    match dialog(PD_PRINTSETUP, now, owner) {
        Err(Failure::Failed(_)) if now.is_some() => dialog(PD_PRINTSETUP, None, owner),
        result => result,
    }
}

fn dialog(
    flags: PRINTDLGEX_FLAGS,
    now: Option<&Printer>,
    owner: isize,
) -> Result<Printer, Failure> {
    let (mode, names) = match now {
        Some(p) => (Some(Memory::new(&p.mode)?), Some(Memory::new(&p.names)?)),
        None => (None, None),
    };
    // 渡したメモリは、OS が取り換えることがある。持ち主は OS に移し、返ったものを受け取る。
    let hand_over =
        |m: Option<Memory>| m.map_or(HGLOBAL::default(), |m| std::mem::ManuallyDrop::new(m).0);
    let mut info = PRINTDLGW {
        lStructSize: size_of::<PRINTDLGW>() as u32,
        hwndOwner: HWND(owner as *mut _),
        hDevMode: hand_over(mode),
        hDevNames: hand_over(names),
        Flags: flags,
        ..Default::default()
    };
    // SAFETY: info は呼び出しの間有効で、返ったメモリは Memory が片付ける。
    let (ok, mode, names) = unsafe {
        let ok = PrintDlgW(&mut info).as_bool();
        (ok, Memory(info.hDevMode), Memory(info.hDevNames))
    };
    if !ok {
        // SAFETY: 直前の画面のエラーの番号を読むだけ。
        return Err(match unsafe { CommDlgExtendedError() } {
            // 番号が 0 なら、キャンセルを押した。
            e if e.0 == 0 => Failure::Canceled,
            PDERR_NODEFAULTPRN => Failure::NoPrinter,
            e if flags == PD_RETURNDEFAULT => {
                // プリンターが1台も無いときの番号は、環境によって違う。
                let _ = e;
                Failure::NoPrinter
            }
            e => Failure::Failed(format!("PrintDlg: 0x{:04X}", e.0)),
        });
    }
    Printer::new(mode.bytes(), names.bytes())
}

impl Printer {
    fn new(mut mode: Vec<u8>, names: Vec<u8>) -> Result<Self, Failure> {
        // 部数は、このアプリの画面で選ぶ。
        change_mode(&mut mode, |m| {
            if m.dmFields.contains(DM_COPIES) {
                // プリンターの DEVMODE では、共用の場所のうち、この組が使われる。
                m.Anonymous1.Anonymous1.dmCopies = 1;
            }
        });
        let mut form = String::new();
        change_mode(&mut mode, |m| {
            let text = m.dmFormName;
            let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
            form = String::from_utf16_lossy(&text[..end]);
        });
        let mut printer = Self {
            mode,
            names,
            name: String::new(),
            paper: Paper {
                width: 0.0,
                height: 0.0,
                min_margins: [0.0; 4],
            },
            form,
        };
        printer.name = printer.text_at(1).ok_or(Failure::NoPrinter)?;
        printer.paper = printer.open(true)?.paper();
        if !(printer.paper.width > 1.0 && printer.paper.height > 1.0) {
            return Err(Failure::Failed("the paper size is unknown".to_owned()));
        }
        Ok(printer)
    }

    /// DEVNAMES の中の名前。0：ドライバー、1：プリンター、2：つないでいる口。
    fn text_at(&self, which: usize) -> Option<String> {
        let words: Vec<u16> = self
            .names
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_ne_bytes(*b))
            .collect();
        const { assert!(size_of::<DEVNAMES>() == 8) };
        let start = usize::from(*words.get(which)?);
        let text = words.get(start..)?;
        let end = text.iter().position(|c| *c == 0)?;
        Some(String::from_utf16_lossy(&text[..end]))
    }

    /// プリンターを開く。`only_ask` なら、紙の大きさなどを尋ねるだけ。
    fn open(&self, only_ask: bool) -> Result<Device, Failure> {
        let names = [0, 1, 2].map(|i| HSTRING::from(self.text_at(i).unwrap_or_default()));
        let [driver, device, _] = &names;
        // DEVMODE は、置く場所の区切りが決まっているので、写してから渡す。
        let mode = aligned(&self.mode);
        let mode = mode.as_ref().map(|m| m.as_ptr().cast::<DEVMODEW>());
        // SAFETY: 名前と mode は、呼び出しの間有効。
        let dc = unsafe {
            match only_ask {
                true => CreateICW(driver, device, PCWSTR::null(), mode),
                false => CreateDCW(driver, device, PCWSTR::null(), mode),
            }
        };
        if dc.is_invalid() {
            return Err(last_error("CreateDC"));
        }
        Ok(Device(dc))
    }

    /// プリンターが、自分で部数を刷れるか。
    fn can_copy(&self, copies: Copies) -> bool {
        let names = [1, 2].map(|i| HSTRING::from(self.text_at(i).unwrap_or_default()));
        // SAFETY: 名前は呼び出しの間有効で、結果は戻り値だけで受け取る。
        let max = unsafe { DeviceCapabilitiesW(&names[0], &names[1], DC_COPIES, None, None) };
        max >= i32::from(copies)
    }
}

/// DEVMODE の区切りに合う入れ物に写す。小さすぎれば None。
fn aligned(mode: &[u8]) -> Option<Vec<u64>> {
    if mode.len() < size_of::<DEVMODEW>() {
        return None;
    }
    let mut copy = vec![0u64; mode.len().div_ceil(8)];
    // SAFETY: copy は mode 以上の大きさがある。
    unsafe { std::ptr::copy_nonoverlapping(mode.as_ptr(), copy.as_mut_ptr().cast(), mode.len()) };
    Some(copy)
}

fn change_mode(mode: &mut [u8], change: impl FnOnce(&mut DEVMODEW)) {
    let Some(mut copy) = aligned(mode) else {
        return;
    };
    // SAFETY: aligned が、大きさと区切りを確かめている。DEVMODEW はどんな値でもよい数だけでできている。
    unsafe {
        change(&mut *copy.as_mut_ptr().cast::<DEVMODEW>());
        std::ptr::copy_nonoverlapping(copy.as_ptr().cast(), mode.as_mut_ptr(), mode.len());
    }
}

/// 開いたプリンター。
struct Device(HDC);

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: open で作ったもの。
        let _ = unsafe { DeleteDC(self.0) };
    }
}

impl Device {
    fn ask(&self, what: GET_DEVICE_CAPS_INDEX) -> f32 {
        // SAFETY: 開いているプリンターの値を読むだけ。
        unsafe { GetDeviceCaps(Some(self.0), what) as f32 }
    }

    /// 1インチあたりの点の数。
    fn dpi(&self) -> (f32, f32) {
        (self.ask(LOGPIXELSX).max(1.0), self.ask(LOGPIXELSY).max(1.0))
    }

    fn paper(&self) -> Paper {
        let (dx, dy) = self.dpi();
        let (x, y) = (MM_PER_INCH / dx, MM_PER_INCH / dy);
        let (width, height) = (self.ask(PHYSICALWIDTH), self.ask(PHYSICALHEIGHT));
        let (left, top) = (self.ask(PHYSICALOFFSETX), self.ask(PHYSICALOFFSETY));
        let right = (width - left - self.ask(HORZRES)).max(0.0);
        let bottom = (height - top - self.ask(VERTRES)).max(0.0);
        Paper {
            width: width * x,
            height: height * y,
            min_margins: [left * x, top * y, right * x, bottom * y],
        }
    }
}

/// 印刷する。時間がかかり、保存先を尋ねる画面が出ることもあるので、別のスレッドで呼ぶこと。
pub fn print(job: &Job, printer: Option<&Printer>, copies: Copies) -> Result<Done, Failure> {
    print_to(job, printer, copies, PCWSTR::null())
}

/// `output` は、ファイルに保存するプリンターの保存先（NULL なら、プリンターが尋ねる）。
fn print_to(
    job: &Job,
    printer: Option<&Printer>,
    copies: Copies,
    output: PCWSTR,
) -> Result<Done, Failure> {
    let mut printer = printer.ok_or(Failure::NoPrinter)?.clone();
    let mut pages = copies.max(1);
    if pages > 1 && printer.can_copy(pages) {
        // プリンターに任せれば、画像を送るのは1回で済む。
        change_mode(&mut printer.mode, |m| {
            m.dmFields |= DM_COPIES;
            // プリンターの DEVMODE では、共用の場所のうち、この組が使われる。
            m.Anonymous1.Anonymous1.dmCopies = pages as i16;
        });
        pages = 1;
    }
    let device = printer.open(false)?;
    let (dx, dy) = device.dpi();
    let max_dpi = dx.max(dy).min(MAX_DPI);
    let (image, rect) = job
        .render(&device.paper(), max_dpi)
        .ok_or(Failure::NoRoom)?;
    let (width, height) = image.dimensions();

    // GDI の画像は、青・緑・赤の順で、横の1行を4バイト単位にそろえる。
    let stride = (width as usize * 3).next_multiple_of(4);
    let mut bits = vec![0u8; stride * height as usize];
    let rows = image.as_raw().chunks_exact(width as usize * 3);
    for (to, from) in bits.chunks_exact_mut(stride).zip(rows) {
        for (to, from) in to
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .zip(from.as_chunks::<3>().0)
        {
            *to = [from[2], from[1], from[0]];
        }
    }
    drop(image);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            // 負の高さは、上の行から並んでいることを表す。
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 24,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // GDI の座標は、印刷できる所の左上から数える。
    let dots = |mm: f32, dpi: f32| (mm / MM_PER_INCH * dpi).round() as i32;
    let left = dots(rect.x, dx) - device.ask(PHYSICALOFFSETX) as i32;
    let top = dots(rect.y, dy) - device.ask(PHYSICALOFFSETY) as i32;
    let (w, h) = (dots(rect.width, dx).max(1), dots(rect.height, dy).max(1));

    let title = HSTRING::from(&job.title);
    let document = DOCINFOW {
        cbSize: size_of::<DOCINFOW>() as i32,
        lpszDocName: PCWSTR(title.as_ptr()),
        lpszOutput: output,
        ..Default::default()
    };
    let dc = device.0;
    // SAFETY: dc は device が、bits と info はこの関数が、終わりまで持っている。
    unsafe {
        if StartDocW(dc, &document) <= 0 {
            return Err(last_error("StartDoc"));
        }
        let fail = |what| {
            let error = last_error(what);
            AbortDoc(dc);
            Err(error)
        };
        for _ in 0..pages {
            if StartPage(dc) <= 0 {
                return fail("StartPage");
            }
            SetStretchBltMode(dc, HALFTONE);
            let _ = SetBrushOrgEx(dc, 0, 0, None);
            let lines = StretchDIBits(
                dc,
                left,
                top,
                w,
                h,
                0,
                0,
                width as i32,
                height as i32,
                Some(bits.as_ptr().cast()),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            if lines == 0 {
                return fail("StretchDIBits");
            }
            if EndPage(dc) <= 0 {
                return fail("EndPage");
            }
        }
        if EndDoc(dc) <= 0 {
            return Err(last_error("EndDoc"));
        }
    }
    Ok(Done::Printed)
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;
    use crate::scaler::Source;

    /// PDF に保存するプリンターが既定なら、実際に印刷してみる。無い環境では、何もしない。
    #[test]
    fn prints_to_a_file() {
        let (tx, rx) = channel();
        // 画面が出て止まっても、テストは終わるように、別のスレッドで動かす。
        std::thread::spawn(move || {
            let _ = tx.send(try_print());
        });
        let what = rx.recv_timeout(Duration::from_secs(60)).expect("timeout");
        // どちらだったかを、成功したときの記録にも残す。
        let _ = writeln!(std::io::stderr(), "print test: {what}");
    }

    fn try_print() -> String {
        let printer = match default_printer() {
            Ok(printer) => printer,
            Err(e) => return format!("skipped ({e:?})"),
        };
        let paper = printer.paper;
        assert!(paper.width > 50.0 && paper.height > 50.0, "{paper:?}");
        if !printer.name.contains("PDF") {
            return format!("skipped ({}, {paper:?})", printer.name);
        }
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("out.pdf");
        let image = image::RgbaImage::from_pixel(30, 20, image::Rgba([200, 30, 30, 255]));
        let job = Job {
            title: "test".to_owned(),
            image: Source::Pixels(Arc::new(image)),
            dpi: (72.0, 72.0),
            settings: PrintSettings::default(),
            position: (0.5, 0.5),
            owner: 0,
        };
        let output = HSTRING::from(file.as_os_str());
        let result = print_to(&job, Some(&printer), 2, PCWSTR(output.as_ptr()));
        assert_eq!(result, Ok(Done::Printed));
        // 書き終わるのは、少し後になる。
        for _ in 0..100 {
            if std::fs::metadata(&file).is_ok_and(|m| m.len() > 0) {
                return format!("printed ({}, {paper:?})", printer.name);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        panic!("no file was made");
    }
}
