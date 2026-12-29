<!-- generated-by: gsd-doc-writer -->
# テスト

GameGirl は Cargo 標準のテストで、カートリッジのバンク制御、Bus、CPU の命令と時間、シリアル、CLI を検証します。

## テストフレームワークとセットアップ

- テストフレームワークは Cargo 標準の Rust test harness です。
- 単体テストは `src/` 内の各実装ファイルにあります。
- 統合テストは `tests/cli.rs`、`tests/serial_rom.rs`、`tests/lcd_rom.rs` にあります。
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
cargo run -- --test-rom roms/serial/timer_irq.gb 6000
cargo test --test serial_rom
cargo test --test lcd_rom
cargo test --release blargg
```

- [自作 ROM](../../roms/serial/pass.gb) は [生成元](../../src/rom_test.rs)と全バイトを照合します。Boot ROM 後から実行するためのデータで、実機起動用のロゴは含めません。`SC.7` をポーリングし、未接続でも送信線から `PASS\n` を復元します。上限は命令境界で判定し、上限をまたいで完了した場合は時間切れです。
- [タイマー診断](../../roms/serial/timer_irq.gb)は HALT からの復帰、`0x0050` の処理、RETI 後の PC・SP・IME、WRAM の値を確認します。タイマーだけを止めると時間切れ、書き込む値だけを変えると `FAIL\n` です。
- [Hello World](../../roms/hello-world/hello-world.asm#L14-L58) は VBlank 待ち、LCD 停止、再開と `Done` 到達を検証します。タイル 1,120 バイトとマップ 576 バイトを転送元と照合し、LCD 再開後の最初の白いフレームと、その次の背景 23,040 画素を検証します。
- [mooneye の対象一覧](../../tests/lcd_rom.rs)にある ROM は `.sym` の `quit@serial_dump` で `LD B,B` を実行したときだけ、BC・DE・HL を判定します。`0305 080D 1522` が合格、`4242 4242 4242` は明示的な失敗です。`reg_f` の入力だけを変えた対照例でも失敗を確認します。タイマーの 13 本には、TAC の変更と分周器の更新順を区別する `rapid_toggle` が含まれます。
- mooneye 75 本の内訳は `bits/reg_f`、タイマー 13 本、CPU・割り込み 13 本、OAM DMA 6 本、命令のバスアクセス時刻 14 本、バンク制御 28 本です。命令の試験では DMA による OAM 制限が解ける時刻を基準に、アクセスが 1 M-cycle ずれていないかを検証します。バンク制御はレジスタの全値を試すため上限を 7,000,000 M-cycles とします。
- blargg の `cpu_instrs` 統合版（全 11 項目）と `instr_timing` は MBC1 で実行し、最後の合格通知までのシリアル出力を全バイト比較します。CPU 速度を切り替える KEY1 は DMG には存在せず、読み取り値は `0xFF` です。
- 命令単体の独立照合では [SingleStepTests/sm83 v1](https://github.com/SingleStepTests/sm83/tree/f9c30210245dd691661db39f5ace022c465ecc2f/v1) を使用しました。実際の `src/cpu.rs` をテスト用の 64 KiB 平坦メモリに接続し、通常命令 242 種と CB 命令 256 種（HALT、STOP、無効命令を除く）各 1,000 ケースで PC、SP、AF、BC、DE、HL、指定メモリと M-cycle ごとの読取・書込・待機を比較し、一致しました。これは別のエミュレータ由来のデータとの一回の照合です。通常の `cargo test` に外部データは必要ありません。IME / IE、実機の周辺回路やゲーム互換性の証明ではありません。

## 背景の期待画像とウィンドウの検証

[期待画像](../../tests/fixtures/hello-world.pgm)はエミュレータの出力ではなく、[アセンブリの Tiles と Tilemap](../../roms/hello-world/hello-world.asm#L64-L158)から独立に作った PGM（P5、160×144、最大値 255）です。各タイルの 16 バイトを 2 バイトずつ、上位ビットから読みます。2 バイト目を色番号の上位ビットとし、BGP=`E4` なので色番号 0〜3 を輝度 255・170・85・0 に変換します。マップの各行 32 タイルの左 20 タイルを 18 行分並べます。

```sh
cargo test --test lcd_rom hello_world
cargo test --features window window
```

2 行目だけ SDL2 が必要です。ソフトウェア描画の出力 640×576 画素を期待画像の 4 倍拡大と照合し、SDL のダミードライバで CLI を 5 フレーム分起動して終了を確認します。実際のウィンドウは[設定方法](CONFIGURATION.md)を参照してください。

## 入力診断 ROM

`cargo test --test joypad_rom` は [ROM-only の診断プログラム](../../roms/joypad/joypad.asm)を実行します。Joypad 割り込みで C001 の回数を増やし、VBlank 割り込みで JOYP の 2 行を C000 に保存して OAM のパレットを切り替えます。Window の区切り線と、8 個のボタンを押すと対応する 8×8 画素だけが反転し、解放で元に戻ることを全画面で照合します。右と A は入力線を共有するため、同時に押しても立ち下がりは 1 回です。ブート後から実行する ROM で、シリアル合否判定には使いません。

`cargo test --features window keyboard_events` では SDL のイベントを表示側の処理に直接渡し、キーリピートとフォーカス喪失も検証します。物理キーや OS のイベント配送は対象外です。

## DMG・CGB のゲームと再開

[検証したゲームの版・操作手順と実機確認の方法](PLAY.md)を参照してください。`cargo test --test cgb --test states --test device_roms` は機種別のタイミング、復元と周辺機器のコア試験です。`cargo test --all-features --test cli` は SDL のダミードライバーを使い、実機なしで別プロセスからの復元、設定の再読込、不正なファイルの保全を試します。

## DMG の互換性と周辺機器

リポジトリ直下で実行します。ROM を読み込めたことと、合格信号を受け取ったことは区別します。

| 対象 | コマンドと判定 |
| --- | --- |
| LCD 転送 | `cargo test --test lcd_rom mooneye_ppu`。SCX、OBJ、STAT、OAM の 8 本を終了位置のレジスタで判定します。`cargo test --lib ppu::` は Window を含むドット境界を検査します。 |
| セーブ | `cargo test --test save`。別プロセスで 8 種の基板の書き込みと復元を行い、破損、別 ROM、競合も検査します。`cargo test --features window --test cli window_audio` はダミーの映像・音声で CLI を 2 回起動し、保存カウンタの増加と `.sav` の保護を検査します。 |
| CPU | `cargo test --test cpu_dmg` で STOP 復帰を、`cargo test --test lcd_rom` で `boot_regs-dmgABC`・`boot_div-dmgABCmgb`・`interrupts/ie_push` を、`cargo test --release blargg` で既存の命令とタイミングを検査します。 |
| 通信 | `cargo test --test link`。未接続時は `FF`、2 台で送信値の交換と双方の IF.3、プリンタ INIT で `81 00`、チェックサムエラー後の復帰を確認します。接続方法は [ROM 診断](../../tests/link.rs)を参照してください。 |
| カートリッジ | `cargo test --test cartridge_devices`。MBC3 の日付桁上げ、MBC5 の振動信号とバンク、カメラの固定入力から全 1,792 行分のタイルデータを照合します。実カメラやモーターは使用しません。 |
| 音声 | `cargo test --lib apu::` と `cargo test --release --test dmg_sound -- --nocapture`。全 12 本で RAM の署名 `DE B0 61`、実行中 `80` から終了 `00` への遷移、`Passed` をすべて要求します。これだけではホストの再生確認にはなりません。 |

### 実デバイスの出力確認

macOS では `SDL_VIDEODRIVER=dummy SDL_RENDER_DRIVER=software SDL_AUDIODRIVER=coreaudio cargo run --release --features window -- --window --audio pulse.gb 6` を使用しました。`pulse.gb` は確認用の一時 ROM です。再現するには空の 32 KiB ROM の `0100` から、次の各 `(レジスタ下位, 値)` を `3E 値 E0 下位` で書き、最後に `18 FE` で待機します。音量は小さく設定してください。

```text
(26,00) (26,80) (24,00) (25,22) (16,80) (17,10) (18,E0) (19,86)
```

同じ信号をコアから取り出すと 6 期間で左右同一の 4,821 フレーム、ピーク 64/32768 でした。映像だけをダミーにして CoreAudio（48 kHz、ステレオ）へ送り、キュー消費と終了コード 0 を確認しました。スピーカーからの音圧や音質は測定していません。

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

CI の `Verify ROM loading` は同梱 `.gb` / `.gbc` 全件を通常の CLI で読み込みます。これは起動や実行の合格判定ではありません。`--test-rom` は先頭 5 バイトを判定する専用モードで、blargg や mooneye の合否は上記の Cargo テストで確認します。
