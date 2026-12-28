<!-- generated-by: gsd-doc-writer -->
# テスト

GameGirl は Cargo 標準のテストで、ROM-only、Bus、CPU の命令と時間、シリアル、CLI を検証します。

## テストフレームワークとセットアップ

- テストフレームワークは Cargo 標準の Rust test harness です。
- 単体テストは `src/` 内の各実装ファイルにあります。
- 統合テストは `tests/cli.rs` と `tests/serial_rom.rs` にあります。
- `Cargo.toml` に third-party test framework は設定されていません。
- global setup file は不要です。

## テスト実行

すべて実行:

```bash
cargo test
```

cartridge に絞って実行:

```bash
cargo test cartridge
```

Bus に絞って実行:

```bash
cargo test bus
```

CLI integration test だけ実行:

```bash
cargo test --test cli
```

format と lint:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
```

## どこまで動作を確認したか

```sh
cargo run -- --test-rom roms/serial/pass.gb 6000
cargo test --test serial_rom
```

- [自作 ROM](../../roms/serial/pass.gb) は [生成元](../../src/rom_test.rs)と全バイトを照合します。Boot ROM 後から実行するためのデータで、実機起動用のロゴは含めません。`SC.7` をポーリングし、未接続でも送信線から `PASS\n` を復元します。上限は命令境界で判定し、上限をまたいで完了した場合は時間切れです。
- [Hello World](../../roms/hello-world/hello-world.asm#L14-L18) は最初の LY 読取までを回帰テストにしています。PPU がないため VBlank 待ちを抜けず、描画は検証できません。
- Phase 2 の独立照合では [SingleStepTests/sm83 v1](https://github.com/SingleStepTests/sm83/tree/f9c30210245dd691661db39f5ace022c465ecc2f/v1) を使用しました。実際の `src/cpu.rs` をテスト用の 64 KiB 平坦メモリに接続し、実装済み 86 opcode 各 1,000 ケースで PC、SP、AF、BC、DE、HL、指定メモリと M-cycle ごとの読取・書込・待機を比較し、一致しました。これは別のエミュレータ由来のデータとの一回の照合です。通常の `cargo test` に外部データは必要ありません。IME / IE、実機の周辺回路やゲーム互換性の証明ではありません。

## 新しいテストを書くとき

- pure module のテストは同じ source file の `#[cfg(test)] mod tests` に置きます。
- binary としての振る舞いは `tests/` 配下の integration test に置きます。
- `rejects_rom_shorter_than_header` や `reports_missing_rom_file` のように、何を確認しているか分かる snake_case 名にします。
- 可能な限り fixture は小さく保ちます。`tests/cli.rs` は巨大な外部 fixture ではなく、テスト内で temporary ROM bytes を作ります。
- `roms/` 配下の ROM suite は、対象の emulator 機能が実装済みで、結果が意味を持つ段階で使います。

現在の例:

| 領域 | ファイル | カバー範囲 |
|------|----------|------------|
| Cartridge validation と metadata | `src/cartridge.rs` | ヘッダー長、タイトル解析、ROM/RAM size code、未対応 type code、ROM-only read/write。 |
| Bus routing | `src/bus.rs` | ROM delegation、WRAM/Echo RAM mirror、OAM、I/O、HRAM、IE、未使用領域、未マップ領域。 |
| CLI behavior | `tests/cli.rs` | valid ROM load、`.GBC` 拡張子、引数なし、不正拡張子、missing file、短すぎる ROM、未対応 cartridge type でも header を表示すること。 |

## Coverage 要件

coverage threshold は設定されていません。`tarpaulin`、`llvm-cov`、`grcov`、coverage 設定ファイルもありません。

## CI 連携

| Workflow | Trigger | テスト関連の挙動 |
|----------|---------|------------------|
| `.github/workflows/rust.yml` | `main` への push / pull request で `src/` 配下の Rust source が変わったとき | `cargo fmt --all`、`cargo clippy`、`cargo test --verbose` を実行します。 |
| `.github/workflows/rust-clippy.yml` | push、pull request、月次 schedule | stable Rust toolchain と clippy を入れ、SARIF 結果を upload します。 |
| `.github/workflows/dependency-review.yml` | `main` への pull request | `actions/dependency-review-action@v4` を実行します。 |

`--test-rom` は先頭 5 バイトを判定する専用モードです。blargg の文章出力や mooneye のレジスタ通知は別の判定方法を必要とします。
