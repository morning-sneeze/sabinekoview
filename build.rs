// Windows（MSVC）では、アプリのマニフェスト（長いパス、高DPI、UTF-8）を実行ファイルに埋め込む。
// リソースコンパイラーやCのツールは使わず、MSVCのリンカーの機能だけで埋め込む。
fn main() {
    println!("cargo:rerun-if-changed=windows/sabinekoview.manifest");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "windows" && target_env == "msvc" {
        let manifest = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap())
            .join("windows")
            .join("sabinekoview.manifest");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
            manifest.display()
        );
    }
}
