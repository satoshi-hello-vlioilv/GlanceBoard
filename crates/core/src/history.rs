//! ボードの変更の歴史（元に戻す・やり直す）。
//!
//! - 変更ごとに「変える前のボード」と「何をしたか」の言葉を積む。戻すと、その言葉で「何を戻したか」を知らせられる。
//! - 見るページを替えただけは変更に数えない（見方であって組み方ではない）。
//! - 同じ事を続けて少しの間に繰り返したとき（矢印で 1 升ずつ動かす・見出しを 1 字ずつ打つ）は、1 つの変更にまとめる。
//! - 戻した後に別の事をしたら、やり直しの分は捨てる（ふつうの元に戻すと同じ）。

use crate::board::{Board, Panel};
use std::time::{Duration, Instant};

/// まとめる間（これより間が空いたら、別の変更として積む）。
pub const MERGE_WITHIN: Duration = Duration::from_millis(1200);
/// 覚えておく変更の数。
pub const KEEP: usize = 100;

#[derive(Clone, Debug)]
struct Step {
    /// 変える前（やり直しの側では、戻す前）
    board: Board,
    /// 何をしたか（「「設備ごとの件数」を削除」）
    words: String,
    /// まとめてよい変更かを見分ける印（した事の種類とパネルの番号。見出しを打つ間に言葉が変わってもまとまる）
    kind: String,
}

#[derive(Clone, Debug, Default)]
pub struct History {
    back: Vec<Step>,
    fwd: Vec<Step>,
    /// 最後に積んだ時（まとめるかを決める）
    last: Option<Instant>,
}

impl History {
    /// 変更を積む（変える前と後）。見るページだけの違いなら積まず、false を返す。
    pub fn record(&mut self, before: &Board, after: &Board, at: Instant) -> bool {
        let Some((words, kind)) = change(before, after) else { return false };
        let merge = self.fwd.is_empty()
            && self.back.last().is_some_and(|s| s.kind == kind)
            && self.last.is_some_and(|l| at.saturating_duration_since(l) < MERGE_WITHIN);
        if let (true, Some(s)) = (merge, self.back.last_mut()) {
            // まとめる: 変える前はいちばん初めのまま、言葉は今の物に
            s.words = words;
        } else {
            self.back.push(Step { board: before.clone(), words, kind });
            if self.back.len() > KEEP {
                self.back.remove(0);
            }
        }
        self.fwd.clear();
        self.last = Some(at);
        true
    }

    /// 少し前（まとめる間の 2 倍まで）に変更を積んだか。人の操作に続いて起きた事か、開いた・窓を変えただけで起きた事かを見分ける。
    pub fn recent(&self, at: Instant) -> bool {
        self.last.is_some_and(|l| at.saturating_duration_since(l) < MERGE_WITHIN * 2)
    }

    /// 1 つ前へ戻す。戻した先のボードと、何を戻したかを返す。now は今のボード（やり直しのために取っておく）。
    pub fn undo(&mut self, now: &Board) -> Option<(Board, String)> {
        let s = self.back.pop()?;
        self.fwd.push(Step { board: now.clone(), words: s.words.clone(), kind: s.kind });
        self.last = None;
        Some((s.board, s.words))
    }

    /// 戻した物をやり直す。
    pub fn redo(&mut self, now: &Board) -> Option<(Board, String)> {
        let s = self.fwd.pop()?;
        self.back.push(Step { board: now.clone(), words: s.words.clone(), kind: s.kind });
        self.last = None;
        Some((s.board, s.words))
    }

    /// 戻すと何が戻るか（無ければ None）。
    pub fn next_undo(&self) -> Option<&str> {
        self.back.last().map(|s| s.words.as_str())
    }

    /// やり直すと何が起きるか。
    pub fn next_redo(&self) -> Option<&str> {
        self.fwd.last().map(|s| s.words.as_str())
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// 2 つのボードの違いを、した事の言葉にする（見るページだけの違いなら None）。
/// いちばん大きな違いを 1 つ言う（外す・作る > ページ > つなぐ > 期間・絞り込み > パネルの組み方 > 並び）。
pub fn describe(before: &Board, after: &Board) -> Option<String> {
    change(before, after).map(|(w, _)| w)
}

/// した事の言葉と、まとめてよいかを見分ける印。
fn change(before: &Board, after: &Board) -> Option<(String, String)> {
    let said = |w: String| Some((w.clone(), w));
    let on = |w: String, kind: &str, id: u64| Some((w, format!("{kind}:{id}")));
    let same_but_page = Board { page: after.page, ..before.clone() };
    if same_but_page == *after {
        return None;
    }
    let title = |p: &Panel| p.title();
    let gone: Vec<&Panel> = before.panels.iter().filter(|p| after.panel(p.id).is_none()).collect();
    let new: Vec<&Panel> = after.panels.iter().filter(|p| before.panel(p.id).is_none()).collect();
    if before.page_count() != after.page_count() {
        return said(if after.page_count() > before.page_count() {
            "ページを足す".into()
        } else {
            let lost = (0..before.page_count()).find(|&i| !after.pages.contains(&before.page_name(i)) || i >= after.page_count());
            lost.map_or("ページを削除".into(), |i| format!("ページ「{}」を削除", before.page_name(i)))
        });
    }
    match (gone.len(), new.len()) {
        (0, 0) => {}
        (1, 0) => return said(format!("「{}」を削除", title(gone[0]))),
        (n, 0) => return said(format!("パネル {n} 枚を削除")),
        (0, 1) => return said(format!("「{}」を作る", title(new[0]))),
        (0, n) => return said(format!("パネル {n} 枚を作る")),
        _ => return said("ボードを組み直す".into()),
    }
    if before.pages != after.pages {
        let renamed = before.pages.len() == after.pages.len() && {
            let (mut a, mut b) = (before.pages.clone(), after.pages.clone());
            a.sort();
            b.sort();
            a != b
        };
        return said(if renamed { "ページの名前を変える".into() } else { "ページを並べ替える".into() });
    }
    if before.links != after.links {
        return said(if after.links.len() > before.links.len() { "表をつなぐ".into() } else { "表のつなぎを外す".into() });
    }
    if before.scroll != after.scroll {
        return said(if after.scroll { "ボードを下へ積む".into() } else { "ボードを 1 画面に収める".into() });
    }
    if before.time_column != after.time_column {
        return said(format!("期間の列を「{}」にする", after.time_column.clone().unwrap_or_default()));
    }
    if before.period != after.period {
        return said(format!("期間を「{}」にする", after.period.label()));
    }
    if before.slicers != after.slicers {
        return said(match after.slicers.len().cmp(&before.slicers.len()) {
            std::cmp::Ordering::Greater => "絞り込みを足す".into(),
            std::cmp::Ordering::Less if after.slicers.is_empty() => "絞り込みを全部外す".into(),
            std::cmp::Ordering::Less => "絞り込みを外す".into(),
            std::cmp::Ordering::Equal => "絞り込みを変える".into(),
        });
    }
    // パネルの組み方（並び・大きさ・ページ以外）が変わった物
    let pairs: Vec<(&Panel, &Panel)> = before.panels.iter().filter_map(|p| Some((p, after.panel(p.id)?))).collect();
    let shape = |p: &Panel| Panel { at: None, size: p.view.default_size(), page: 0, ..p.clone() };
    let recomposed: Vec<&(&Panel, &Panel)> = pairs.iter().filter(|(a, b)| shape(a) != shape(b)).collect();
    match recomposed.as_slice() {
        [] => {}
        [(a, b)] if Panel { title: a.title.clone(), ..shape(b) } == shape(a) => {
            return on(format!("見出しを「{}」にする", title(b)), "title", a.id);
        }
        [(_, b)] => return on(format!("「{}」を組み直す", title(b)), "compose", b.id),
        _ => return said("パネルを組み直す".into()),
    }
    if let Some((_, b)) = pairs.iter().find(|(a, b)| a.page != b.page) {
        return on(format!("「{}」を別のページへ移す", title(b)), "page", b.id);
    }
    let resized: Vec<&(&Panel, &Panel)> =
        pairs.iter().filter(|(a, b)| a.at.map(|r| (r.w, r.h)) != b.at.map(|r| (r.w, r.h)) || a.size != b.size).collect();
    // 広げると横の物が縮むことがある（layout::arrange）。そのときは広がった物が、人が変えた物
    let grew: Vec<&(&Panel, &Panel)> =
        resized.iter().copied().filter(|(a, b)| matches!((a.at, b.at), (Some(x), Some(y)) if y.w > x.w || y.h > x.h)).collect();
    let one = match (resized.as_slice(), grew.as_slice()) {
        ([p], _) | (_, [p]) => Some(p.1),
        _ => None,
    };
    // 並び・大きさの変更は、続けて少しずつしたら 1 つにまとめる（矢印で動かす・広げる。押された物が伸びて空きを埋めると、
    // どの物の大きさが変わったかは 1 押しごとに違うので、まとめの印はパネルを問わない）
    let layout = |w: String| Some((w, "layout".to_string()));
    if let Some(b) = one {
        return layout(format!("「{}」の大きさを変える", title(b)));
    }
    if before.name != after.name {
        return said("ボードの名前を変える".into());
    }
    layout("パネルの並びを変える".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{Period, SourceRef};
    use crate::layout::Rect;

    fn board() -> Board {
        let t = crate::sample::table(500, crate::time::parse("2026-10-02 12:00").unwrap());
        let mut b =
            crate::suggest::auto_board(&SourceRef { path: "見本.sqlite3".into(), table: t.name.clone() }, &t, &crate::profile::profile(&t));
        b.settle();
        b
    }

    #[test]
    fn undo_and_redo_walk_back_and_forth_with_words() {
        let t0 = Instant::now();
        let mut h = History::default();
        let a = board();
        let mut b = a.clone();
        let gone = b.panels[1].title();
        let id = b.panels[1].id;
        b.panels.retain(|p| p.id != id);
        b.settle();
        h.record(&a, &b, t0);
        let mut c = b.clone();
        c.period = Period::Last { days: 7 };
        h.record(&b, &c, t0 + Duration::from_secs(5));
        assert_eq!(h.next_undo(), Some(format!("期間を「{}」にする", c.period.label()).as_str()));
        let (back, words) = h.undo(&c).unwrap();
        assert_eq!(back, b);
        assert!(words.starts_with("期間を"));
        let (back, words) = h.undo(&back).unwrap();
        assert_eq!(back, a);
        assert_eq!(words, format!("「{gone}」を削除"));
        assert!(h.undo(&back).is_none());
        // やり直すと、戻した順の逆で進む
        let (fwd, _) = h.redo(&back).unwrap();
        assert_eq!(fwd, b);
        let (fwd, _) = h.redo(&fwd).unwrap();
        assert_eq!(fwd, c);
        assert!(h.next_redo().is_none());
    }

    #[test]
    fn a_new_change_after_undo_drops_the_redo() {
        let t0 = Instant::now();
        let mut h = History::default();
        let a = board();
        let mut b = a.clone();
        b.period = Period::Last { days: 7 };
        h.record(&a, &b, t0);
        let (back, _) = h.undo(&b).unwrap();
        let mut c = back.clone();
        c.period = Period::All;
        h.record(&back, &c, t0 + Duration::from_secs(9));
        assert!(h.next_redo().is_none());
        assert_eq!(h.undo(&c).unwrap().0, a);
    }

    #[test]
    fn repeated_small_steps_become_one_and_page_turns_are_not_changes() {
        let t0 = Instant::now();
        let mut h = History::default();
        let a = board();
        // 見るページだけ替えても積まない
        let mut p = a.clone();
        p.add_page();
        let mut turned = p.clone();
        turned.page = 0;
        assert!(describe(&p, &turned).is_none());
        // 矢印で 3 升動かす（少しの間に 3 回）→ 1 つの変更（右に空きのある、いちばん細いパネル）
        let id = a.panels.iter().min_by_key(|p| p.at.unwrap().w).unwrap().id;
        let mut now = a.clone();
        for i in 1..=3 {
            let mut next = now.clone();
            let r = next.panel(id).unwrap().at.unwrap();
            next.place(id, Rect { x: (r.x + 1).min(crate::layout::COLS - r.w), ..r });
            assert_ne!(describe(&now, &next), None, "動いた");
            h.record(&now, &next, t0 + Duration::from_millis(300 * i));
            now = next;
        }
        assert_eq!(h.back.len(), 1);
        assert_eq!(h.undo(&now).unwrap().0, a);
        // 間が空いたら別の変更
        let mut h = History::default();
        let mut b = a.clone();
        b.panels[0].top = 3;
        h.record(&a, &b, t0);
        let mut c = b.clone();
        c.panels[0].top = 4;
        h.record(&b, &c, t0 + MERGE_WITHIN * 2);
        assert_eq!(h.back.len(), 2);
    }

    #[test]
    fn the_words_say_what_changed() {
        let a = board();
        let mut b = a.clone();
        b.panels[0].title = "見出し".into();
        assert_eq!(describe(&a, &b).unwrap(), "見出しを「見出し」にする");
        let mut b = a.clone();
        b.panels[0].top = 3;
        assert_eq!(describe(&a, &b).unwrap(), format!("「{}」を組み直す", b.panels[0].title()));
        let mut b = a.clone();
        let r = b.panels[0].at.unwrap();
        b.place(b.panels[0].id, Rect { w: r.w + 2, ..r });
        assert_eq!(describe(&a, &b).unwrap(), format!("「{}」の大きさを変える", b.panels[0].title()));
        let mut b = a.clone();
        b.add_page();
        assert_eq!(describe(&a, &b).unwrap(), "ページを足す");
        let mut b = a.clone();
        b.toggle_value("設備", "SL2");
        assert_eq!(describe(&a, &b).unwrap(), "絞り込みを足す");
    }

    #[test]
    fn only_so_many_steps_are_kept() {
        let t0 = Instant::now();
        let mut h = History::default();
        let mut now = board();
        for i in 0..(KEEP + 20) {
            let mut next = now.clone();
            next.panels[0].top = i + 1;
            h.record(&now, &next, t0 + MERGE_WITHIN * (i as u32 + 1) * 2);
            now = next;
        }
        assert_eq!(h.back.len(), KEEP);
    }
}
