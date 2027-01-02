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

| 操作 | 合格の基準 |
|---|---|
| `gitreant -p 4700 frontend/screenshot/.tmp/aurora` を実行する | `gitreant serving on http://127.0.0.1:4700/` と表示され、ブラウザが確認なしで `aurora` をリポジトリの一覧に置いたページを開く |
| ブラウザの履歴を見る | `token=` を含む項目がない |
| ページを再読み込みする | `aurora` が一覧に残り、フォームの再送信の確認がない |
| `gitreant open -p 4700` を実行する | `opened http://127.0.0.1:4700/` と表示され、`aurora` をリポジトリの一覧に置いたタブが開く |
| `gitreant -p 4700 frontend/screenshot/.tmp/notes` を実行する | `added` と `already serving` が表示され、タブが開く |
| `gitreant list --verbose` を実行する | ポート 4700 の行にこのビルドのバージョンがあり、`notes` は `added by the CLI` と表示される |

## 履歴を読む

リポジトリの一覧で `aurora` をクリックし、そのタブを使う。

| 操作 | 合格の基準 |
|---|---|
| 行全体を見渡す | 隣り合うレーンの色が同じでなく、`...` で終わる長い件名のほかに、重なりや切れがない |
| グラフのノードにポインタを置く | 第一親の鎖から外れた辺が薄くなり、ポインタを離すと戻る |
| `feat(graph): topological lane layout` をクリックし、`Diff all` をクリックして、読んだ後に `Esc` を押す | 各ファイルの差分が正しく読める |
| `Calendar` をクリックする | 行の下にカレンダーが表示される |
| サブモジュールのグラフの空白を右クリックし、`Open submodule` を選ぶ | サブモジュールの履歴のタブが開く |

## デスクトップと連携する

ここでは、ブラウザの外のプログラムまで届くことを確かめる。

| 操作 | 合格の基準 |
|---|---|
| `Add repository`、`Choose folder…` の順にクリックし、`frontend/screenshot/.tmp/site` を選ぶ | OS のフォルダ選択ダイアログがブラウザの手前に開き、`site` が一覧に加わる |
| `aurora` で `Uncommitted changes` をクリックし、`ideas.txt` を右クリックして `Reveal in file manager` を選ぶ | ファイルマネージャが `ideas.txt` を示し、ほかに何も起動しない |
| `gitreant editor add acceptance <テキストエディタのプログラム> "{path}"` を実行し、ページを再読み込みして、`aurora` と `Uncommitted changes` をクリックし、`ideas.txt` を右クリックして `Open with acceptance` を選ぶ。その後 `gitreant editor remove acceptance` を実行する | そのエディタでファイルが開く |

## サーバを止める

| 操作 | 合格の基準 |
|---|---|
| Settings で言語を日本語にして元に戻し、`Esc` を押してから、`Theme` を 2 回クリックする | どちらの言語でも、どちらのテーマでも、すべてのラベルが読める |
| `gitreant restart -p 4700` を実行する | `gitreant serving on http://127.0.0.1:4700/` と表示され、タブは開かない |
| タブを再読み込みする | ページにサーバの秘密がないと表示される |
| `gitreant open -p 4700` を実行する | タブが開き、一覧に `aurora`、`notes`、`site` がある |
| `gitreant --shutdown -p 4700` を実行する | `gitreant on port 4700 shut down` と表示され、`gitreant list` にポート 4700 が出なくなる |

## 結果を記録する

コミット、OS、ブラウザ、通した人を、バージョンを上げるコミットのメッセージに書く。このリリースで配る OS のうち、誰も試さなかったものも挙げる。
