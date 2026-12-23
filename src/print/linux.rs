//! Linux の印刷：PDF を作り、デスクトップの窓口（xdg-desktop-portal）に渡す。
//!
//! 用紙は先にこのアプリの画面で選び、プリンターや部数は、その後に出るデスクトップの画面で選ぶ。
//! そこで用紙が変わったら、変わった紙に合わせて置き直す。

use std::collections::HashMap;
use std::fs::File;
use std::io::{Seek, Write};
use std::os::fd::AsFd;
use std::path::PathBuf;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use image::RgbImage;
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Ref, TextStr};
use zbus::{Fd, OwnedVariant, Variant};

use super::{Done, Failure, Job, MM_PER_INCH, Paper, PrintSettings, Rect, labeled};
use crate::app_info::{APP_ID, APP_NAME};
use crate::i18n::I18n;
use crate::portal::{self, Options, Portal};

/// PDF に入れる画素の細かさの上限。これより細かくしても違いは見えにくく、ファイルが大きくなる。
const MAX_DPI: f32 = 400.0;

/// 選べる用紙：名前（印刷の決まりごと PWG の呼び名）、画面に出す名前、縦向きの幅と高さ（mm）。
/// 「はがき」だけは翻訳のキー。
pub const PAPERS: [(&str, &str, f32, f32); 9] = [
    ("iso_a3", "A3", 297.0, 420.0),
    ("iso_a4", "A4", 210.0, 297.0),
    ("iso_a5", "A5", 148.0, 210.0),
    ("iso_a6", "A6", 105.0, 148.0),
    ("jis_b4", "B4 (JIS)", 257.0, 364.0),
    ("jis_b5", "B5 (JIS)", 182.0, 257.0),
    ("jpn_hagaki", "print-paper-postcard", 100.0, 148.0),
    ("na_letter", "Letter", 215.9, 279.4),
    ("na_legal", "Legal", 215.9, 355.6),
];

fn paper_entry(name: &str) -> (&'static str, &'static str, f32, f32) {
    let found = PAPERS.into_iter().find(|p| p.0 == name);
    found.unwrap_or(PAPERS[1])
}

/// 設定で選んだ用紙。
pub fn paper(settings: &PrintSettings) -> Paper {
    let (_, _, w, h) = paper_entry(&settings.paper);
    sheet(w, h, settings.landscape)
}

fn sheet(w: f32, h: f32, landscape: bool) -> Paper {
    let (width, height) = if landscape { (h, w) } else { (w, h) };
    Paper {
        width,
        height,
        min_margins: [0.0; 4],
    }
}

/// プリンターは、デスクトップの画面で選ぶ。
#[derive(Clone)]
pub enum Printer {}

/// 部数。デスクトップの画面で選ぶので、使わない。
pub type Copies = u16;

/// 印刷の画面の、用紙を選ぶところ。
pub struct Choice;

impl Choice {
    /// 次に、プリンターを選ぶ画面が出る。
    pub const PRINT_BUTTON: &str = "print-button-next";

    pub fn new(_ctx: &egui::Context, _printer: Option<Printer>) -> Self {
        Self
    }

    pub fn poll(&mut self) {}

    pub fn printer(&self) -> Option<&Printer> {
        None
    }

    pub fn copies(&self) -> Copies {
        1
    }

    pub fn paper(&self, settings: &PrintSettings) -> Option<Paper> {
        Some(paper(settings))
    }

    /// 用紙が決まるまでの知らせ。いつも決まっているので、使われない。
    pub fn message(&self, _i18n: &I18n) -> String {
        String::new()
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        settings: &mut PrintSettings,
        _owner: isize,
    ) {
        let label = |entry: (&str, &str, f32, f32)| match entry.1.starts_with("print-") {
            true => i18n.tr(entry.1),
            false => entry.1.to_owned(),
        };
        labeled(ui, &i18n.tr("print-paper"), |ui| {
            let now = paper_entry(&settings.paper);
            egui::ComboBox::from_id_salt("print-paper")
                .selected_text(label(now))
                .show_ui(ui, |ui| {
                    for entry in PAPERS {
                        if ui
                            .selectable_label(entry.0 == now.0, label(entry))
                            .clicked()
                        {
                            settings.paper = entry.0.to_owned();
                        }
                    }
                });
        });
        labeled(ui, &i18n.tr("print-orientation"), |ui| {
            ui.radio_value(&mut settings.landscape, false, i18n.tr("print-portrait"));
            ui.radio_value(&mut settings.landscape, true, i18n.tr("print-landscape"));
        });
        ui.weak(i18n.tr("print-next-note"));
    }
}

impl From<portal::Failure> for Failure {
    fn from(e: portal::Failure) -> Self {
        match e {
            portal::Failure::Canceled => Self::Canceled,
            portal::Failure::Unsupported => Self::Failed("unsupported".to_owned()),
            portal::Failure::Failed(reason) => Self::Failed(reason),
        }
    }
}

/// 印刷する。画面が出て、選び終わるまで戻らないので、別のスレッドで呼ぶこと。
pub fn print(job: &Job, _printer: Option<&Printer>, _copies: Copies) -> Result<Done, Failure> {
    let chosen = paper(&job.settings);
    // 置く所が無ければ、画面を出す前に知らせる。
    let size = job.image.dimensions();
    super::place(size, job.dpi, &chosen, &job.settings, job.position).ok_or(Failure::NoRoom)?;
    if !portal::has("Print") {
        return save_pdf(job, &chosen);
    }
    let portal = Portal::open()?;
    let parent = portal::parent_window(job.owner);
    let answer = portal.request("Print", "PreparePrint", |options| {
        let settings = Options::from([("orientation", Variant::from(orientation(&job.settings)))]);
        let setup = page_setup(&job.settings);
        (
            parent.as_str(),
            job.title.as_str(),
            settings,
            setup,
            options,
        )
    });
    let answer = match answer {
        Err(portal::Failure::Unsupported) => return save_pdf(job, &chosen),
        answer => answer?,
    };
    let paper = answer.get("page-setup").and_then(paper_of);
    let pdf = make_pdf(job, &paper.unwrap_or(chosen))?;
    let failed = |e: std::io::Error| Failure::Failed(e.to_string());
    let mut file = anonymous_file().map_err(failed)?;
    file.write_all(&pdf).map_err(failed)?;
    file.rewind().map_err(failed)?;
    let token = answer.get("token").and_then(|t| u32::try_from(&**t).ok());
    portal.request("Print", "Print", |mut options| {
        // この印を渡すと、選び終わったプリンターで、もう画面を出さずに印刷する。
        options.extend(token.map(|t| ("token", Variant::from(t))));
        (
            parent.as_str(),
            job.title.as_str(),
            Fd::from(file.as_fd()),
            options,
        )
    })?;
    Ok(Done::Printed)
}

fn orientation(settings: &PrintSettings) -> &'static str {
    match settings.landscape {
        true => "landscape",
        false => "portrait",
    }
}

/// 窓口に伝える用紙。幅と高さは、縦向きのときの長さ。
fn page_setup(settings: &PrintSettings) -> Options {
    let (name, label, w, h) = paper_entry(&settings.paper);
    let label = if name == "jpn_hagaki" {
        "Hagaki"
    } else {
        label
    };
    let [left, top, right, bottom] = settings.margins.map(|m| Variant::from(f64::from(m)));
    Options::from([
        ("Name", Variant::from(name)),
        ("DisplayName", Variant::from(label)),
        ("Width", Variant::from(f64::from(w))),
        ("Height", Variant::from(f64::from(h))),
        ("MarginLeft", left),
        ("MarginTop", top),
        ("MarginRight", right),
        ("MarginBottom", bottom),
        ("Orientation", Variant::from(orientation(settings))),
    ])
}

/// 窓口から返った用紙。
fn paper_of(setup: &OwnedVariant) -> Option<Paper> {
    let setup = setup.try_clone().ok()?;
    let setup: HashMap<String, OwnedVariant> = setup.try_into().ok()?;
    let length = |key: &str| f64::try_from(&**setup.get(key)?).ok().map(|n| n as f32);
    let (w, h) = (length("Width")?, length("Height")?);
    if !(w > 1.0 && h > 1.0 && w < 10_000.0 && h < 10_000.0) {
        return None;
    }
    let orientation = setup.get("Orientation");
    let orientation = orientation.and_then(|o| <&str>::try_from(&**o).ok());
    // 180 度回した向き（reverse_landscape）もある。
    Some(sheet(
        w,
        h,
        orientation.is_some_and(|o| o.contains("landscape")),
    ))
}

/// 名前の無いファイル。閉じると消える。
fn anonymous_file() -> std::io::Result<File> {
    let (file, path) = new_file("job")?;
    std::fs::remove_file(path)?;
    Ok(file)
}

/// 一時フォルダーに、新しいファイルを作る。ほかの人からは読めないようにする。
fn new_file(name: &str) -> std::io::Result<(File, PathBuf)> {
    use std::os::unix::fs::OpenOptionsExt;

    let pid = std::process::id();
    let mut n = 0;
    loop {
        let path = std::env::temp_dir().join(format!("{APP_ID}-{name}-{pid}-{n}.pdf"));
        let mut options = File::options();
        options.read(true).write(true).create_new(true).mode(0o600);
        match options.open(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 1000 => n += 1,
            result => return result.map(|file| (file, path)),
        }
    }
}

/// 印刷の画面を出せない環境では、PDF を作る（開くのは呼び出し側）。
fn save_pdf(job: &Job, paper: &Paper) -> Result<Done, Failure> {
    let pdf = make_pdf(job, paper)?;
    let failed = |e: std::io::Error| Failure::Failed(e.to_string());
    let (mut file, path) = new_file("print").map_err(failed)?;
    file.write_all(&pdf).map_err(failed)?;
    Ok(Done::Pdf(path))
}

fn make_pdf(job: &Job, paper: &Paper) -> Result<Vec<u8>, Failure> {
    let (image, rect) = job.render(paper, MAX_DPI).ok_or(Failure::NoRoom)?;
    let failed = |e: std::io::Error| Failure::Failed(e.to_string());
    pdf(&image, rect, paper, &job.title).map_err(failed)
}

/// 画像を1枚置いた、1ページの PDF。
fn pdf(image: &RgbImage, rect: Rect, paper: &Paper, title: &str) -> std::io::Result<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(image.as_raw())?;
    let data = encoder.finish()?;

    // PDF の長さは 1/72 インチが単位で、左下から数える。
    let pt = |mm: f32| mm / MM_PER_INCH * 72.0;
    let [catalog, pages, page, picture, content, info] = [1, 2, 3, 4, 5, 6].map(Ref::new);
    let name = Name(b"Im1");
    let mut pdf = Pdf::new();
    pdf.catalog(catalog).pages(pages);
    pdf.pages(pages).kids([page]).count(1);
    let mut p = pdf.page(page);
    let media = pdf_writer::Rect::new(0.0, 0.0, pt(paper.width), pt(paper.height));
    p.media_box(media).parent(pages).contents(content);
    p.resources().x_objects().pair(name, picture);
    p.finish();
    let mut x = pdf.image_xobject(picture, &data);
    x.filter(Filter::FlateDecode);
    x.width(image.width() as i32).height(image.height() as i32);
    x.color_space().device_rgb();
    x.bits_per_component(8).interpolate(true);
    x.finish();
    let mut c = Content::new();
    c.save_state();
    c.transform([
        pt(rect.width),
        0.0,
        0.0,
        pt(rect.height),
        pt(rect.x),
        pt(paper.height - rect.y - rect.height),
    ]);
    c.x_object(name);
    c.restore_state();
    pdf.stream(content, &c.finish());
    pdf.document_info(info)
        .title(TextStr(title))
        .producer(TextStr(APP_NAME));
    Ok(pdf.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landscape_paper_is_turned() {
        let mut s = PrintSettings::default();
        assert_eq!((paper(&s).width, paper(&s).height), (210.0, 297.0));
        s.landscape = true;
        assert_eq!((paper(&s).width, paper(&s).height), (297.0, 210.0));
        s.paper = "unknown".to_owned();
        assert_eq!((paper(&s).width, paper(&s).height), (297.0, 210.0));
    }

    #[test]
    fn chosen_paper_is_read_back() {
        let settings = PrintSettings {
            paper: "jis_b5".to_owned(),
            landscape: true,
            ..Default::default()
        };
        let setup = OwnedVariant::try_from(Variant::from(page_setup(&settings))).unwrap();
        assert_eq!(paper_of(&setup), Some(paper(&settings)));
    }

    #[test]
    fn pdf_has_one_page_of_the_paper_size() {
        let image = RgbImage::from_pixel(4, 2, image::Rgb([1, 2, 3]));
        let rect = Rect {
            x: 10.0,
            y: 10.0,
            width: 40.0,
            height: 20.0,
        };
        let paper = paper(&PrintSettings::default());
        let pdf = pdf(&image, rect, &paper, "猫.png").unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/MediaBox [0 0 595.2") && text.contains("/Width 4"));
    }
}
