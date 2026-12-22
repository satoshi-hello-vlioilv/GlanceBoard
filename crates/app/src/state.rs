//! 画面の状態（開いているファイル・ボード・数えた答え・知らせ）。画面のどこからでも `state(cx)` で取る。
//!
//! 決め:
//! - ボードを変える口は `edit` の 1 つだけ（変えたら覚えに書き、数え直す）。保存の操作を覚えさせない。
//! - 読み込みと数えは裏の糸で（画面は止めない）。古い答えが後から届いたら捨てる（番号 gen で見分ける）。
//! - 開いているファイルが書き換わったら、自動で読み直す（ボードはそのまま）。

use gb_core::board::{Board, Panel, Period, SourceRef, View};
use gb_core::combine::{self, Group, Link};
use gb_core::eval::{self, BoardOut};
use gb_core::history::History;
use gb_core::layout::{self, Rect};
use gb_core::load::{self, SourceInfo};
use gb_core::profile::{self, ColumnStat};
use gb_core::query::Measure;
use gb_core::slot::{self, Slot};
use gb_core::store::{self, Saved};
use gb_core::suggest;
use gb_core::table::{Kind, Table};
use gpui::{App, AppContext, Context, Entity, Global, Task};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// 組み合わせた表 1 つ（読めた物と、読めなかった訳）。
#[derive(Clone)]
pub struct Part {
    pub link: Link,
    pub table: Result<Arc<Table>, String>,
    pub modified: Option<SystemTime>,
}

/// 開いているファイルの表（組み合わせた物を含む）。
#[derive(Clone)]
pub struct Data {
    pub info: SourceInfo,
    pub source: SourceRef,
    /// 元の表（組み合わせる前）
    pub base: Arc<Table>,
    /// 組み合わせた表（ボードの links と同じ順）
    pub parts: Arc<Vec<Part>>,
    /// 組み合わせた答え（ボードはこれを数える）
    pub table: Arc<Table>,
    /// 列のまとまり（どの表の列か）
    pub groups: Arc<Vec<Group>>,
    /// 組み合わせごとの知らせ（links と同じ順。合わなかった行・読めなかった訳）
    pub link_notes: Arc<Vec<Option<String>>>,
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

/// 下に少しの間出す知らせ（外した後は「元に戻す」、戻した後は「やり直す」付き）。
#[derive(Clone)]
pub struct Note {
    pub text: String,
    pub bad: bool,
    /// 失敗ではないが、気にかけてほしい（琥珀）
    pub warn: bool,
    pub act: Option<NoteAct>,
    pub at: Instant,
}

/// 知らせに添えるボタン。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NoteAct {
    Undo,
    Redo,
}

impl NoteAct {
    pub fn label(self) -> &'static str {
        match self {
            NoteAct::Undo => "元に戻す",
            NoteAct::Redo => "やり直す",
        }
    }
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
    /// ボードの変更の歴史（元に戻す・やり直す。開いているボードの間だけ）
    history: History,
    /// ガントを左右へ送った所（パネルごと）。見方なのでボードには入れない（元に戻すの歴史にも、保存にも）
    pub pans: HashMap<u64, Pan>,
    /// 見せたいパネル（足した・写したばかり）。升はそこまで送って見せる（足した物が画面の外で、気づけないのを防ぐ）
    pub reveal: Option<u64>,
    /// 人が今動かした・大きさを変えたパネル（収めるときに、その高さは変えない）
    touched: Option<u64>,
    /// 数え直しの番号（古い答えを捨てる）
    eval_gen: u64,
    /// 前に数えた答え（その時の表と組で。表が替わったら使わない）
    memo: Option<(Arc<Table>, Arc<eval::Memo>)>,
    load_gen: u64,
    _watch: Task<()>,
}

/// ガントの見ている所。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pan {
    /// 見ている窓の終わりの時刻（ミリ秒）。None は最新の側（読み直して増えた分にもついていく）
    pub end: Option<i64>,
    /// ホイールで送り切れなかった端数（px）。小刻みに動く板でも送れるように貯める
    pub rest: f32,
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
struct Read {
    info: SourceInfo,
    base: Arc<Table>,
    parts: Vec<Part>,
    built: Built,
    took: Duration,
}
type Loaded = Result<Read, String>;

/// 組み合わせて調べた答え。
struct Built {
    table: Table,
    groups: Vec<Group>,
    notes: Vec<Option<String>>,
    stats: Vec<ColumnStat>,
}

/// 組み合わせる表を 1 つ読む。
fn read_part(link: &Link) -> Part {
    let s = link.source();
    Part { link: link.clone(), table: load::load(&s.path, &s.table).map(Arc::new), modified: load::modified(&s.path) }
}

/// 元の表に、読めた組み合わせを当てて、列を調べる。読めなかった物は訳を知らせに書く。
fn build(base: &Table, parts: &[Part]) -> Built {
    let ok: Vec<(Link, Arc<Table>)> = parts.iter().filter_map(|p| p.table.as_ref().ok().map(|t| (p.link.clone(), t.clone()))).collect();
    let mut c = combine::apply(base, &ok);
    // apply の番号（読めた物だけの順）を links の順へ戻す
    let at: Vec<usize> = parts.iter().enumerate().filter(|(_, p)| p.table.is_ok()).map(|(i, _)| i).collect();
    for g in &mut c.groups {
        g.link = g.link.map(|i| at[i]);
    }
    let mut notes = vec![None; parts.len()];
    for (i, n) in at.iter().zip(c.notes) {
        notes[*i] = n;
    }
    for (i, p) in parts.iter().enumerate() {
        if let Err(e) = &p.table {
            notes[i] = Some(format!("読めません: {e}"));
        }
    }
    let stats = profile::profile(&c.table);
    Built { table: c.table, groups: c.groups, notes, stats }
}

/// ファイルを調べて表を読む（裏の糸）。table: 読む表（None なら覚えか、いちばん大きい表）。
/// links: 表ごとの覚えた組み合わせ（ボードの id → links）。あれば一緒に読んで組み合わせる。
fn read(path: &Path, table: Option<String>, saved_tables: Vec<String>, links: HashMap<String, Vec<Link>>) -> Loaded {
    let t0 = Instant::now();
    let info = load::inspect(path)?;
    let name = table
        .filter(|t| info.tables.iter().any(|x| &x.name == t))
        .or_else(|| saved_tables.into_iter().find(|t| info.tables.iter().any(|x| &x.name == t)))
        .or_else(|| info.tables.iter().max_by_key(|t| t.rows.unwrap_or(0)).map(|t| t.name.clone()))
        .ok_or_else(|| "表がありません（中身が空のファイルです）".to_string())?;
    let base = Arc::new(load::load(path, &name)?);
    let source = SourceRef { path: path.to_path_buf(), table: name };
    let parts: Vec<Part> = links.get(&suggest::board_id(&source)).map(|ls| ls.iter().map(read_part).collect()).unwrap_or_default();
    let built = build(&base, &parts);
    Ok(Read { info, base, parts, built, took: t0.elapsed() })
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
            history: History::default(),
            pans: HashMap::new(),
            reveal: None,
            touched: None,
            eval_gen: 0,
            memo: None,
            load_gen: 0,
            _watch: watch,
        }
    }

    /// 覚えの置き場。
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// 覚えたボードの組み合わせ（id → links）。読み込みの糸へ渡す。開いているボードの物を先に（覚えより新しい）。
    fn saved_links(&self) -> HashMap<String, Vec<Link>> {
        let mut m: HashMap<String, Vec<Link>> =
            self.saved.boards.iter().filter(|b| !b.links.is_empty()).map(|b| (b.id.clone(), b.links.clone())).collect();
        if let Some(b) = &self.board {
            m.insert(b.id.clone(), b.links.clone());
        }
        m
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
        let links = self.saved_links();
        let task = cx.background_spawn(async move { read(&p, table, known, links) });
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
        let links = self.saved_links();
        let task = cx.background_spawn(async move { read(&p, Some(table), vec![], links) });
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
            Ok(Read { info, base, parts, built, took }) => {
                let source = SourceRef { path: path.clone(), table: base.name.clone() };
                let id = suggest::board_id(&source);
                let rows = built.table.rows;
                let mut board = match self.saved.board(&id) {
                    Some(b) => b.clone(),
                    None => suggest::auto_board(&source, &built.table, &built.stats),
                };
                board.settle();
                let modified = info.modified;
                self.data = Some(Data {
                    info,
                    source,
                    base,
                    parts: Arc::new(parts),
                    table: Arc::new(built.table),
                    groups: Arc::new(built.groups),
                    link_notes: Arc::new(built.notes),
                    stats: Arc::new(built.stats),
                    took,
                    at: gb_core::time::now(),
                    modified,
                });
                if self.board.as_ref().map(|b| &b.id) != Some(&board.id) {
                    self.editing = None;
                    self.history.clear();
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
        self.memo = None;
        self.history.clear();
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
        let changed = |path: &Path, was: Option<SystemTime>| {
            let now = load::modified(path);
            now.is_some() && now != was
        };
        if changed(&d.source.path, d.modified) || d.parts.iter().any(|p| changed(&p.link.source().path, p.modified)) {
            self.reload(cx);
        }
    }

    /// ボードを変える（唯一の口）。変えたら歴史に積み、覚えに書いて数え直す。
    pub fn edit(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Board)) {
        let Some(before) = self.board.clone() else { return };
        let mut b = before.clone();
        f(&mut b);
        b.settle();
        if b == before {
            return;
        }
        // 知らせの「元に戻す」「やり直す」は、その知らせの事を指す。ほかに何か変えたら出さない（ページをめくるだけは残す）
        if self.history.record(&before, &b, Instant::now())
            && let Some(n) = self.note.as_mut()
        {
            n.act = None;
        }
        self.put_board(b, cx);
    }

    /// 1 画面に収める型で、見ているページを cap 段に収まるよう低くする（画面の大きさから決まる事なので、歴史には積まない。
    /// 元に戻すと前の形に戻り、また収める）。変えたら true。
    pub fn fit_to(&mut self, cap: u16, cx: &mut Context<Self>) -> bool {
        let Some(before) = self.board.clone() else { return false };
        let mut b = before.clone();
        let stats = self.data.as_ref().map(|d| d.stats.clone()).unwrap_or_default();
        // 人が今変えたパネルは、その高さのまま（変えた直後だけ。開いた・窓を変えただけなら、どれも同じに扱う）
        let keep = self.touched.filter(|_| self.history.recent(Instant::now()));
        if b.scroll || !b.squeeze_page(b.page, cap, suggest::fit_floor(&stats, keep)) {
            return false;
        }
        let n = b.panels.iter().zip(&before.panels).filter(|(a, z)| a.at.map(|r| r.h) != z.at.map(|r| r.h)).count();
        // 人が動かした・広げた・足した直後なら、その変更とまとめて歴史に積み（戻すと詰める前の形）、低くしたと知らせる。
        // 開いた・窓の大きさを変えただけなら黙って収める（頼んでいない変更を戻せる物として見せない）
        let now = Instant::now();
        let after_edit = self.history.recent(now);
        if after_edit {
            self.history.record(&before, &b, now);
        }
        // 低くしても下限で止まり、まだ収まらないこともある。そのときは「収めた」と言わない（帯の「下へ続く」と食い違わせない）
        let fits = layout::depth(&b.page_rects(b.page)) <= cap;
        self.put_board(b, cx);
        if after_edit {
            if fits {
                self.say(format!("1 画面に収まるよう、パネル {n} 枚を低くしました（「戻す」で元に戻ります）"), false, cx);
            } else {
                // 仕組み（何枚を低くしたか）ではなく、今の様子と次の手を言う（v0.11.0 の評価）
                self.warn(
                    "1 画面に入りきらない分は下に続けています。上の「下へ積むにする」か、ページに分けると見やすくなります".into(),
                    cx,
                );
            }
        }
        true
    }

    /// ボードを置き換えて、覚えに書いて数え直す（歴史には積まない）。
    fn put_board(&mut self, b: Board, cx: &mut Context<Self>) {
        self.saved.put(b.clone());
        self.board = Some(b);
        self.persist(cx);
        self.recompute(cx);
        cx.notify();
    }

    /// 1 つ前へ戻す（Ctrl+Z）。何を戻したかを知らせ、「やり直す」を添える。
    pub fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(now) = self.board.clone() else { return };
        match self.history.undo(&now) {
            Some((b, words)) => self.step_history(now, b, format!("元に戻しました: {words}"), NoteAct::Redo, cx),
            None => self.say("戻せる変更はありません".into(), false, cx),
        }
    }

    /// 戻した物をやり直す（Ctrl+Y）。
    pub fn redo(&mut self, cx: &mut Context<Self>) {
        let Some(now) = self.board.clone() else { return };
        match self.history.redo(&now) {
            Some((b, words)) => self.step_history(now, b, format!("やり直しました: {words}"), NoteAct::Undo, cx),
            None => self.say("やり直せる変更はありません".into(), false, cx),
        }
    }

    fn step_history(&mut self, now: Board, b: Board, text: String, act: NoteAct, cx: &mut Context<Self>) {
        if self.editing.is_some_and(|id| b.panel(id).is_none()) {
            self.editing = None;
        }
        let relink = now.links != b.links;
        self.put_board(b, cx);
        // つなぐ表が変わったら、表を作り直す（覚えたボードのつなぎで読み直す）
        if relink {
            self.reload(cx);
        }
        self.post(Note { text, bad: false, warn: false, act: Some(act), at: Instant::now() }, cx);
    }

    /// 戻すと何が戻るか・やり直すと何が起きるか（ボタンの説明に）。
    pub fn next_undo(&self) -> Option<&str> {
        self.history.next_undo()
    }

    pub fn next_redo(&self) -> Option<&str> {
        self.history.next_redo()
    }

    /// 知らせのボタンを押した。
    pub fn note_act(&mut self, act: NoteAct, cx: &mut Context<Self>) {
        match act {
            NoteAct::Undo => self.undo(cx),
            NoteAct::Redo => self.redo(cx),
        }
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

    /// その列の絞り込みをすべて外す（スライサーの「すべて」）。
    pub fn clear_column(&mut self, column: &str, cx: &mut Context<Self>) {
        self.edit(cx, |b| b.clear_column(column));
    }

    pub fn clear_slicers(&mut self, cx: &mut Context<Self>) {
        self.edit(cx, |b| b.slicers.clear());
    }

    /// パネルを足して、組む窓を開く。列を渡せば、その列に合う見せ方で。
    pub fn add_panel(&mut self, column: Option<&str>, cx: &mut Context<Self>) {
        let Some(p) = self.new_panel(column) else { return };
        let id = p.id;
        // 横棒は、棒の本数に合う高さで置く（大きな空きを持ったパネルで、ボードを 1 画面からはみ出させない）
        let rows = self.data.as_ref().and_then(|d| suggest::bar_rows(&p, &d.stats)).filter(|_| p.view == View::Bar);
        self.with_time_column(p.view, cx, |b| {
            b.panels.push(Panel { page: b.page, ..p });
            b.settle();
            if let Some(h) = rows
                && let Some(r) = b.panel(id).and_then(|p| p.at)
            {
                b.place(id, Rect { h, ..r });
            }
            b.widen_into_row(id);
        });
        self.editing = Some(id);
        self.reveal = Some(id);
        self.say("パネルを足しました。右の欄で設定を変えられます".into(), false, cx);
    }

    /// 列を升の空いた所へ落とした（その列に合う見せ方のパネルを、落とした所に作る）。
    pub fn drop_column(&mut self, column: &str, at: Rect, cx: &mut Context<Self>) {
        let Some(p) = self.new_panel(Some(column)) else { return };
        let title = p.title();
        self.with_time_column(p.view, cx, |b| b.insert(p, at));
        self.say(format!("「{title}」を作りました"), false, cx);
    }

    /// 列をパネルの受け口へ落とした。
    pub fn put_column(&mut self, id: u64, put: Slot, column: &str, cx: &mut Context<Self>) {
        let Some(d) = self.data.as_ref() else { return };
        let Some(s) = d.stat(column).cloned() else { return };
        // 明細が今見せている列（決めていなければ左から）。列を足しても、見せていた列は残す
        let shown: Vec<String> = d.table.columns.iter().take(gb_core::eval::TABLE_COLUMNS).map(|c| c.name.clone()).collect();
        self.update_panel(id, cx, move |p| slot::put(p, put, &s, &shown));
        if let Some(t) = self.board.as_ref().and_then(|b| b.panel(id)).map(|p| p.title()) {
            self.say(format!("「{t}」にしました"), false, cx);
        }
    }

    /// 列だけから作るパネル（列が無ければ、まだボードに無い項目の列で横棒）。
    fn new_panel(&self, column: Option<&str>) -> Option<Panel> {
        let d = self.data.as_ref()?;
        let b = self.board.as_ref()?;
        let id = b.next_panel_id();
        if let Some(s) = column.and_then(|c| d.stat(c)) {
            return Some(slot::for_column(id, s));
        }
        // まだボードに無い項目の列。名前の列（設備・品種など）を、数の列（種類が少なくて項目にもなる幅など）より先に
        let used: Vec<&str> = b.panels.iter().filter_map(|p| p.group.as_deref()).collect();
        let fresh = |s: &&gb_core::profile::ColumnStat| s.categorical && !s.identifier && !used.contains(&s.name.as_str());
        let g = d
            .stats
            .iter()
            .filter(fresh)
            .find(|s| s.kind == Kind::Text)
            .or(d.stats.iter().find(fresh))
            .or(d.stats.iter().find(|s| s.categorical));
        Some(match g {
            Some(g) => slot::for_column(id, g),
            None => Panel::new(id, View::Kpi, Measure::count()),
        })
    }

    /// 推移のパネルなら、期間の列が無いときに日時の列を当ててからボードを変える。
    fn with_time_column(&mut self, view: View, cx: &mut Context<Self>, f: impl FnOnce(&mut Board)) {
        let time_col = self.data.as_ref().and_then(|d| d.stats.iter().find(|s| s.kind == Kind::Time)).map(|s| s.name.clone());
        let needs = view.needs_time();
        self.edit(cx, |b| {
            if needs && b.time_column.is_none() {
                b.time_column = time_col;
            }
            f(b);
        });
    }

    pub fn update_panel(&mut self, id: u64, cx: &mut Context<Self>, f: impl FnOnce(&mut Panel)) {
        self.edit(cx, |b| {
            if let Some(p) = b.panel_mut(id) {
                f(p)
            }
        });
    }

    /// パネルを下へ伸ばす（入りきらない中身を見せる。下の物は押し下げる）。
    pub fn grow_panel(&mut self, id: u64, rows: u16, cx: &mut Context<Self>) {
        self.touched = Some(id);
        self.edit(cx, |b| {
            if let Some(r) = b.panel(id).and_then(|p| p.at) {
                b.place(id, Rect { h: r.h + rows, ..r });
            }
        });
    }

    /// パネルを外す（「元に戻す」で戻せる）。
    pub fn remove_panel(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(title) = self.board.as_ref().and_then(|b| b.panel(id)).map(|p| p.title()) else { return };
        if self.editing == Some(id) {
            self.editing = None;
        }
        self.remove(format!("「{title}」を削除しました"), cx, |b| {
            b.remove_panel(id);
        });
    }

    /// 外す（パネル・ページ）。外す前のボードを覚え、「元に戻す」付きで知らせる。
    fn remove(&mut self, text: String, cx: &mut Context<Self>, f: impl FnOnce(&mut Board)) {
        self.edit(cx, f);
        self.post(Note { text, bad: false, warn: false, act: Some(NoteAct::Undo), at: Instant::now() }, cx);
    }

    /// ガントの見ている所を変える（見方だけ。数え直さない）。
    pub fn set_pan(&mut self, id: u64, pan: Pan, cx: &mut Context<Self>) {
        if self.pans.get(&id).copied().unwrap_or_default() != pan {
            self.pans.insert(id, pan);
            cx.notify();
        }
    }

    /// 1 画面に収める（偽）・下へ積む（真）。
    pub fn set_scroll(&mut self, scroll: bool, cx: &mut Context<Self>) {
        if self.board.as_ref().is_some_and(|b| b.scroll != scroll) {
            self.edit(cx, |b| b.scroll = scroll);
        }
    }

    /// 見るページを変える。
    pub fn set_page(&mut self, page: u16, cx: &mut Context<Self>) {
        if self.board.as_ref().is_none_or(|b| b.page == page) {
            return;
        }
        let keep = self.editing.and_then(|id| self.board.as_ref()?.panel(id)).is_some_and(|p| p.page == page);
        if !keep {
            self.editing = None;
        }
        self.edit(cx, |b| b.page = page);
    }

    /// 前・次のページへ（端では反対の端へ回る）。
    pub fn step_page(&mut self, by: i32, cx: &mut Context<Self>) {
        let Some(b) = &self.board else { return };
        let n = b.page_count() as i32;
        let page = (b.page as i32 + by).rem_euclid(n) as u16;
        self.set_page(page, cx);
    }

    /// ページを足して、そこへ移る。
    pub fn add_page(&mut self, cx: &mut Context<Self>) {
        self.editing = None;
        self.edit(cx, |b| {
            b.add_page();
        });
    }

    pub fn rename_page(&mut self, page: u16, name: &str, cx: &mut Context<Self>) {
        self.edit(cx, |b| b.rename_page(page, name));
    }

    /// ページを隣と入れ替える（-1 で左へ、1 で右へ）。
    pub fn shift_page(&mut self, page: u16, by: i32, cx: &mut Context<Self>) {
        self.edit(cx, |b| b.shift_page(page, by));
    }

    /// ページを、そこのパネルごと外す（「元に戻す」で戻せる）。
    pub fn remove_page(&mut self, page: u16, cx: &mut Context<Self>) {
        let Some(b) = &self.board else { return };
        if b.page_count() <= 1 {
            return;
        }
        let (name, n) = (b.page_name(page), b.on_page(page).count());
        if self.editing.and_then(|id| b.panel(id)).is_some_and(|p| p.page == page) {
            self.editing = None;
        }
        let text = if n == 0 {
            format!("「{name}」を削除しました")
        } else {
            format!("「{name}」をパネル {n} 枚ごと削除しました")
        };
        self.remove(text, cx, |b| {
            b.remove_page(page);
        });
    }

    /// パネルをほかのページへ移す（今のページから消えるので、どこへ行ったかを知らせる）。
    pub fn move_panel_to_page(&mut self, id: u64, page: u16, cx: &mut Context<Self>) {
        let Some(b) = &self.board else { return };
        let Some(p) = b.panel(id) else { return };
        if p.page == page {
            return;
        }
        let text = format!("「{}」を「{}」へ移しました", p.title(), b.page_name(page));
        if page != b.page && self.editing == Some(id) {
            self.editing = None;
        }
        self.edit(cx, |b| b.move_to_page(id, page));
        self.say(text, false, cx);
    }

    /// パネルを置く（動かす・大きさを変える）。当たったパネルは下へ押される。
    pub fn place_panel(&mut self, id: u64, at: Rect, cx: &mut Context<Self>) {
        self.touched = Some(id);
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
            let above = self.peers(id);
            let hit = above.iter().filter(|o| **o != r && o.x < r.x + r.w && r.x < o.x + o.w && o.bottom() <= r.y).map(|o| o.y).max();
            Rect { y: hit.unwrap_or(0), ..at }
        } else if dy > 0 {
            let below = self.peers(id);
            let hit =
                below.iter().filter(|o| **o != r && o.x < r.x + r.w && r.x < o.x + o.w && o.y >= r.bottom()).map(|o| o.bottom()).min();
            Rect { y: hit.map_or(at.y, |b| b - r.h).max(at.y), ..at }
        } else {
            at
        };
        self.place_panel(id, at, cx);
    }

    /// 同じページのパネルの置き場所。
    fn peers(&self, id: u64) -> Vec<Rect> {
        let Some(b) = &self.board else { return vec![] };
        let page = b.panel(id).map_or(b.page, |p| p.page);
        b.panels.iter().zip(b.rects()).filter(|(p, _)| p.page == page).map(|(_, r)| r).collect()
    }

    /// パネルを写して、すぐ下に置き、組む欄を開く。
    pub fn duplicate_panel(&mut self, id: u64, cx: &mut Context<Self>) {
        let mut new = None;
        self.edit(cx, |b| new = b.duplicate(id));
        if new.is_some() {
            self.editing = new;
            self.reveal = new;
            self.say("パネルを複製して、すぐ下に置きました".into(), false, cx);
        }
    }

    /// ボードを最初の形（表の形から組んだ物）に戻す。組み合わせはそのまま（つないだ列も使って組む）。
    pub fn reset_board(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &self.data else { return };
        let mut fresh = suggest::auto_board(&d.source, &d.table, &d.stats);
        fresh.links = self.board.as_ref().map(|b| b.links.clone()).unwrap_or_default();
        self.editing = None;
        self.edit(cx, |b| *b = fresh);
        self.say("ボードを最初の形に戻しました".into(), false, cx);
    }

    /// 表を組み合わせる（読んだ表を渡す）。同じ組み合わせは足さない。
    pub fn add_link(&mut self, link: Link, table: Arc<Table>, cx: &mut Context<Self>) {
        let Some(d) = &self.data else { return };
        if self.board.as_ref().is_some_and(|b| b.links.contains(&link)) {
            return self.say("その組み合わせは、もうつないであります".into(), false, cx);
        }
        let mut parts = (*d.parts).clone();
        parts.push(Part { link: link.clone(), table: Ok(table), modified: load::modified(&link.source().path) });
        let words = link.label_from(&d.source.path);
        self.relink(parts, cx, move |s, d, cx| {
            let added = d.groups.iter().find(|g| g.link == Some(d.parts.len() - 1)).map_or(0, |g| g.columns.len());
            let more = d.link_notes.last().cloned().flatten();
            let mut text = if added > 0 {
                format!("{words}（{added} 列を足しました）")
            } else {
                format!("{words}（{} 行になりました）", gb_core::fmt::grouped(d.table.rows as f64, 0))
            };
            if let Some(m) = more {
                text = format!("{text}。{m}");
            }
            s.say(text, false, cx);
        });
        self.edit(cx, |b| b.links.push(link));
    }

    /// 組み合わせを外す（i: links の番号）。
    pub fn remove_link(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(d) = &self.data else { return };
        if i >= d.parts.len() {
            return;
        }
        let mut parts = (*d.parts).clone();
        let gone = parts.remove(i);
        let words = gone.link.name_from(&d.source.path);
        self.relink(parts, cx, move |s, _, cx| s.say(format!("{words} のつなぎを外しました"), false, cx));
        self.edit(cx, |b| {
            if i < b.links.len() {
                b.links.remove(i);
            }
        });
    }

    /// 組み合わせを変えて、表を作り直す（裏の糸）。できたら数え直し、then を呼ぶ。
    fn relink(&mut self, parts: Vec<Part>, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, &Data, &mut Context<Self>) + 'static) {
        let Some(d) = &self.data else { return };
        self.load_gen += 1;
        let token = self.load_gen;
        self.busy = Some("表を組み合わせています".into());
        let base = d.base.clone();
        let task = cx.background_spawn(async move {
            let built = build(&base, &parts);
            (parts, built)
        });
        cx.spawn(async move |this, cx| {
            let (parts, built) = task.await;
            let _ = this.update(cx, |s, cx| {
                if s.load_gen != token {
                    return;
                }
                s.busy = None;
                let Some(d) = s.data.as_mut() else { return };
                d.parts = Arc::new(parts);
                d.table = Arc::new(built.table);
                d.groups = Arc::new(built.groups);
                d.link_notes = Arc::new(built.notes);
                d.stats = Arc::new(built.stats);
                let d = d.clone();
                then(s, &d, cx);
                s.recompute(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_editing(&mut self, id: Option<u64>, cx: &mut Context<Self>) {
        self.editing = id;
        // 組むパネルが画面の外なら、そこまで送る（組む欄だけ開いて、どのパネルか見えないのを防ぐ）
        if id.is_some() {
            self.reveal = id;
        }
        cx.notify();
    }

    /// 知らせを出す。
    pub fn say(&mut self, text: String, bad: bool, cx: &mut Context<Self>) {
        self.post(Note { text, bad, warn: false, act: None, at: Instant::now() }, cx);
    }

    /// 気にかけてほしい知らせ（失敗ではない）。
    pub fn warn(&mut self, text: String, cx: &mut Context<Self>) {
        self.post(Note { text, bad: false, warn: true, act: None, at: Instant::now() }, cx);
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
        // 同じ表で前に数えた答えがあれば、変わったパネルだけ数える
        let memo = self.memo.as_ref().filter(|(mt, _)| Arc::ptr_eq(mt, &t)).map(|(_, m)| m.clone()).unwrap_or_default();
        let task = cx.background_spawn(async move {
            let (out, memo) = eval::eval_with(&t, &b, &memo);
            (out, t, memo)
        });
        cx.spawn(async move |this, cx| {
            let (out, t, memo) = task.await;
            let _ = this.update(cx, |s, cx| {
                if s.eval_gen == token {
                    s.memo = Some((t, Arc::new(memo)));
                    s.out = Some(Arc::new(out));
                    s.computing = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
