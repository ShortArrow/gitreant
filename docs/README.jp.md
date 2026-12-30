# gitreant

[![Ask DeepWiki](https://deepwiki.com/badge.svg)](https://deepwiki.com/ShortArrow/gitreant)
[![Crates.io Version](https://img.shields.io/crates/v/gitreant)](https://crates.io/crates/gitreant)
![WinGet Package Version](https://img.shields.io/winget/v/ShortArrow.gitreant)
[![GitHub Downloads](https://img.shields.io/github/downloads/ShortArrow/gitreant/total)](https://github.com/ShortArrow/gitreant/releases)

[English](../README.md) | [日本語](README.jp.md)

<p align="center">
  <img src="../frontend/public/icon.svg" width="256" alt="gitreant のトレント: 二枚の葉の下、幹に顔">
</p>

Gitリポジトリの森を見渡し、整え、育てるための管理ツール。

Gitreant は「Git」と、森を守る樹人「Treant」を組み合わせた造語。Gitリポジトリの森を見渡し、枝を整え、健全に保つツールという意味を込めている。

発音: /ˈɡɪt.triːənt/（git-ree-ant）。日本語読みは「ギトレント」（または「ギットレント」）。

ローカル git リポジトリのコミットグラフを、単一の SPA 上にまとめて表示する Web アプリ。[k1LoW/mo](https://github.com/k1LoW/mo) の体験を参考に、Rust 単一バイナリに React 製 SPA を埋め込んで配布する。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/screenshot-dark.png">
  <img alt="ローカルリポジトリのコミットグラフを表示する gitreant" src="images/screenshot-light.png">
</picture>

```console
$ gitreant                 # カレントの .git を探して表示
$ gitreant ../foo ../bar   # 複数リポジトリをまとめて表示
```

別ディレクトリで `gitreant` を再実行すると、既に起動しているサーバへリポジトリが追加され、同じ画面に並んで表示される（mo と同様の単一インスタンス動作）。

起動すると既定でターミナルから切り離され（detach）、サーバはバックグラウンドで動き続けたままシェルに制御が戻る。停止は `gitreant --shutdown`、前面で動かしたい場合は `--foreground` を指定する。

## 機能

- 複数のローカルリポジトリのコミットグラフを 1 画面に表示（タブと、左右 2 つのペイン）
- コミットの詳細と差分: メッセージ全文、署名の状態、変更ファイル、インライン／左右分割の差分と行内の強調
- 作業中の状態が見える: HEAD の上に未コミットの変更、linked worktree、改行コードだけの変更の明示
- グラフから fetch・チェックアウト・マージ・ブランチの作成・タグの作成と削除（どれも git コマンドに委ねる）
- `gh` によるプルリクエストへのリンクと、`gpg` による署名の検証（どちらも任意）
- 単一の自己完結バイナリ、コマンドパレット、ダーク／ライトのテーマ、英語と日本語の UI

すべての機能の詳細は [FEATURES.jp.md](FEATURES.jp.md) にまとめてある。

## インストール

Windows では WinGet から入れられる。

```console
> winget install ShortArrow.gitreant
```

Debian 12 か Ubuntu 22.04 以降（amd64、arm64）では、`pkg.shortarrow.jp` の APT リポジトリから入れられる（[ADR 0034](adr/0034-debian-packages.jp.md)）。

```console
$ sudo curl -fsSL https://pkg.shortarrow.jp/apt/shortarrow-archive-keyring.gpg -o /usr/share/keyrings/shortarrow-archive-keyring.gpg
$ echo "deb [signed-by=/usr/share/keyrings/shortarrow-archive-keyring.gpg] https://pkg.shortarrow.jp/apt stable main" | sudo tee /etc/apt/sources.list.d/shortarrow.list
$ sudo apt update
$ sudo apt install shortarrow-archive-keyring gitreant
```

`shortarrow-archive-keyring` を名前で入れておくと、gitreant を消してもリポジトリを検証する鍵が残り、新しい鍵は `apt upgrade` で届く。入ったかどうかは `gitreant --version` で確かめられる。GitHub Release の `.deb` は `shortarrow-archive-keyring` に依存するので、単体では入らない。

Rust (stable) があれば、どの環境でも crates.io から入れられる。crate はビルド済みのフロントエンドを含むので Node.js は要らない。Linux では Wayland クライアントのヘッダ（Debian と Ubuntu では `libwayland-dev`）が要る。

```console
$ cargo install gitreant
```

各 GitHub Release には、Windows、macOS、Linux、Termux 向けのバイナリと `SHA256SUMS` も付いている。ソースからのビルドは [CONTRIBUTING.md](CONTRIBUTING.md#development-setup) を参照。

## オプション

```
gitreant [PATH...]
  -p, --port <PORT>   待受/接続ポート（既定 4000）。省くと、--shutdown・
                      restart・refresh・open は動いているサーバを探す
      --no-open       ブラウザを自動で開かない
      --app           タブではなく枠なしウィンドウで開く（Chromium系が
                      必要。無ければ通常のブラウザで開く。--no-open が優先）
      --no-launcher   秘密をページへ POST する起動用ファイルではなく、
                      秘密付きのアドレスをブラウザに渡す。
                      WSL や起動用ファイルを書けないときは、これを付けた
                      ときだけブラウザを開く
      --foreground    detachせず現在のターミナルでサーバを実行
      --shutdown      稼働中の gitreant サーバを停止して終了
      --all           --shutdown と使い、稼働中のサーバをすべて停止

gitreant doctor       環境を確かめる。git 2.24 以降（必須）、gh と gpg（機能を
                      有効にする任意のもの）、ポートでサーバが動いているか。
                      必須のものがないか、git がそれより古ければ 0 以外で
                      終わる。gpg は、gpg.program で決めたか
                      PATH で見つけた、git が使うものを示し、それが Git for
                      Windows 付属のものなら注意を出す
gitreant restart      稼働中のサーバを再起動する。表示中のリポジトリは保つ。
                      新しいプロセスが署名をすべて検証し直し、ビルドし直した
                      バイナリに替わる
gitreant refresh      再起動せずに、コミットの署名を検証し直す（gpg の鍵束に
                      鍵を足したあとに使う）
gitreant open         動いているサーバのページを秘密付きで開き直す。リポジトリ
                      は足さない
gitreant list         稼働中のサーバを 1 行ずつ表示（URL・pid・起動時刻・版・
                      表示中のリポジトリの数）
  --verbose           各サーバのリポジトリと、それぞれがいつどう加わったか
                      （起動時・CLI・ブラウザ）も表示
  --json              すべてを JSON で出力
gitreant editor list  ファイルを開くエディタの一覧を表示（$XDG_CONFIG_HOME/gitreant、
                      なければ ~/.config/gitreant の config.toml にある）
gitreant editor add <name> <program> [args...]
                      エディタを足すか、同じ名前のものを置き換える。引数の
                      {path} と {line} は置き換わる（Windows では code.cmd の
                      ように .cmd の起動スクリプトを拡張子付きで書く）
gitreant editor remove <name>
                      エディタを消す
```

## コントリビュート

開発環境の構築、アーキテクチャ、テストについては [CONTRIBUTING.md](CONTRIBUTING.md) を参照。今後の予定は [ROADMAP.jp.md](ROADMAP.jp.md) に。

## ライセンス

以下のいずれかを選択して利用できる（デュアルライセンス）。

- MIT License（[LICENSE-MIT](../LICENSE-MIT)）
- Apache License 2.0（[LICENSE-APACHE](../LICENSE-APACHE)）

`SPDX-License-Identifier: MIT OR Apache-2.0`

明示的な表明がない限り、Apache-2.0 ライセンスの定義に従い本プロジェクトへの取り込みを意図して提出されたコントリビューションは、追加の条項なく上記のデュアルライセンスが適用される。
