# ゲームボーイ実装の進め方

[日本語ガイド](README.md) · [English](../hot_to_proceed.md)

実装順と完了条件は[開発ロードマップ](../../.planning/ROADMAP.md)で管理します。ここでは仕様の調べ方と、テスト ROM が動かないときの確認方法をまとめます。

## 1. 先に読む資料

調査結果は [gameboy_architecture_summary.md](./gameboy_architecture_summary.md) にまとめた。

### 1.1. 仕様と命令セット
- [Pandocs](https://gbdev.io/pandocs/)
  - まず最初に読む基礎資料。メモリマップ、レジスタ、PPU、タイマ、割り込みの全体像を掴む。
- [Gameboy CPU (LR35902) instruction set](http://www.pastraiser.com/cpu/gameboy/gameboy_opcodes.html)
  - 命令デコーダを作るときの一覧表として便利。ただし一部のクロック数は誤りがあるので、他資料で確認する。
- [Game Boy CPU Manual](http://marc.rawer.de/Gameboy/Docs/GBCPUman.pdf)
  - 各命令の動作やフラグ更新条件を調べる。DAA など説明が足りない命令は、他の資料と実機テストの結果も照合する。
- [Game Boy Programming Manual](https://web.archive.org/web/20150513170240/http://www.chrisantonellis.com:80/files/gameboy/gb-programming-manual.pdf)
  - 公式寄りの資料として、レジスタや周辺機能の挙動確認に役立つ。
- [Game Boy: Complete Technical Reference](https://gekkio.fi/files/gb-docs/gbctr.pdf)
  - さらに細かいハードウェア挙動を確認したいときの詳細リファレンス。

### 1.2. 参考リンク集
- [gbdev/awesome-gbdev](https://github.com/gbdev/awesome-gbdev)
  - 追加資料やツール、テスト ROM を探す入口として使う。
- [akatsuki105/gb-docs-ja](https://github.com/akatsuki105/gb-docs-ja)
  - 英語資料で詰まった箇所の補助として参照する。

## 2. 参考にする実装

[DMG コア設計の比較](dmg_core_design.md) に、命令のデコードと時間管理、通信ポートと周辺機器の分け方を、参照したソースの版と再検証手順付きでまとめました。以下は言語別の参考実装です。

### 2.1. Rust
- [tanakh/tgbr](https://github.com/tanakh/tgbr)
- [keichi/gbr](https://github.com/keichi/gbr)

### 2.2. Go
- [akatsuki105/worldwide](https://github.com/akatsuki105/worldwide)
- [akashin/dwangb](https://github.com/akashin/dwangb)

### 2.3. Ruby
- [sacckey/rubyboy](https://github.com/sacckey/rubyboy)

## 3. テスト ROM と検証方針

- [roms](../../roms/)
  - このリポジトリに検証用 ROM がまとまっている。
- [blargg-gb-tests](../../roms/blargg-gb-tests/)
  - CPU 命令、タイミング、周辺機器の基本検証に使う。
- [mooneye](../../roms/mooneye/)
  - blargg だけでは拾いきれない細かなハードウェア挙動の検証に使う。

テスト ROM が止まった場合は、命令の不具合と決めつけずに次の順で確認します。

1. **起動できるか**：対象機種とヘッダーの `0x0147`（カートリッジ種別）を確認します。ファイルサイズだけでは必要なバンク制御を判断できません。
2. **どこで待っているか**：最後の PC をソースや `.sym` のラベルと照合します。例えば [Hello World](../../roms/hello-world/hello-world.asm#L14-L18) は描画データを書き込む前に LY を読み続けます。
3. **何が合格の印か**：シリアル出力、レジスタの並び、メモリの内容など ROM ごとの通知方法を確認します。ループへの到達だけで合格とは判定しません。
4. **何を直すか**：差が出た命令やデバイスの動作を小さな単体テストに切り出し、修正後に同じ ROM で確認します。

## 4. 参考ブログ

実装時につまずきやすい点を調べるための開発記事です。

- [ゲームボーイのエミュレータを自作した話](https://keichi.dev/post/write-yourself-a-game-boy-emulator/)
- [ゲームボーイを作る（１）](https://www.tech-diningyo.info/entry/2021/07/10/222140)
- [ゲームボーイのエミュレータをGoで作った話](https://zenn.dev/akatsuki/articles/ec95ab95f0e89ea8c38f)
- [C++でゲームボーイエミュレータを自作しています](https://voidproc.com/blog/archives/664)
- [脱・初級者のための自作GBエミュレータ開発](https://www.docswell.com/s/linoscope/ZNRRXL-game-boy-emulator-ocaml)
- [OCaml でゲームボーイエミュレータを書いた話](https://qiita.com/linoscope/items/244d931aaae07df2c27e)
- [Rubyでゲームボーイのエミュレータを作った](https://zenn.dev/sacckey/articles/05b6eb6ea89662)
- [AQBoy: Yet Another Game Boy Emulator 開発記](https://hackmd.io/@anqou/HJcvRrwy9)
- [GameBoy Emulation in JavaScript](https://imrannazar.com/series/gameboy-emulation-in-javascript)
- [自作ゲームボーイエミュレータメモ](https://qiita.com/kmtoki/items/578e8e57ab0e76590d6d)
