//! アプリの名前など、名前に関わる値をここ1か所にまとめる。
//! 名前を変えるときはこのファイルと Cargo.toml の `name`（実行ファイル名）だけを直せばよい。

/// 画面に出すアプリ名。
pub const APP_NAME: &str = "SabiNekoView";

/// 内部の識別子（設定ファイル名や、OSに渡すアプリIDに使う）。小文字・空白なし。
pub const APP_ID: &str = "sabinekoview";

/// バージョン（Cargo.toml から取る）。
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// リポジトリのページ（Cargo.toml の `repository` から取る）。
pub const REPOSITORY_URL: &str = env!("CARGO_PKG_REPOSITORY");

/// ヘルプのページ（docs/ を GitHub Pages で公開したもの。ブラウザーの言語に合わせて切り替わる）。
pub const HELP_URL: &str = "https://morning-sneeze.github.io/sabinekoview/";

/// ライセンスの種類（Cargo.toml から取る）と、その全文。
pub const LICENSE_NAME: &str = env!("CARGO_PKG_LICENSE");
pub const LICENSE_URL: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/LICENSE");

/// 使用しているソフトウェアのライセンスの一覧。
pub const THIRD_PARTY_LICENSES_URL: &str = concat!(
    env!("CARGO_PKG_REPOSITORY"),
    "/blob/main/THIRD-PARTY-LICENSES.md"
);

/// 設定ファイルの名前（実行ファイルと同じフォルダに置く）。
pub fn settings_file_name() -> String {
    format!("{APP_ID}.toml")
}

/// しおりのファイルの名前（設定ファイルと同じフォルダに置く）。
pub fn bookmarks_file_name() -> String {
    format!("{APP_ID}-bookmarks.toml")
}

/// 壁紙にする画像の名前（設定ファイルと同じフォルダに置く）。
/// 同じ名前のまま中身を替えても気づかないデスクトップがあるので、2つを交互に使う。
pub fn wallpaper_file_names() -> [String; 2] {
    [1, 2].map(|n| format!("{APP_ID}-wallpaper-{n}.png"))
}

/// 前の名前のときの設定ファイル。新しい名前のファイルが無ければ、これを読んで引き継ぐ
/// （保存は新しい名前で行う）。
pub const OLD_SETTINGS_FILE_NAMES: &[&str] = &["sabiview.toml"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_is_lowercase_without_spaces() {
        assert_eq!(APP_ID, APP_ID.to_lowercase());
        assert!(!APP_ID.contains(char::is_whitespace));
        assert_eq!(settings_file_name(), format!("{APP_ID}.toml"));
    }

    /// ライセンスのリンク先が、リポジトリに本当にある。
    #[test]
    fn linked_license_files_exist() {
        let base = format!("{REPOSITORY_URL}/blob/main/");
        for url in [LICENSE_URL, THIRD_PARTY_LICENSES_URL] {
            let file = url.strip_prefix(&base).unwrap();
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
            assert!(path.is_file(), "{url}");
        }
        for url in [REPOSITORY_URL, HELP_URL] {
            assert!(url.starts_with("https://"), "{url}");
        }
    }
}
