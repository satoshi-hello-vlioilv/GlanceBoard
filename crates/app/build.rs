//! 作る前の準備: アイコンを描き、Windows の exe にアイコンと版の情報を埋め込む。
//! アイコンの絵は src/icon.rs の 1 箇所が描く（.ico をリポジトリへ置くと同じ絵が 2 箇所になるので、作るたびに書き出す）。
//! 窓の DPI の扱い（Per-Monitor V2）と部品の見た目の宣言（manifest）は GPUI が埋め込む。
use std::path::{Path, PathBuf};

#[path = "src/icon.rs"]
#[allow(dead_code)]
mod icon;

/// アプリの名前（src/lib.rs の brand と同じ。exe のプロパティに出る）
const NAME: &str = "GlanceBoard";
const SUBTITLE: &str = "ひと目で分かるダッシュボード";

/// 中身が違うときだけ書く（同じ物を書き直すと、作り直しが続く）
fn write_if_changed(p: &Path, body: &[u8]) {
    if std::fs::read(p).ok().as_deref() != Some(body) {
        std::fs::write(p, body).unwrap_or_else(|e| panic!("書けません（{}）: {e}", p.display()));
    }
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon.rs");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    // 窓の中で使う絵（起動画面・ようこその面）。include_bytes!(concat!(env!("OUT_DIR"), …)) で取り込む
    write_if_changed(&out.join("icon.png"), &icon::png(256));
    write_if_changed(&out.join("icon.ico"), &icon::ico());
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        windows_resource(&out);
    }
}

/// exe のアイコン（ID 1。GPUI の窓が題名の横・タスクバーに出すのもこの ID）と、プロパティの「詳細」に出る版の情報。
fn windows_resource(out: &Path) {
    let ver = std::env::var("CARGO_PKG_VERSION").unwrap();
    let nums: Vec<u16> = ver.split('.').map(|n| n.parse().unwrap_or(0)).chain([0; 4]).take(4).collect();
    let comma = nums.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "icon.ico"
1 VERSIONINFO
FILEVERSION {comma}
PRODUCTVERSION {comma}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "041104B0"
    BEGIN
      VALUE "FileDescription", "{NAME} — {SUBTITLE}"
      VALUE "ProductName", "{NAME}"
      VALUE "FileVersion", "{ver}"
      VALUE "ProductVersion", "{ver}"
      VALUE "OriginalFilename", "{NAME}.exe"
      VALUE "InternalName", "{NAME}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0411, 1200
  END
END
"#
    );
    let rc_path = out.join("app.rc");
    write_if_changed(&rc_path, rc.as_bytes());
    embed_resource::compile(&rc_path, embed_resource::NONE).manifest_optional().expect("exe のアイコンと版の情報を埋め込めません");
}
