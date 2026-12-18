//! 画面の状態（開いているファイル・ボード・数えた答え・知らせ）。画面のどこからでも `state(cx)` で取る。
//!
//! 決め:
//! - ボードを変える口は `edit` の 1 つだけ（変えたら覚えに書き、数え直す）。保存の操作を覚えさせない。
//! - 読み込みと数えは裏の糸で（画面は止めない）。古い答えが後から届いたら捨てる（番号 gen で見分ける）。
//! - 開いているファイルが書き換わったら、自動で読み直す（ボードはそのまま）。

use gb_core::board::{Board, Panel, Period, SourceRef, View};
use gb_core::eval::{self, BoardOut};
use gb_core::layout::{self, Rect};
use gb_core::load::{self, SourceInfo};
use gb_core::profile::{self, ColumnStat};
use gb_core::query::{Agg, Measure};
use gb_core::store::{self, Saved};
use gb_core::suggest;
use gb_core::table::{Kind, Table};
use gpui::{App, AppContext, Context, Entity, Global, Task};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// 開いているファイルの表。
#[derive(Clone)]
pub struct Data {
    pub info: SourceInfo,
    pub source: SourceRef,
    pub table: Arc<Table>,
    pub stats: Arc<Vec<ColumnStat>>,
    /// 読み込みにかかった時間・読み込んだ時刻
    pub took: Duration,
    pub at: i64,
    pub modified: Option<SystemTime>,
}

impl Data {
    pub fn stat(&self, column: &str) -> Option<&ColumnStat> {
        self.stats.iter().find(|s| s.name == column)
    }
}

/// 下に少しの間出す知らせ（元に戻せる物は「元に戻す」付き）。
#[derive(Clone)]
pub struct Note {
    pub text: String,
    pub bad: bool,
    pub undo: bool,
    pub at: Instant,
}

/// 知らせを出しておく長さ。
pub const NOTE_FOR: Duration = Duration::from_secs(5);
/// 開いているファイルが書き換わったかを見る間。
const WATCH: Duration = Duration::from_secs(2);

pub struct AppState {
    home: PathBuf,
    pub saved: Saved,
    pub data: Option<Data>,
    pub board: Option<Board>,
    pub out: Option<Arc<BoardOut>>,
    /// 数えている（答えが古い）
    pub computing: bool,
    /// いましている読み込み（字で）。None なら何もしていない
    pub busy: Option<String>,
    /// 開けなかった訳（題・詳しく）。ようこその面に出す
    pub error: Option<(String, String)>,
    /// 組み直しているパネル
    pub editing: Option<u64>,
    pub note: Option<Note>,
    /// 外したパネル（元に戻す）
    removed: Option<(usize, Panel)>,
    /// 数え直しの番号（古い答えを捨てる）
    eval_gen: u64,
    load_gen: u64,
    _watch: Task<()>,
}

#[derive(Clone)]
struct StateHandle(Entity<AppState>);
impl Global for StateHandle {}

/// 状態（画面のどこからでも）。
pub fn state(cx: &App) -> Entity<AppState> {
    cx.global::<StateHandle>().0.clone()
}

/// 状態を作って置く（窓を開く前に 1 度）。restore: 前に開いていたファイルを開き直す。
pub fn install(cx: &mut App, home: PathBuf, restore: bool) -> Entity<AppState> {
    let e = cx.new(|cx| AppState::new(home, cx));
    cx.set_global(StateHandle(e.clone()));
    if restore {
        e.update(cx, |s, cx| s.restore(cx));
    }
    e
}

/// 読み込みの答え。
type Loaded = Result<(SourceInfo, Table, Vec<ColumnStat>, Duration), String>;

/// ファイルを調べて表を読む（裏の糸）。table: 読む表（None なら覚えか、いちばん大きい表）。
fn read(path: &Path, table: Option<String>, saved_tables: Vec<String>) -> Loaded {
    let t0 = Instant::now();
    let info = load::inspect(path)?;
    let name = table
        .filter(|t| info.tables.iter().any(|x| &x.name == t))
        .or_else(|| saved_tables.into_iter().find(|t| info.tables.iter().any(|x| &x.name == t)))
        .or_else(|| info.tables.iter().max_by_key(|t| t.rows.unwrap_or(0)).map(|t| t.name.clone()))
        .ok_or_else(|| "表がありません（中身が空のファイルです）".to_string())?;
    let t = load::load(path, &name)?;
    let stats = profile::profile(&t);
    Ok((info, t, stats, t0.elapsed()))
}

impl AppState {
    fn new(home: PathBuf, cx: &mut Context<Self>) -> Self {
        let saved = store::load(&home);
        let watch = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(WATCH).await;
                let Ok(()) = this.update(cx, |s, cx| s.check_changed(cx)) else { return };
            }
        });
        AppState {
            home,
            saved,
            data: None,
            board: None,
            out: None,
            computing: false,
            busy: None,
            error: None,
            editing: None,
            note: None,
            removed: None,
            eval_gen: 0,
            load_gen: 0,
            _watch: watch,
        }
    }

    /// 覚えの置き場。
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// 前に開いていたファイルを開き直す（無ければ何もしない。ようこその面が出る）。
    pub fn restore(&mut self, cx: &mut Context<Self>) {
        let last = self.saved.active.as_deref().and_then(|id| self.saved.board(id)).map(|b| b.source.clone());
        if let Some(src) = last.filter(|s| s.path.exists()) {
            self.open_table(src.path, Some(src.table), cx);
        }
    }

    /// ファイルを開く（表は覚えか、いちばん大きい表）。
    pub fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.open_table(path, None, cx);
    }

    /// ファイルの表を開く。
    pub fn open_table(&mut self, path: PathBuf, table: Option<String>, cx: &mut Context<Self>) {
        self.load_gen += 1;
        let token = self.load_gen;
        let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        self.busy = Some(format!("{name} を読み込んでいます"));
        self.error = None;
        cx.notify();
        // 前に見ていた表（このファイルのボードのうち、新しく使った順）
        let known: Vec<String> = self.saved.boards.iter().rev().filter(|b| b.source.path == path).map(|b| b.source.table.clone()).collect();
        let p = path.clone();
        let task = cx.background_spawn(async move { read(&p, table, known) });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |s, cx| {
                if s.load_gen == token {
                    s.loaded(path, r, false, cx)
                }
            });
        })
        .detach();
    }

    /// 開いているファイルを読み直す（ボードはそのまま）。
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &self.data else { return };
        let (path, table) = (d.source.path.clone(), d.source.table.clone());
        self.load_gen += 1;
        let token = self.load_gen;
        self.busy = Some("読み直しています".into());
        cx.notify();
        let p = path.clone();
        let task = cx.background_spawn(async move { read(&p, Some(table), vec![]) });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |s, cx| {
                if s.load_gen == token {
                    s.loaded(path, r, true, cx)
                }
            });
        })
        .detach();
    }

    /// 見本のデータ（作り物の仕上ラインの作業実績）を作って開く。
    pub fn open_sample(&mut self, cx: &mut Context<Self>) {
        self.busy = Some("見本のデータを作っています".into());
        cx.notify();
        let dir = self.home.join("見本");
        let task = cx.background_spawn(async move { gb_core::sample::ensure(&dir) });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |s, cx| match r {
                Ok(p) => s.open(p, cx),
                Err(e) => {
                    s.busy = None;
                    s.error = Some(("見本を作れません".into(), e));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn loaded(&mut self, path: PathBuf, r: Loaded, reload: bool, cx: &mut Context<Self>) {
        self.busy = None;
        match r {
            Err(e) => {
                let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                if reload {
                    self.say(format!("読み直せません: {e}"), true, cx);
                } else {
                    self.error = Some((format!("{name} を開けません"), e));
                }
            }
            Ok((info, table, stats, took)) => {
                let source = SourceRef { path: path.clone(), table: table.name.clone() };
                let id = suggest::board_id(&source);
                let rows = table.rows;
                let mut board = match self.saved.board(&id) {
                    Some(b) => b.clone(),
                    None => suggest::auto_board(&source, &table, &stats),
                };
                board.settle();
                let modified = info.modified;
                self.data =
                    Some(Data { info, source, table: Arc::new(table), stats: Arc::new(stats), took, at: gb_core::time::now(), modified });
                if self.board.as_ref().map(|b| &b.id) != Some(&board.id) {
                    self.editing = None;
                    self.removed = None;
                }
                self.saved.active = Some(board.id.clone());
                self.saved.touch(&path);
                self.board = Some(board.clone());
                self.saved.put(board);
                self.persist(cx);
                if reload {
                    self.say(format!("ファイルが変わったので読み直しました（{} 行）", gb_core::fmt::grouped(rows as f64, 0)), false, cx);
                }
                self.recompute(cx);
            }
        }
        cx.notify();
    }

    /// ファイルを閉じて、ようこその面へ戻る。
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.load_gen += 1;
        self.data = None;
        self.board = None;
        self.out = None;
        self.editing = None;
        self.saved.active = None;
        self.persist(cx);
        cx.notify();
    }

    /// 最近のファイルから外す（無くなったファイル）。
    pub fn forget(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.saved.recent.retain(|p| p != path);
        self.persist(cx);
        cx.notify();
    }

    fn check_changed(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let Some(d) = &self.data else { return };
        let now = load::modified(&d.source.path);
        if now.is_some() && now != d.modified {
            self.reload(cx);
        }
    }

    /// ボードを変える（唯一の口）。変えたら覚えに書いて数え直す。
    pub fn edit(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Board)) {
        let Some(b) = self.board.as_mut() else { return };
        f(b);
        b.settle();
        let b = b.clone();
        self.saved.put(b);
        self.persist(cx);
        self.recompute(cx);
        cx.notify();
    }

    pub fn set_period(&mut self, p: Period, cx: &mut Context<Self>) {
        self.edit(cx, |b| b.period = p);
    }

    /// グラフの棒・項目を押した（その値で絞る・外す）。
    pub fn toggle_value(&mut self, column: &str, value: &str, cx: &mut Context<Self>) {
        self.edit(cx, |b| b.toggle_value(column, value));
    }

    pub fn remove_slicer(&mut self, i: usize, cx: &mut Context<Self>) {
        self.edit(cx, |b| {
            if i < b.slicers.len() {
                b.slicers.remove(i);
            }
        });
    }

    pub fn clear_slicers(&mut self, cx: &mut Context<Self>) {
        self.edit(cx, |b| b.slicers.clear());
    }

    /// パネルを足して、組む窓を開く。列を渡せば、その列に合う見せ方で。
    pub fn add_panel(&mut self, column: Option<&str>, cx: &mut Context<Self>) {
        let Some(d) = &self.data else { return };
        let Some(b) = &self.board else { return };
        let id = b.next_panel_id();
        let p = match column.and_then(|c| d.stat(c)) {
            Some(s) if s.kind == Kind::Time => {
                let mut p = Panel::new(id, View::Column, Measure::count());
                p.bucket = None;
                p
            }
            Some(s) if s.kind == Kind::Bool => Panel::new(id, View::Kpi, Measure::of(Agg::Mean, &s.name)),
            Some(s) if s.kind.is_numeric() && !s.categorical => Panel::new(id, View::Kpi, Measure::of(Agg::Sum, &s.name)),
            Some(s) if s.identifier => Panel::new(id, View::Kpi, Measure::of(Agg::Distinct, &s.name)),
            Some(s) => {
                let mut p = Panel::new(id, View::Bar, Measure::count());
                p.group = Some(s.name.clone());
                p
            }
            None => {
                // まだボードに無い、項目の列で横棒
                let used: Vec<&str> = b.panels.iter().filter_map(|p| p.group.as_deref()).collect();
                let g = d
                    .stats
                    .iter()
                    .find(|s| s.categorical && !s.identifier && !used.contains(&s.name.as_str()))
                    .or(d.stats.iter().find(|s| s.categorical));
                match g {
                    Some(g) => {
                        let mut p = Panel::new(id, View::Bar, Measure::count());
                        p.group = Some(g.name.clone());
                        p
                    }
                    None => Panel::new(id, View::Kpi, Measure::count()),
                }
            }
        };
        let time_col = d.stats.iter().find(|s| s.kind == Kind::Time).map(|s| s.name.clone());
        self.edit(cx, |b| {
            if p.view.needs_time() && b.time_column.is_none() {
                b.time_column = time_col;
            }
            b.panels.push(p);
        });
        self.editing = Some(id);
        self.say("パネルを足しました。右の欄で組み直せます".into(), false, cx);
    }

    pub fn update_panel(&mut self, id: u64, cx: &mut Context<Self>, f: impl FnOnce(&mut Panel)) {
        self.edit(cx, |b| {
            if let Some(p) = b.panel_mut(id) {
                f(p)
            }
        });
    }

    /// パネルを外す（「元に戻す」で戻せる）。
    pub fn remove_panel(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(b) = &self.board else { return };
        let Some(i) = b.panels.iter().position(|p| p.id == id) else { return };
        let p = b.panels[i].clone();
        let title = p.title();
        self.edit(cx, |b| {
            b.panels.remove(i);
        });
        self.removed = Some((i, p));
        if self.editing == Some(id) {
            self.editing = None;
        }
        self.post(Note { text: format!("「{title}」を外しました"), bad: false, undo: true, at: Instant::now() }, cx);
    }

    /// 外したパネルを元の場所へ戻す。
    pub fn undo_remove(&mut self, cx: &mut Context<Self>) {
        let Some((i, p)) = self.removed.take() else { return };
        self.edit(cx, |b| b.panels.insert(i.min(b.panels.len()), p));
        self.note = None;
    }

    /// パネルを置く（動かす・大きさを変える）。当たったパネルは下へ押される。
    pub fn place_panel(&mut self, id: u64, at: Rect, cx: &mut Context<Self>) {
        self.edit(cx, |b| b.place(id, at));
    }

    /// パネルを升の単位で動かす・大きさを変える（キー。dx・dy は位置、dw・dh は大きさ）。
    pub fn nudge_panel(&mut self, id: u64, (dx, dy, dw, dh): (i32, i32, i32, i32), cx: &mut Context<Self>) {
        let Some(r) = self.board.as_ref().and_then(|b| b.panel(id)).and_then(|p| p.at) else { return };
        let at = Rect {
            x: (r.x as i32 + dx).clamp(0, layout::COLS as i32 - r.w as i32) as u8,
            y: (r.y as i32 + dy).max(0) as u16,
            w: (r.w as i32 + dw).clamp(1, layout::COLS as i32 - r.x as i32) as u8,
            h: (r.h as i32 + dh).max(1) as u16,
        };
        // 上下は 1 段ずつだと寄せで元へ戻るので、隣のパネルと入れ替わる所まで動かす
        let at = if dy < 0 {
            let above = self.board.as_ref().map(|b| b.rects()).unwrap_or_default();
            let hit = above.iter().filter(|o| **o != r && o.x < r.x + r.w && r.x < o.x + o.w && o.bottom() <= r.y).map(|o| o.y).max();
            Rect { y: hit.unwrap_or(0), ..at }
        } else if dy > 0 {
            let below = self.board.as_ref().map(|b| b.rects()).unwrap_or_default();
            let hit =
                below.iter().filter(|o| **o != r && o.x < r.x + r.w && r.x < o.x + o.w && o.y >= r.bottom()).map(|o| o.bottom()).min();
            Rect { y: hit.map_or(at.y, |b| b - r.h).max(at.y), ..at }
        } else {
            at
        };
        self.place_panel(id, at, cx);
    }

    /// パネルを写して、すぐ下に置き、組む欄を開く。
    pub fn duplicate_panel(&mut self, id: u64, cx: &mut Context<Self>) {
        let mut new = None;
        self.edit(cx, |b| new = b.duplicate(id));
        if new.is_some() {
            self.editing = new;
            self.say("パネルを写して、すぐ下に置きました".into(), false, cx);
        }
    }

    /// ボードを最初の形（表の形から組んだ物）に戻す。
    pub fn reset_board(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &self.data else { return };
        let fresh = suggest::auto_board(&d.source, &d.table, &d.stats);
        self.editing = None;
        self.edit(cx, |b| *b = fresh);
        self.say("ボードを最初の形に戻しました".into(), false, cx);
    }

    pub fn set_editing(&mut self, id: Option<u64>, cx: &mut Context<Self>) {
        self.editing = id;
        cx.notify();
    }

    /// 知らせを出す。
    pub fn say(&mut self, text: String, bad: bool, cx: &mut Context<Self>) {
        self.post(Note { text, bad, undo: false, at: Instant::now() }, cx);
    }

    /// 知らせを出し、少ししたら消す（後から出た知らせは消さない）。
    fn post(&mut self, n: Note, cx: &mut Context<Self>) {
        let at = n.at;
        self.note = Some(n);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTE_FOR).await;
            let _ = this.update(cx, |s, cx| {
                if s.note.as_ref().map(|n| n.at) == Some(at) {
                    s.note = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn dismiss_note(&mut self, cx: &mut Context<Self>) {
        self.note = None;
        cx.notify();
    }

    fn persist(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = store::save(&self.home, &self.saved) {
            self.say(e, true, cx);
        }
    }

    /// 数え直す（裏の糸。古い答えは捨てる）。
    fn recompute(&mut self, cx: &mut Context<Self>) {
        let (Some(d), Some(b)) = (&self.data, &self.board) else { return };
        self.eval_gen += 1;
        let token = self.eval_gen;
        self.computing = true;
        let (t, b) = (d.table.clone(), b.clone());
        let task = cx.background_spawn(async move { eval::eval(&t, &b) });
        cx.spawn(async move |this, cx| {
            let out = task.await;
            let _ = this.update(cx, |s, cx| {
                if s.eval_gen == token {
                    s.out = Some(Arc::new(out));
                    s.computing = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
