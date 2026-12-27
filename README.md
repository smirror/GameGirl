# GameGirl

Rust で作る初代 Game Boy（DMG）エミュレータです。現在の CLI は ROM をバイナリで読み、ヘッダーを表示してカートリッジの対応状況を確認します。まだゲームは実行しません。

## 試す

Rust と Cargo を用意し、リポジトリのルートで実行します。

```sh
cargo run -- roms/hello-world/hello-world.gb
cargo test
```

## 開発資料

- [開発ロードマップ](.planning/ROADMAP.md) — 何を作り、どの ROM で動作を確認するか
- [日本語ドキュメント](docs/ja/README.md) — セットアップ、現在の構成、テスト方法
- [Game Boy 仕様まとめ](docs/gameboy_architecture_summary.md) — CPU、メモリ、割り込み、タイマー、PPU
- [実装の進め方と参考資料](docs/hot_to_proceed.md) — 仕様書、参考実装、テスト ROM の調べ方、開発記事
- [同梱 ROM](roms/) — Hello World、blargg、mooneye
