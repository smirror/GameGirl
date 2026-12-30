# 開発手順と CI

[日本語ガイド](README.md) · [セットアップ](GETTING-STARTED.md) · [English](../DEVELOPMENT.md)

## 変更前後の確認

[Rust の Cargo プロジェクト](../../Cargo.toml)です。既定のビルドは標準ライブラリのみで動作します。まず `cargo test --test cli` や `cargo test --lib bus::` など、[変更箇所に対応するテスト](TESTING.md)で期待値を確認します。

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

[SDL2 を用意](GETTING-STARTED.md#ウィンドウを開く)して、表示・入力を含む構成も確認します。

```sh
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-features
```

最適化の影響を見る場合は各 `cargo test` に `--release` を付けます。整形を適用する場合は `cargo fmt --all` を使います。

## 実装の境界

- 引数とエラー表示は [CLI](../../src/main.rs)、実時間の調整とホスト機器は [SDL2 側](../../src/window.rs)、本体の規則は[コア](../../src/lib.rs)に置きます。
- [共通時計](ARCHITECTURE.md#命令と時間)は CPU アクセスと待機で進めます。機器や描画側で同じ時間を二度加算しません。
- 純粋な処理は実装の近くで単体試験し、機器の連携・ROM・CLI は [統合テスト](../../tests/)で確認します。不具合修正では、まず失敗を再現できる小さな例を用意します。

## ドキュメント

ガイドは英語を基本とし、`docs/` に英語版、`docs/ja/` に同名の日本語版を置きます。各ページからもう一方の言語版へリンクし、新規ガイドは[英語](../README.md)と[日本語](README.md)の両方の目次に追加します。コマンド、注意事項、検証範囲は両言語で揃えてください。

## CI

| ワークフロー | 実行条件と内容 |
| --- | --- |
| [Rust](../../.github/workflows/rust.yml) | `main` への push と PR。stable で整形、全機能の Clippy・テスト、既定ビルドによる同梱 ROM の読み込みを確認。最後の確認はゲームの実行試験ではありません。 |
| [CodeQL](../../.github/workflows/codeql-analysis.yml) | `main` への push、PR、週次。Rust と GitHub Actions を解析。 |
| [Dependency Review](../../.github/workflows/dependency-review.yml) | PR の依存関係の差分を確認。 |

[変更提案と不具合報告](CONTRIBUTING.md)
