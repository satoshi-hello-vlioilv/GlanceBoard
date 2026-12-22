//! 画面で使う物（線の印・アイコン）。部品集の印（gpui-kit-assets）に、この画面だけで使う印を足す。
//!
//! 印は Lucide（ISC。assets/icons/LICENSE-LUCIDE）の線の印から、使う物だけを写して埋め込む（全部は埋め込まない）。
//! 字の記号（✎・⧉ など）は字体によって形・太さが違い、無い字体では四角になるので、操作の印はこの線の印にそろえる。

use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

/// この画面の印（名前 → SVG）。`widgets::icon` で使う。
const ICONS: &[(&str, &[u8])] = &[
    ("gb/arrow-up-down.svg", include_bytes!("../assets/icons/arrow-up-down.svg")),
    ("gb/calendar.svg", include_bytes!("../assets/icons/calendar.svg")),
    ("gb/chart-bar.svg", include_bytes!("../assets/icons/chart-bar.svg")),
    ("gb/chart-column.svg", include_bytes!("../assets/icons/chart-column.svg")),
    ("gb/chart-gantt.svg", include_bytes!("../assets/icons/chart-gantt.svg")),
    ("gb/chart-histogram.svg", include_bytes!("../assets/icons/chart-histogram.svg")),
    ("gb/chart-line.svg", include_bytes!("../assets/icons/chart-line.svg")),
    ("gb/chart-no-axes-combined.svg", include_bytes!("../assets/icons/chart-no-axes-combined.svg")),
    ("gb/chart-scatter.svg", include_bytes!("../assets/icons/chart-scatter.svg")),
    ("gb/check.svg", include_bytes!("../assets/icons/check.svg")),
    ("gb/chevron-down.svg", include_bytes!("../assets/icons/chevron-down.svg")),
    ("gb/chevron-left.svg", include_bytes!("../assets/icons/chevron-left.svg")),
    ("gb/chevron-right.svg", include_bytes!("../assets/icons/chevron-right.svg")),
    ("gb/chevrons-right.svg", include_bytes!("../assets/icons/chevrons-right.svg")),
    ("gb/circle-alert.svg", include_bytes!("../assets/icons/circle-alert.svg")),
    ("gb/copy.svg", include_bytes!("../assets/icons/copy.svg")),
    ("gb/folder-open.svg", include_bytes!("../assets/icons/folder-open.svg")),
    ("gb/funnel.svg", include_bytes!("../assets/icons/funnel.svg")),
    ("gb/grid-3x3.svg", include_bytes!("../assets/icons/grid-3x3.svg")),
    ("gb/grip-vertical.svg", include_bytes!("../assets/icons/grip-vertical.svg")),
    ("gb/hash.svg", include_bytes!("../assets/icons/hash.svg")),
    ("gb/link.svg", include_bytes!("../assets/icons/link.svg")),
    ("gb/list-filter.svg", include_bytes!("../assets/icons/list-filter.svg")),
    ("gb/panel-left-close.svg", include_bytes!("../assets/icons/panel-left-close.svg")),
    ("gb/panel-left-open.svg", include_bytes!("../assets/icons/panel-left-open.svg")),
    ("gb/plus.svg", include_bytes!("../assets/icons/plus.svg")),
    ("gb/redo-2.svg", include_bytes!("../assets/icons/redo-2.svg")),
    ("gb/refresh-cw.svg", include_bytes!("../assets/icons/refresh-cw.svg")),
    ("gb/rows-3.svg", include_bytes!("../assets/icons/rows-3.svg")),
    ("gb/scaling.svg", include_bytes!("../assets/icons/scaling.svg")),
    ("gb/square-pen.svg", include_bytes!("../assets/icons/square-pen.svg")),
    ("gb/table.svg", include_bytes!("../assets/icons/table.svg")),
    ("gb/undo-2.svg", include_bytes!("../assets/icons/undo-2.svg")),
    ("gb/x.svg", include_bytes!("../assets/icons/x.svg")),
];

/// 画面の物の置き場（この画面の印 → 部品集の印の順に探す）。
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match ICONS.iter().find(|(p, _)| *p == path) {
            Some((_, bytes)) => Ok(Some(Cow::Borrowed(bytes))),
            None => gpui_kit_assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut v: Vec<SharedString> = ICONS.iter().filter(|(p, _)| p.starts_with(path)).map(|(p, _)| (*p).into()).collect();
        v.extend(gpui_kit_assets::Assets.list(path)?);
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// どの印も読め、SVG で、字の色で塗れる（stroke が currentColor）。
    #[test]
    fn every_icon_loads_and_takes_the_text_colour() {
        for (p, _) in ICONS {
            let b = Assets.load(p).unwrap().unwrap();
            let s = std::str::from_utf8(&b).unwrap();
            assert!(s.contains("<svg") && s.contains("currentColor"), "{p}");
        }
        assert!(Assets.load("icons/check.svg").unwrap().is_some(), "部品集の印も読める");
    }
}
