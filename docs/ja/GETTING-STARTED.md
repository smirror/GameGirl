# セットアップと最初の実行

[日本語ガイド](README.md) · [English](../GETTING-STARTED.md)

## Rust だけで試す

[Rust と Cargo](https://www.rust-lang.org/tools/install) の stable 版を使います。すでにリポジトリがある場合は、そのルートで `cargo` の行から実行してください。

```sh
git clone https://github.com/smirror/GameGirl.git
cd GameGirl
cargo run -- roms/hello-world/hello-world.gb
```

`Loaded ROM: 32768 bytes` と `Header:` が表示されれば読み込み成功です。このコマンドではウィンドウは開きません。ビルド済みの ROM を同梱しているため、アセンブラは不要です。

## ウィンドウを開く

`window` 機能には SDL2 の開発用ファイルが必要です。macOS は Homebrew の `sdl2` と `pkg-config`、Debian / Ubuntu は `libsdl2-dev` を用意します。

```sh
cargo run --release --features window -- --window roms/hello-world/hello-world.gb
```

[表示例](../images/hello-world.png)と同じ画面が出たら Esc で終了します。ROM パスの後に `180` を付けると約 3 秒で自動終了します。一覧から選ぶには [操作ガイド](PLAY.md)へ進んでください。

## 起動できないとき

| 症状 | 確認すること |
| --- | --- |
| `Window support is disabled` | Cargo の `--features window` は区切りの `--` **より前**、GameGirl の `--window` / `--gui` は後に指定します。 |
| SDL2 のリンクに失敗 | SDL2 の開発用ファイルがあるか、macOS では `pkg-config --modversion sdl2` が成功するか確認します。 |
| `could not read ROM` / `ROM is too short` | 作業ディレクトリとパス、読み取り権限、ファイルが壊れていないかを確認します。圧縮ファイルを直接開くことはできません。 |
| `unsupported cartridge type` | [対応するヘッダーとカートリッジ](CONFIGURATION.md#対応する-rom)を確認します。 |
| `State error` | 端末で原因を確認し、[既存の保存ファイルを保全](CONFIGURATION.md#保存ファイル)してください。 |
