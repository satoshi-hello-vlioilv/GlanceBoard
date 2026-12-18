# GlanceBoard の決まり

- 持ち主への報告は日本語で、短く。
- 変更を main に入れるたびに版を上げる（`Cargo.toml` の `[workspace.package]`、上げ方は `CHANGELOG.md` の頭書き）。`CHANGELOG.md` のいちばん上にその版の段を足す（ないと `tests/version.rs` が落ちる）。
- Rust は最新の安定版（版の決め方は `rust-toolchain.toml` の頭書き）。
- 送る前に必ず: `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`。画面を変えたら `cargo run -p glanceboard --example shoot -- shots` で撮って見る。
- リポジトリは公開。会社の実データ・社内の設備名やライン名・LotScope 固有の社内情報は入れない。見本データは作り物（`crates/core/src/sample.rs`）。
- 画面から状態を変えるのは `AppState` の入口だけ（`crates/app/src/state.rs`）。
- 色を足したら `theme::tests` に字と地の組を足す（4.5:1 以上）。
- 設計の狙いは `docs/DESIGN.md`。画面を変えたら合わせて直す。
