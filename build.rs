// Windows（MSVC）では、次のものを実行ファイルに埋め込む。
// - アプリのマニフェスト（長いパス、高DPI、UTF-8）
// - アイコンとバージョン情報。エクスプローラーや「アプリを選択してファイルを開く」の画面は、
//   ここに入れたアイコンとアプリ名を出す（無いと、汎用のアイコンと実行ファイル名になる）
// リソースコンパイラーやCのツールは使わず、リソース（.res）はここで組み立ててリンカーに渡す。
use std::path::Path;

// アプリ名は src/app_info.rs の1か所だけに置く。
#[allow(dead_code)]
#[path = "src/app_info.rs"]
mod app_info;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/app_info.rs");
    println!("cargo:rerun-if-changed=windows/sabinekoview.manifest");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "windows" && target_env == "msvc" {
        static_vcruntime::metabuild();
        let root = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        let root = Path::new(&root);
        let manifest = root.join("windows").join("sabinekoview.manifest");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
            manifest.display()
        );

        let icon = std::fs::read(root.join("assets").join("icon.ico")).unwrap();
        let res = Path::new(&std::env::var("OUT_DIR").unwrap()).join("app.res");
        std::fs::write(&res, resources(&icon)).unwrap();
        println!("cargo:rustc-link-arg-bins={}", res.display());
    }
}

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
/// 英語（米国）。文字列はどの言語でも同じなので、1つだけ入れる。
const LANG: u16 = 0x0409;
const CODEPAGE_UNICODE: u16 = 1200;

/// アイコンとバージョン情報の入った .res ファイルの中身。
fn resources(ico: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    // 先頭には、32ビットの .res であることを示す空の項目を置く決まり。
    push_resource(&mut out, 0, 0, 0, &[]);

    let u16_at = |i: usize| u16::from_le_bytes(ico[i..i + 2].try_into().unwrap());
    let u32_at = |i: usize| u32::from_le_bytes(ico[i..i + 4].try_into().unwrap()) as usize;
    assert_eq!((u16_at(0), u16_at(2)), (0, 1), "icon.ico is not an icon");
    let count = u16_at(4);
    // .ico の目次は画像の位置（4バイト）、リソースの目次は画像の番号（2バイト）で指す。ほかは同じ。
    let mut group = ico[..6].to_vec();
    for n in 0..count {
        let entry = 6 + 16 * usize::from(n);
        let (size, offset) = (u32_at(entry + 8), u32_at(entry + 12));
        push_resource(&mut out, RT_ICON, n + 1, LANG, &ico[offset..offset + size]);
        group.extend(&ico[entry..entry + 12]);
        group.extend((n + 1).to_le_bytes());
    }
    push_resource(&mut out, RT_GROUP_ICON, 1, LANG, &group);
    push_resource(&mut out, RT_VERSION, 1, LANG, &version_info());
    out
}

fn push_resource(out: &mut Vec<u8>, kind: u16, id: u16, lang: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes()); // この見出しの大きさ
    for value in [0xFFFF, kind, 0xFFFF, id] {
        out.extend(value.to_le_bytes());
    }
    out.extend([0; 4]); // データの版
    out.extend(0u16.to_le_bytes()); // メモリの種類（今の Windows では使わない）
    out.extend(lang.to_le_bytes());
    out.extend([0; 8]); // 版、特徴
    out.extend(data);
    pad4(out);
}

/// VS_VERSIONINFO。
fn version_info() -> Vec<u8> {
    let number = |name: &str| -> u32 { std::env::var(name).unwrap().parse().unwrap() };
    let ms = number("CARGO_PKG_VERSION_MAJOR") << 16 | number("CARGO_PKG_VERSION_MINOR");
    let ls = number("CARGO_PKG_VERSION_PATCH") << 16;
    // 数字だけの欄には「-beta.1」を入れられないので、試用版であることは目印（VS_FF_PRERELEASE）で示す。
    // 「1.0.0-beta.1」の形は、下の文字の欄（プロパティの「製品バージョン」）に出る。
    let prerelease = !std::env::var("CARGO_PKG_VERSION_PRE").unwrap().is_empty();
    let flags = if prerelease { 0x2 } else { 0 };
    let mut fixed = Vec::new();
    for value in [
        0xFEEF_04BD, // 目印
        0x0001_0000, // この構造の版
        ms,
        ls,
        ms,
        ls,
        0x3F, // 下のフラグのうち有効な範囲
        flags,
        0x0004_0004, // Windows NT 系、32ビット以上
        1,           // アプリケーション
        0,
        0,
        0,
    ] {
        fixed.extend(value.to_le_bytes());
    }

    let exe = format!("{}.exe", app_info::APP_ID);
    let strings = [
        // 「アプリを選択してファイルを開く」やタスクマネージャーに出る名前
        ("FileDescription", app_info::APP_NAME),
        ("ProductName", app_info::APP_NAME),
        ("FileVersion", app_info::APP_VERSION),
        ("ProductVersion", app_info::APP_VERSION),
        ("InternalName", app_info::APP_ID),
        ("OriginalFilename", &exe),
    ]
    .map(|(key, text)| {
        let value: Vec<u16> = text.encode_utf16().chain([0]).collect();
        version_block(key, 1, value.len(), &to_bytes(&value), &[])
    });
    let table = version_block(
        &format!("{LANG:04x}{CODEPAGE_UNICODE:04x}"),
        1,
        0,
        &[],
        &strings,
    );
    let string_info = version_block("StringFileInfo", 1, 0, &[], &[table]);
    let translation = to_bytes(&[LANG, CODEPAGE_UNICODE]);
    let translation = version_block("Translation", 0, translation.len(), &translation, &[]);
    let var_info = version_block("VarFileInfo", 1, 0, &[], &[translation]);
    version_block(
        "VS_VERSION_INFO",
        0,
        fixed.len(),
        &fixed,
        &[string_info, var_info],
    )
}

/// バージョン情報の1項目。`value_len` は、文字列なら文字数、それ以外ならバイト数。
fn version_block(
    key: &str,
    kind: u16,
    value_len: usize,
    value: &[u8],
    children: &[Vec<u8>],
) -> Vec<u8> {
    let mut out = vec![0; 2]; // 全体の大きさ（最後に入れる）
    out.extend((value_len as u16).to_le_bytes());
    out.extend(kind.to_le_bytes());
    let key: Vec<u16> = key.encode_utf16().chain([0]).collect();
    out.extend(to_bytes(&key));
    pad4(&mut out);
    out.extend(value);
    for child in children {
        pad4(&mut out);
        out.extend(child);
    }
    let len = out.len() as u16;
    out[..2].copy_from_slice(&len.to_le_bytes());
    out
}

fn to_bytes(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn pad4(out: &mut Vec<u8>) {
    out.resize(out.len().next_multiple_of(4), 0);
}
