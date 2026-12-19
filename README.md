# GlanceBoard

**ひと目で分かるダッシュボード。** Parquet と SQLite3 のファイルを開くだけで、表の形からダッシュボードを自動で組み、期間と横棒で絞り込み、パネルを組み直せるデスクトップアプリです。Rust だけで書き、画面はすべて [GPUI](https://www.gpui.rs/) で描いています。

![ボード](docs/images/board.png)

## できること

- `.parquet`・`.sqlite`・`.sqlite3`・`.db` を開く（窓へ落とす / ファイルを選ぶ / Ctrl+O）。表がいくつあっても切り替えられる。
- 「＋ つなぐ」で、ほかの表やファイルを組み合わせる。横につなぐ（同じ値の行の列を足す。つなぐ列は自動で当て、2 列以上でも合わせられる）か、縦につなぐ（行を足す）。
- ページ（タブ）でボードを分ける。パネルは札へ引いて移せる。期間と絞り込みは全ページに効く。
- 列の型と中身を調べ、数字の段・推移・項目の比べ・明細のボードを自動で組む。
- 横棒・推移を、もう 1 つの項目で色分けする（積み上げ・項目ごとの線。同じ値はどのパネルでも同じ色）。「設備 × 合金」のようなクロス集計の表も作れる。
- 散布図で 2 つの数の関係を見る（直線と相関を言葉で）。スライサーで値を押してボード全体を絞る。
- ガントチャートで、開始〜終了の棒を設備などの行ごとに並べる（目盛りは時刻・日・週・半月・月・四半期・半期・年）。細かい目盛りでは左右へ送って見る（前へ・次へ・全期間の帯・横のホイール）。
- 複合グラフで、積み上げの棒に率・累計・累積比率の線を重ねる（単位の違う線は右の目盛り。パレート図も）。
- 左の列を引いて、升の空いた所へ落とすとパネルができ、パネルへ落とすと「項目」「色分け」「数える値」「行 × 列の表」「開始・終了」などに入る。絞り込みの帯へ落とすと、その列で絞れる。
- 期間（最新の日〜全期間）、横棒を押した値、「＋ 絞る」（どの列でも、値か範囲で）で、ボード全体を絞り込む。前の期間との差も出す。
- ボードは 1 画面に収める（基本）か、下へ積むかを選べる。パネルは見出しを引いて動かし、右下の角を引いて大きさを変える（矢印キーでも）。見せ方・数え方・分け方は右の欄で組み直す。形は自動で覚え、次に開くと同じ形で出る。
- 組み直したパネルだけを数え直し、パネルは同時に数える（100 万行でボード全体 0.06 秒、パネル 1 つは 1ms 未満）。
- どの変更も Ctrl+Z で元に戻し、Ctrl+Y でやり直せる（何を戻したかを知らせる）。
- ファイルが書き換わると自動で読み直す。
- 「見本で試す」で、作り物のデータ（6,000 行）をすぐ見られる。

設計の狙い（名前・アイコン・起動画面・画面の並び・色・字）は [docs/DESIGN.md](docs/DESIGN.md) にあります。

## 使う

Windows は、[Releases](https://github.com/satoshi-hello-vlioilv/GlanceBoard/releases) の `GlanceBoard-v（版）-windows-x64.exe` を落としてそのまま起こします（インストールは要りません）。署名していないので、初めは「Windows によって PC が保護されました」と出ることがあります。そのときは「詳細情報」→「実行」。Release は、Actions の「Release」→「Run workflow」（main）で出します。その時点の main から exe を作って起動を確かめ、Release を作って exe と .sha256 を添えます（版は Cargo.toml の版で、[CHANGELOG.md](CHANGELOG.md) のその版の段が Release の説明になります）。何が変わったかは [CHANGELOG.md](CHANGELOG.md) にあります。

自分で作るとき:

```
cargo build --release -p glanceboard
```

Linux では GPUI のために `libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libxcb-xkb-dev libvulkan-dev libfontconfig1-dev libfreetype-dev` などが要ります（`.github/workflows/ci.yml` を見てください）。

## 確かめる

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p glanceboard --example shoot -- shots   # 画面を撮る（場面 × 3 つの大きさ）
```

## 中の作り

| フォルダ | 中身 |
|---|---|
| `crates/core` | 読み込み・列の調べ・絞り込みと集計・ボードの形・自動の組み・覚え・見本データ |
| `crates/app` | 画面（GPUI）・起動画面・アイコン（build.rs で描く）・撮影の道具 |

## ライセンス

MIT
