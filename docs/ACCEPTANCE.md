# Manual acceptance

A person follows these steps before a release, at the commit the version bump
will follow. The release may go ahead when every step reads as its "Passes
when" column says. When one does not, fix the cause and redo the steps it
affects.

A pass covers the operating system and browser it was done on, and only the
steps below. The automated suites cover the rest of the operating systems and
the behaviour they can assert.

## Prepare

Run these from the repository's root, in this order. `pnpm screenshot` leaves
the fixture repositories in `frontend/screenshot/.tmp`, and rewrites
`docs/images/`.

```console
$ cd frontend && pnpm screenshot && cd ..
$ make build
```

Below, `gitreant` means `target/release/gitreant`. Port 4700 keeps the steps
away from any server already running. Note the commit, the operating system
and the browser for [the record](#record-the-result).

## Open the page

| Do | Passes when |
|---|---|
| Run `gitreant -p 4700 frontend/screenshot/.tmp/aurora` | It prints `gitreant serving on http://127.0.0.1:4700/`, and the browser opens the page with `aurora` in the list of repositories, with no prompt from the browser |
| Read the browser's history | No entry has `token=` in it |
| Reload the page | `aurora` is still in the list, with no prompt to resend a form |
| Run `gitreant open -p 4700` | It prints `opened http://127.0.0.1:4700/`, and a tab opens with `aurora` in the list of repositories |
| Run `gitreant -p 4700 frontend/screenshot/.tmp/notes` | It prints `added` and `already serving`, and a tab opens |
| Run `gitreant list --verbose` | The line for port 4700 has this build's version, and `notes` reads `added by the CLI` |

## Read the history

Click `aurora` in the list of repositories, and use its tab.

| Do | Passes when |
|---|---|
| Look over the rows | Lanes do not share a color side by side, and nothing overlaps or is cut off except long subjects ending in `...` |
| Rest the pointer on a graph node | The edges off its first-parent chain fade, and come back when the pointer leaves |
| Click `feat(graph): topological lane layout`, then `Diff all`, and press `Esc` after reading | Each file's diff reads correctly |
| Click `Calendar` | The calendar shows under the rows |
| Right-click the empty background of the submodule's graph, and choose `Open submodule` | A tab opens with the submodule's history |

## Use the desktop

These steps reach programs outside the browser.

| Do | Passes when |
|---|---|
| Click `Add repository`, then `Choose folder…`, and pick `frontend/screenshot/.tmp/site` | The system's folder dialog opens in front of the browser, and `site` joins the list |
| In `aurora`, click `Uncommitted changes`, right-click `ideas.txt` and choose `Reveal in file manager` | The file manager shows `ideas.txt`, and nothing else starts |
| Run `gitreant editor add acceptance <a text editor's program> "{path}"`, reload the page, click `aurora` and `Uncommitted changes`, right-click `ideas.txt` and choose `Open with acceptance`. Then run `gitreant editor remove acceptance` | The file opens in that editor |

## Stop the server

| Do | Passes when |
|---|---|
| Open Settings and switch the language to Japanese, then back, press `Esc`, and click `Theme` twice | Every label stays readable, in both languages and both themes |
| Run `gitreant restart -p 4700` | It prints `gitreant serving on http://127.0.0.1:4700/`, and opens no tab |
| Reload the tab | The tab says the page lacks the server's secret |
| Run `gitreant open -p 4700` | A tab opens with `aurora`, `notes` and `site` in the list |
| Run `gitreant --shutdown -p 4700` | It prints `gitreant on port 4700 shut down`, and `gitreant list` no longer lists port 4700 |

## Record the result

Write the commit, the operating system, the browser and the person who passed
it in the message of the commit that bumps the version. Name any operating
system this release ships for that no person tried.
