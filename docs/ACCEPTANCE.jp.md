# 手動の受け入れ確認

リリースの前に、バージョンを上げる直前のコミットで、人がこの手順を通す。すべてのステップが「合格の基準」の列のとおりなら、リリースに進んでよい。1 つでも違えば、原因を直し、影響するステップをやり直す。

合格で言えるのは、通した OS とブラウザで、下のステップが動いたことまでである。それ以外の OS と、確かめる条件を書ける動作は、自動テストが受け持つ。

## 準備

リポジトリのルートで、この順に実行する。`pnpm screenshot` はフィクスチャのリポジトリを `frontend/screenshot/.tmp` に残し、`docs/images/` を書き換える。

```console
$ cd frontend && pnpm screenshot && cd ..
$ make build
```

以下の `gitreant` は `target/release/gitreant` を指す。ポート 4700 を使うのは、すでに動いているサーバに影響しないようにするためである。コミット、OS、ブラウザを[記録](#結果を記録する)のために控える。

## ページを開く

| 操作 | 合格の基準 | 自動テスト |
|---|---|---|
| `gitreant doctor -p 4700` を実行する | git の行が `[ok]` で始まり、サーバの行がポート 4700 でサーバは動いていないと示す | `tests/doctor.rs::a_doctor_without_a_server_reports_git_and_no_server_on_the_port` |
| `gitreant -p 4700 frontend/screenshot/.tmp/aurora` を実行する | `gitreant serving on http://127.0.0.1:4700/` と表示され、ブラウザが確認なしで `aurora` のグラフのページを開く | テスト名なし |
| アドレスバーとブラウザの履歴を見る | アドレスは `http://127.0.0.1:4700/` で、`token=` を含む項目がない | テスト名なし |
| ページを再読み込みする | フォームの再送信の確認なしで、グラフが表示される | テスト名なし |
| `http://127.0.0.1:4700/` を新しいタブで開く | ページにサーバの秘密がないと表示され、`gitreant open` が示される | テスト名なし |
| `gitreant open -p 4700` を実行する | `opened http://127.0.0.1:4700/` と表示され、グラフのタブが開く | テスト名なし |
| `gitreant -p 4700 frontend/screenshot/.tmp/notes` を実行する | `added` と `already serving` が表示され、タブが開き、リポジトリの一覧に `notes` が加わる | テスト名なし |
| `gitreant list --verbose` を実行する | ポート 4700 の行にこのビルドのバージョンがあり、`aurora` は `given at startup`、`notes` は `added by the CLI` と表示される | テスト名なし |

## 履歴を読む

`aurora` のタブを使う。

| 操作 | 合格の基準 | 自動テスト |
|---|---|---|
| 行全体を見渡す | 隣り合うレーンの色が同じでなく、数えた行に `+N -N` があり、`...` で終わる長い件名のほかに、重なりや切れがない | テスト名なし |
| `feat(graph): topological lane layout` にポインタを置く | `Assign each commit a column` から始まる本文がポップアップで表示され、詳細ペインは変わらない | テスト名なし |
| グラフのノードにポインタを置く | 第一親の鎖から外れた行、ノード、辺が薄くなり、ポインタを離すと戻る | テスト名なし |
| グラフの背景を横にドラッグし、離す | ドラッグに合わせて厚みが傾き、離すと戻る | テスト名なし |
| そのコミットをクリックする | 詳細ペインに `docs/graph.md`、`src/graph.rs`、`src/lanes.rs` が並ぶ | テスト名なし |
| `Diff all` をクリックする | 各ファイルの差分が表示され、正しく読める | テスト名なし |
| `Esc`、`↑`、`↓`、最後に `Esc` の順に押す | `Esc` で差分が閉じてコミットの選択が保たれ、選択が 1 行上へ動いて戻り、最後の `Esc` で選択が消える | テスト名なし |
| `Lines over time` をクリックし、もう一度クリックする | 行の代わりにチャートが表示され、再度のクリックで行に戻る | テスト名なし |
| `Calendar` をクリックし、色の付いた日をクリックする | 行の下にカレンダーが表示され、その日のコミットが行で選択される | テスト名なし |
| サブモジュールのグラフを右クリックし、タブで開く項目を選ぶ | サブモジュールの履歴のタブが開く | テスト名なし |

## デスクトップと連携する

ここでは、ブラウザの外のプログラムまで届くことを確かめる。

| 操作 | 合格の基準 | 自動テスト |
|---|---|---|
| `Add repository`、`Choose folder…` の順にクリックし、`frontend/screenshot/.tmp/site` を選ぶ | OS のフォルダ選択ダイアログがブラウザの手前に開き、`site` が一覧に加わる | テスト名なし |
| `aurora` で `Uncommitted changes` をクリックし、`ideas.txt` を右クリックして `Reveal in file manager` を選ぶ | ファイルマネージャが `ideas.txt` を示し、ほかに何も起動しない | テスト名なし |
| `gitreant editor add acceptance <テキストエディタのプログラム> "{path}"` を実行し、ページを再読み込みして、`ideas.txt` をもう一度右クリックする | メニューに `Open with acceptance` があり、選ぶとそのエディタでファイルが開く | テスト名なし |
| `gitreant editor remove acceptance` を実行する | `gitreant editor list` に出なくなる | `tests/editor_cli.rs::the_cli_adds_lists_and_removes_editors` |

## サーバを止める

| 操作 | 合格の基準 | 自動テスト |
|---|---|---|
| Settings で言語を日本語にして元に戻し、`Theme` を 2 回クリックする | そのたびに言語とテーマが変わり、どの表示も読める | テスト名なし |
| `gitreant restart -p 4700` を実行する | `gitreant serving on http://127.0.0.1:4700/` と表示され、タブは開かない | テスト名なし |
| タブを再読み込みする | ページにサーバの秘密がないと表示される | テスト名なし |
| `gitreant open -p 4700` を実行する | タブが開き、一覧に `aurora`、`notes`、`site` がある | テスト名なし |
| `gitreant --shutdown -p 4700` を実行する | `gitreant on port 4700 shut down` と表示され、`gitreant list` にポート 4700 が出なくなる | テスト名なし |

## 結果を記録する

コミット、OS、ブラウザ、通した人を、バージョンを上げるコミットのメッセージに書く。このリリースで配る OS のうち、誰も試さなかったものも挙げる。
