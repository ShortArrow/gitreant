# Changelog

All notable changes to this project are documented in this file. Each
release's section becomes its GitHub Release notes.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- A branch badge's menu opens the branch's pull request on GitHub, as the
  badge's PR button does, where the branch has one.
- The commit menu compares a commit with its base branch from where it
  parts from it, as its pull request would: the base its branch's pull
  request names, else the default branch
  ([ADR 0085](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0085-compare-a-commit-with-its-base.md)).

### Changed

- git 2.24 or later is required. Switching, merging and creating or
  deleting a tag or a branch now hand git `--end-of-options`, which the
  command log shows too. Switching already needed git 2.23; the others
  ran on any git. An older git is refused these with the reason, and
  `gitreant doctor` marks it as a problem and exits non-zero.
- The line-count chart and the calendar count the same commits: those a
  branch reaches, merges aside, each against its first parent. A list in
  the pane's header picks the branch, HEAD's by default, or every branch.
  On a branch built from release merges, the chart no longer shows a few
  huge candles while the calendar shows daily work
  ([ADR 0086](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0086-chart-and-calendar-count-one-branch.md)).

### Fixed

- A changed final newline now marks the side without one with "no newline at
  end of file"; the words are not part of the line, counted or copied. Such
  files are not labelled "Line endings only", even when their line endings
  changed too
  ([ADR 0087](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0087-final-newline-in-words.md)).
- A tag or a branch whose name starts with a dash, which a clone can
  bring in, is deleted, merged and switched to as the ref it names. Git
  used to read such a name as an option: a tag called `-d-x` could not be
  deleted, and switching to a branch called `--orphan=x` made a new empty
  branch. A ref named only `-` is refused when merged or switched to,
  since git reads that as the branch checked out before; merging a tag of
  that name used to merge that branch and report success.
- The permalink copied from the diff's line menu names the file when its
  path holds a `#`, a `?`, a space or a `%`. Each part of the path is
  percent-encoded; such a path used to give an address
  that opened another page or none. In the Markdown link a parenthesis in
  the path no longer ends the address early.
- Escape closes a commit's, a reference's or a tab's menu every time. It
  sometimes left the menu open when the page redrew on the same key, which
  a busy machine made more likely.
- A right-click no longer leaves a commit's message popup or a graph
  node's name over the menu it opens. Both hide until the pointer enters
  a row or node again.
- A large repository no longer slows the server and the page while its
  signatures are checked and its commits counted in the background. Each
  batch used to make every open page read the whole history again; the
  batch now carries its results, which the page fills in
  ([ADR 0083](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0083-batches-carry-what-they-settled.md)).
- A server that finds no git, such as one started with a PATH whose
  entries were left unexpanded, no longer leaves signatures shown as
  "Signed" and line counts "still being counted" with no reason. It runs
  neither, and the page says the server finds no git
  ([ADR 0084](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0084-say-when-the-server-finds-no-git.md)).

## [0.4.0] - 2026-11-07

### Added

- The Info dialog shows the versions of the git, gh and gpg that gitreant
  runs, without where they were found.
- The Info dialog shows gitreant's icon beside its title.
- Resting the pointer on a commit row shows the rest of its message in a
  popup, without changing the detail pane
  ([ADR 0067](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0067-commit-body-on-hover.md)).
- Hovering a graph node fades every row, node and edge off its
  first-parent chain
  ([ADR 0035](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0035-graph-node-navigation.md)).
- The keyboard moves the selection in the focused pane: `↑` / `↓` to the
  row above or below, `←` / `→` to the nearest commit in the next lane
  over, `Home` / `End` to the first or last row, `Enter` opens every
  file's diff and `Esc` clears the selection or closes the diff. A setting
  adds `hjkl` and `gg` / `G`.
- The commit menu goes to a commit's parents and children, compares the
  commit with the selected one, and checks it out with a detached HEAD
  after a confirmation. A comparison lists both commits and the files
  between them beside the diff.
- `gitreant open` opens the running server's page with its secret,
  adding no repository.
- `gitreant list` shows the running servers, and `--shutdown`, `restart`
  and `refresh` find the only one without `--port`; `--shutdown --all`
  stops every one. A server records how each repository came, at startup,
  from the CLI or from the browser, which `list --verbose` and `--json`
  show
  ([ADR 0039](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0039-server-records.md)).
- Right-clicking a submodule's graph, or its collapsed strip, opens the
  submodule in a tab, here or in the right pane.
- A middle click closes a tab.
- Each row shows the lines its commit added and deleted against its first
  parent, counted after the graph shows
  ([ADR 0041](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0041-diff-stats-per-commit.md)).
- The graph gives each counted commit a see-through thickness, green for
  the lines it added and red for the lines it deleted, joined along its
  edges by fainter fins; a graph setting turns it off
  ([ADR 0044](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0044-graph-thickness.md)).
- Dragging the graph's background tilts the thickness: sideways turns
  the direction it extrudes in, up and down change its depth, and letting
  go turns it back
  ([ADR 0045](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0045-tilt-thickness.md)).
- A button in the pane's header charts the lines added and deleted along
  HEAD's first parents, summed over time, in place of the rows
  ([ADR 0043](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0043-cumulative-chart.md)).
- The chart adds candles of the net change and bars of each period's
  lines, a day, a week or a month each, and its legend turns each series
  on and off
  ([ADR 0047](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0047-net-candles.md)).
- Clicking the chart lists the commits under the cursor beside it, and a
  listed commit's menu goes back to its row
  ([ADR 0048](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0048-chart-commits-under-cursor.md)).
- A timeframe beside the chart's legend cuts its candles and bars by
  commit, day, week or month
  ([ADR 0049](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0049-chart-timeframe.md)).
- A calendar of the history under the rows shades each day by the lines
  its commits added and deleted, and a click selects the day's commits in
  the rows
  ([ADR 0050](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0050-calendar.md)).
- A range narrows the chart of lines over time to its last years or
  months, and its timeframe also cuts by quarter or year
  ([ADR 0051](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0051-chart-range.md)).
- A setting draws each row's line counts as bars, deleted left of an axis
  and added right of it
  ([ADR 0046](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0046-line-count-bars.md)),
  or leaves them out of the rows
  ([ADR 0052](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0052-line-counts-off.md)).
- The changed-files list labels a binary file "Binary" in place of its
  `+0 −0`, which read the same as a text file with no line added or
  deleted
  ([ADR 0053](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0053-binary-files-in-the-list.md)).
- The drawer's filter finds the submodules and worktrees nested under a
  repository, a worktree also by its branch, and opens the repository to
  them
  ([ADR 0054](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0054-filter-nested-rows.md)).
- A setting starts the weeks on Sunday instead of Monday, in the calendar
  and in the chart's weekly candles and bars alike
  ([ADR 0056](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0056-week-start.md)).
- The diff's line menu also copies the permalink as a Markdown or a Typst
  link named by the file and its lines, and the file's relative or
  absolute path; a button beside each file's name in the diff copies its
  path.
- The diff shows the unchanged lines around its hunks on demand: twenty
  more above or below a hunk at a time, or the whole file with its changes
  marked
  ([ADR 0061](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0061-diff-context.md)).
- A changed file opens with one of the editors listed in `config.toml` in
  the XDG configuration directory, which `gitreant editor` writes and the
  settings show; on Windows the file's menu also asks the system which
  application to use
  ([ADR 0062](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0062-open-with-editors.md)).

### Changed

- Signature badges and line counts reach the rows at the top of a pane
  sooner: the background checks and counts start with 32 commits and
  double each batch up to 256, instead of 256 from the start
  ([ADR 0066](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0066-growing-background-batches.md)).
- Running `gitreant` while its server runs opens the page again, as well
  as adding the repository.
- The graph's thickness is drawn by depth: the added side in front of the
  nodes and the deleted side behind the edges, each lane as one shape with
  the lanes to the right in front
  ([ADR 0058](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0058-thickness-depth-order.md));
  a setting, off by default, outlines each lane's shape
  ([ADR 0059](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0059-thickness-outline-setting.md)),
  its added and deleted sides as one shape whose border takes each side's
  color, so neither side's outline crosses the other side
  ([ADR 0065](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0065-thickness-joint-outline.md)).
- The calendar's buttons for shading by both, added or deleted lines carry
  diff icons and follow the button style setting like the other buttons
  ([ADR 0057](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0057-segmented-button-style.md)).
- A repository is added from an "Add repository" row at the end of the
  list, which opens into a path field (Enter adds it) and "Choose
  folder…"; the path field, Browse and Add buttons no longer sit above the
  filter
  ([ADR 0055](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0055-drawer-add-panel.md),
  [ADR 0060](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0060-add-row.md)).
- The settings' one-of-a-few choices (buttons, language, date format) are
  segmented buttons instead of radio buttons.
- Hovering a branch badge fades the graph's nodes and edges with the rows.
- A stash's node is a ring around a dot, in a color of its own rather
  than the color of the branch it sits on
  ([ADR 0036](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0036-stash-node.md)).
- A repository's graph shows as soon as its history is read; signatures
  are checked after it, and a pulsing placeholder stands in for each badge
  until its verdict arrives
  ([ADR 0037](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0037-deferred-signature-check.md)).
- A lane takes the lowest color no lane in use holds, so lanes side by
  side no longer share one, and colors no longer shift as branches are
  added above
  ([ADR 0040](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0040-lane-colors-by-what-is-in-use.md)).

### Fixed

- Line counts and signature verdicts no longer go missing when they are
  announced before the page listens for them, or when an older read of the
  view answers after a newer one.
- A branch that grows from a line other than the checked-out one forks to
  the right of that line instead of the left
  ([ADR 0020](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0020-lane-principles.md)).
- The graph's thickness tilts smoothly in a long history: only the rows
  near the scroll are drawn thick
  ([ADR 0044](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0044-graph-thickness.md)).
- A count of one reads in the singular in English: "1 commit" over a
  repository and in the drawer, and likewise for unpushed commits,
  uncommitted changes and local-only branches.
- `gitreant doctor` and the check for whether signatures can be verified
  look at the gpg git runs, named by `gpg.program` or found on the `PATH`,
  rather than whichever `gpg` comes first; doctor names it and warns when
  it is Git for Windows' own, which cannot see a GnuPG or Gpg4win keyring.

### Security

- A changed file's menu shows the file in the file manager instead of
  handing it to the default handler, which on Windows ran a `.cmd`, `.exe`
  or similar in a repository. The entry now reads "Reveal in file manager".
  Revealing a repository no longer goes through the default handler either,
  which on macOS ran a folder named like an app, and gitreant no longer
  runs a `gpg.program` named by the repository it was started in
  ([ADR 0078](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0078-show-a-file-run-nothing.md)).
- On Windows the directory holding each server's record and its secret
  gets an access list of its own, granting only the user, SYSTEM and
  Administrators; it inherited whatever the profile granted, which on one
  machine let a sandbox's accounts read the secret
  ([ADR 0077](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0077-private-records-on-windows.md)).
- The server refuses requests addressed to any name but a loopback one,
  which DNS rebinding would need, and state changes from another site's
  page, such as a shutdown sent from any open tab
  ([ADR 0038](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0038-loopback-request-guard.md)).
- Every API request carries a secret the server makes at each start, so
  another account on the same machine can no longer reach the server
  without one
  ([ADR 0063](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0063-request-token.md)).
  The page stays at `http://127.0.0.1:<port>/`, which is what `gitreant`
  and `gitreant list` print, with no secret in it. `gitreant` opens the
  page through a launcher file, its owner's alone, that posts the secret
  to it, so the secret stays off the browser's command line, its address
  bar and its history; a page opened without the secret names
  `gitreant open`, which opens it again
  ([ADR 0076](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0076-post-the-secret.md)).
  With `--no-launcher` the browser is handed the address with the secret
  in it instead; in WSL, or where the launcher file cannot be written, the
  browser is not opened without it
  ([ADR 0072](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0072-no-browser-showing-the-secret.md)).
  The page keeps the secret for its own tab. A service worker or a cached
  response another program left on the port still reads the secret, as can
  a window of its page when gitreant's page opens in a tab that window
  holds; all are accepted
  ([ADR 0073](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0073-page-under-a-path-of-each-start.md),
  [ADR 0079](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0079-accept-the-cache-with-the-service-worker.md)).
- The page reads the event stream with the secret in its header, and the
  server no longer takes the secret from that stream's address, so records of
  the page's requests no longer hold it in an address
  ([ADR 0082](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0082-the-event-stream-carries-the-secret-in-its-header.md)).
- `gitreant` forwards repositories to a running server, reads its list to
  restart it, opens its page, stops it or asks it to re-verify signatures,
  and `gitreant list` or a list of servers to pick from asks a server for
  its repositories or prints its address, only once the server proves it
  holds the secret in its record; a program that took the port after the
  server stopped gets nothing
  ([ADR 0064](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0064-prove-the-secret.md),
  [ADR 0074](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0074-prove-before-stopping.md)).
- The uncommitted diffs no longer show a file reached through a directory
  link or junction, or one that resolves into a `.git` directory or file or
  into the repository's git directory; it is shown as binary. Such a path,
  a junction to `.git` for one, showed `.git/config` with any credentials
  in its remote URLs
  ([ADR 0068](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0068-read-only-changed-paths.md)).
- A file opens with the default handler or an editor only when it lies in
  the working tree: one reached through a directory link or junction, a
  link out of the tree, or a path into `.git` no longer opens. The check
  read only the path's text, so such a path opened a file outside the
  repository or the repository's configuration
  ([ADR 0070](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0070-open-in-working-tree.md)).

## [0.3.0] - 2026-10-21

### Added

- Hovering a branch badge fades the rows its tip cannot reach
  ([#17](https://github.com/ShortArrow/gitreant/issues/17)).
- Each submodule graph collapses to a narrow strip with its name, giving
  the commit rows their width back; the choice is kept per repository
  ([#18](https://github.com/ShortArrow/gitreant/issues/18)).
- The commit menu, on a row or a graph node, copies the full commit id and,
  when the origin is on github.com or gitlab.com, copies or opens the
  commit's web page
  ([#15](https://github.com/ShortArrow/gitreant/issues/15)).
- Each release carries Debian packages for amd64 and arm64, and a
  `SHA256SUMS` listing every release asset
  ([ADR 0034](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0034-debian-packages.md)).

### Changed

- "Diff all" is a toggle: pressed while every file's diff is open, it closes
  the diff and brings the graph back
  ([#19](https://github.com/ShortArrow/gitreant/issues/19)).
- A submodule graph's nodes behave like the main graph's: hovering shows the
  commit's hash, and the context menu copies its id and its web page on the
  submodule's own origin. The dashed pointer links no longer cover the node
  they end on.

### Fixed

- Commit diffs and untracked files follow the `diff` attribute of
  `.gitattributes`, as `git diff` does: `-diff` and `binary` show as binary
  with no line counts, and `diff` shows as text
  ([ADR 0033](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0033-diff-attribute.md)).
- The arm64 Linux binary starts on glibc 2.35 and later, Debian 12 and
  Raspberry Pi OS bookworm included; it needed glibc 2.39.

## [0.2.3] - 2026-10-09

### Fixed

- The Windows executables link the C runtime statically, so they start on
  a Windows without the Visual C++ Redistributable. Before, they failed
  with exit code 0xC0000135 and printed nothing
  ([ADR 0032](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0032-static-crt-on-windows.md)).

## [0.2.2] - 2026-10-04

### Fixed

- `gitreant` with no arguments outside any git repository prints the usage
  and exits with success, as `--help` does, instead of failing with
  "server exited during startup". Naming a path that is not a repository
  still fails.

### Changed

- Releases check that the tag is on `main`, names the version in
  `Cargo.toml` and has a section here; a prerelease tag (`vX.Y.Z-rc.N`)
  rehearses the pipeline without publishing to crates.io, and publishing
  waits for approval in the `release` environment
  ([ADR 0030](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0030-release-safeguards.md)).
- Release notes come from this changelog instead of being generated.

### Added

- A security policy ([SECURITY.md](https://github.com/ShortArrow/gitreant/blob/main/.github/SECURITY.md)).

## [0.2.1] - 2026-10-01

### Fixed

- Line-ending-only changes are now visible. Before, a file whose lines
  changed only from LF to CRLF (or back) listed every line as removed and
  re-added with identical text. Now:
  - where a removed and an added line differ only in their ending, the
    ending is drawn at the end of both lines (`␍␊` or `␊`), highlighted;
  - a file whose only change is its line endings carries a "Line endings
    only" label in the file list;
  - the diff header names the direction (`LF → CRLF` and so on).

  See [ADR 0029](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0029-line-ending-changes.md).

### Changed

- Commit line counts now count lines whose ending changed, matching
  `git diff`. Counts for files with CRLF content can differ from 0.2.0.

### Known limitations

- `.gitattributes` `binary` / `-diff` is not respected: git shows such
  files as binary, while gitreant counts and diffs them as text.
- Adding or removing the final newline shows identical `-x` / `+x` lines
  (git's "\ No newline at end of file" marker is dropped), and only the
  working-tree side labels it "Line endings only"; the commit side does not.
- A lone CR at the end of a line (old Mac endings) is called CRLF, and in
  `a\r\r\n`-style input a CR can reach copied text.
- Mixed-direction conversions (some lines LF → CRLF, others CRLF → LF) get
  the label and the marks but no direction in the diff header.

## [0.2.0] - 2026-10-01

### Added

- Uncommitted changes show as a dashed row above HEAD, with their files and
  diffs against HEAD ([ADR 0027](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0027-uncommitted-changes-row.md)).
- Linked `git worktree` checkouts nest under their repository in the
  drawer, and a branch checked out in another worktree carries a mark on
  its badge ([ADR 0028](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0028-worktrees.md)).
- `--app` opens gitreant in a window without an address bar, through a
  Chromium-based browser's app mode
  ([ADR 0026](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0026-app-mode-window.md)).
- The treant icon: the favicon (a multi-size `.ico`), the Windows
  executable's icon and the README logo.
- Builds for Windows on ARM, Raspberry Pi class Linux (aarch64) and Termux
  (aarch64 Android).
- Graph nodes open the commit menu and show their hash on hover.
- The commit details copy their metadata on click, and a setting chooses
  the timestamp format ([ADR 0025](https://github.com/ShortArrow/gitreant/blob/main/docs/adr/0025-timestamp-rendering.md)).

### Fixed

- Dragging a dashed link keeps the point the cursor grabbed.
- The details pane no longer shifts when a commit has no message body.
- Repository rows in the drawer are reachable as buttons.

## [0.1.0] - 2026-07-26

The first release.

[Unreleased]: https://github.com/ShortArrow/gitreant/compare/v0.4.0...HEAD
[0.4.0]: https://github.com/ShortArrow/gitreant/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/ShortArrow/gitreant/compare/v0.2.3...v0.3.0
[0.2.3]: https://github.com/ShortArrow/gitreant/compare/v0.2.2...v0.2.3
[0.2.2]: https://github.com/ShortArrow/gitreant/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/ShortArrow/gitreant/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/ShortArrow/gitreant/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/ShortArrow/gitreant/releases/tag/v0.1.0
