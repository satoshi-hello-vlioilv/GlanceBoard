//! 覚え（ボードと最近のファイル）。変えるたびに自動で保存する（保存の操作を覚えさせない）。
//!
//! 置き場所: 環境変数 `GB_HOME` → Windows は `%LOCALAPPDATA%\GlanceBoard` → ほかは `~/.local/share/GlanceBoard`。
//! 書くときは一時ファイルに書いてから置き換える（途中で落ちても、前の覚えが残る）。

use crate::board::Board;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 最近のファイルを覚える数。
pub const RECENT_MAX: usize = 8;
const FILE: &str = "glanceboard.json";
const VERSION: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub boards: Vec<Board>,
    /// 開いていたボード（id）
    #[serde(default)]
    pub active: Option<String>,
    /// 最近開いたファイル（新しい順）
    #[serde(default)]
    pub recent: Vec<PathBuf>,
}

impl Saved {
    /// 最近のファイルの先頭に入れる（同じ物は前へ動かす）。
    pub fn touch(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(RECENT_MAX);
    }

    /// ボードを入れる・置き換える（id で同じ物）。
    pub fn put(&mut self, b: Board) {
        match self.boards.iter_mut().find(|x| x.id == b.id) {
            Some(x) => *x = b,
            None => self.boards.push(b),
        }
    }

    pub fn board(&self, id: &str) -> Option<&Board> {
        self.boards.iter().find(|b| b.id == id)
    }
}

/// 覚えの置き場所（フォルダ）。
pub fn home() -> PathBuf {
    if let Some(p) = std::env::var_os("GB_HOME").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    if cfg!(windows) {
        if let Some(p) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(p).join("GlanceBoard");
        }
    }
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("GlanceBoard")
}

/// 読む（無い・壊れているときは空。壊れた物は .broken に残して、黙って消さない）。
pub fn load(dir: &Path) -> Saved {
    let path = dir.join(FILE);
    let Ok(text) = std::fs::read_to_string(&path) else { return Saved::default() };
    match serde_json::from_str::<Saved>(&text) {
        Ok(s) => s,
        Err(_) => {
            let _ = std::fs::rename(&path, path.with_extension("json.broken"));
            Saved::default()
        }
    }
}

/// 書く。
pub fn save(dir: &Path, s: &Saved) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("覚えのフォルダを作れません（{}）: {e}", dir.display()))?;
    let mut s = s.clone();
    s.version = VERSION;
    let text = serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?;
    let path = dir.join(FILE);
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("覚えを書けません: {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("覚えを置き換えられません: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::SourceRef;

    #[test]
    fn boards_survive_a_round_trip_and_a_broken_file_is_kept() {
        let dir = std::env::temp_dir().join(format!("gb-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load(&dir), Saved::default());

        let t = crate::sample::table(500, crate::time::parse("2026-10-02 12:00").unwrap());
        let src = SourceRef { path: "見本.sqlite3".into(), table: t.name.clone() };
        let mut b = crate::suggest::auto_board(&src, &t, &crate::profile::profile(&t));
        b.toggle_value("設備", "CR1");
        let mut s = Saved { active: Some(b.id.clone()), ..Default::default() };
        s.put(b.clone());
        for i in 0..10 {
            s.touch(Path::new(&format!("f{i}.parquet")));
        }
        s.touch(Path::new("f3.parquet"));
        assert_eq!(s.recent.len(), RECENT_MAX);
        assert_eq!(s.recent[0], Path::new("f3.parquet"));
        save(&dir, &s).unwrap();
        let back = load(&dir);
        assert_eq!(back.board(&b.id), Some(&b));
        assert_eq!(back.recent, s.recent);

        std::fs::write(dir.join(FILE), "{ 壊れた").unwrap();
        assert_eq!(load(&dir), Saved::default());
        assert!(dir.join("glanceboard.json.broken").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
