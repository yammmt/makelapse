# MakeLapse

MakeLapse は Mac で連番の写真を無音のタイムラプス動画（MOV / HEVC）に変換するアプリです。Apple Silicon で動作を確認しました。写真は Mac 内で処理し、元のファイルは変更しません。

## 使い方

1. `target/release/bundle/macos/MakeLapse.app` を開きます。アプリ本体は好きな場所へ移動できます。
2. 画像フォルダを画面上部にドロップするか、画面上部をクリックしてフォルダを選びます。
3. 解像度とフレームレートを選び、表示された再生時間と保存先を確認します。
4. 「動画を作成」をクリックします。完成した動画は QuickTime Player で再生したり、Finder で表示したりできます。

既定では画像フォルダと同じ階層に `フォルダ名.mov` を保存します。同じ名前のファイルがあるときは「変更…」で別の名前を指定してください。動画の作成中に「中止」を押すと、アプリは作成途中のファイルを破棄します。

## 変換仕様

- フォルダ直下の JPEG、PNG、HEIC、TIFF をファイル名の自然順（1、2、10）で読み込みます。隠しファイル、シンボリックリンク、サブフォルダは除外します。
- EXIF に記録された向きを反映し、写真1枚を1フレームとして 24、30、60 fps のいずれかで出力します。写真の撮影間隔は動画の再生時間に影響しません。
- 「1080p」では短辺を 1080 px に固定し、長辺のピクセル数を最も近い偶数に丸めます。短辺が 1080 px 未満の画像は拡大します。「オリジナル」では先頭の画像の表示サイズに揃えます。
- 画像の縦横比が揃っていないとエラーになります。縦横比が同じでも画像のサイズが異なる場合は警告を表示します。透明な部分は黒で合成し、8ビット SDR で出力します。
- 出力できる動画の幅と高さはそれぞれ偶数で、上限は各辺 16,384 px、合計 6,400 万画素です。実際にエンコードできる解像度は Mac によって異なります。
- 「撮影日時・カメラ情報を引き継ぐ」をオンにすると、QuickTime の撮影日時（`CreationDate`）と作成日時（`CreateDate`）、Finder の作成日時を先頭の画像の撮影日時に揃えます。EXIF に時差がない場合は Mac のタイムゾーンを使います。撮影日時を特定できない場合は日時を引き継ぎません。
- 同じ設定でカメラのメーカーとモデルを QuickTime のメタデータに記録します。緯度と経度は「位置情報を含める」をオンにした場合のみ記録します。すべての EXIF 項目をコピーする機能はありません。

## ビルド

ビルドには macOS 14 以降、Xcode Command Line Tools、Rust stable、Tauri CLI 2 が必要です。アプリの実行時に Homebrew、Node.js、外部の FFmpeg は不要です。

```sh
cargo install tauri-cli --version '^2' --locked
scripts/build.sh
open target/release/bundle/macos/MakeLapse.app
```

初回のビルドでは FFmpeg 8.0.1 のソースを取得し、SHA-256 を確認してから VideoToolbox 用の実行ファイルを作ります。ビルドの詳細は [scripts/ffmpeg.sh](scripts/ffmpeg.sh) で確認できます。

FFmpeg のライセンスはアプリ内の `Contents/Resources/bin/FFmpeg-LICENSE.txt` に同梱します。アプリにはローカル用のアドホック署名を付けています。Apple の公証は受けていません。

Rust と Tauri が画面と変換処理を制御します。[src/image.m](src/image.m) が macOS の ImageIO で画像を読み込み、向きを補正します。Rust はフレーム用のバッファを再利用し、各フレームを順に FFmpeg の標準入力に書き込みます。

## テスト

初めてテストするときは、先に `scripts/ffmpeg.sh` または `scripts/build.sh` を実行してください。画面のロジックをテストするには Node.js が必要です。

```sh
cargo fmt --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
node --test tests/ui.test.mjs
```

[GitHub Actions](.github/workflows/test.yml) では push と pull request の際にテストを実行します。手動でも実行できます。自動テストではアプリのアイコンを入力画像に使い、フロントエンドからの Tauri 呼び出しはモックに置き換えます。

実機で動画を生成するテストには写真と VideoToolbox が必要なため、個別に実行します。出力先には未使用のファイル名を指定してください。

```sh
PHOTOS=01 MOVIE=test.mov FPS=30 cargo test --release local_movie -- --ignored
PHOTOS=01 MOVIE=full.mov ORIGINAL=1 cargo test --release local_movie -- --ignored
```
