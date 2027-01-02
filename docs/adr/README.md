# Architecture Decision Records

Design decisions of gitreant. Each ADR is frozen at decision time; a
change supersedes it with a new ADR.

The Japanese editions (`NNNN-slug.jp.md`, indexed in `README.jp.md`)
are canonical; the files below are their English translations.

| ADR | Title | Status |
| --- | ----- | ------ |
| [0001](0001-architecture.md) | gitreant architecture | Accepted |
| [0002](0002-detach-by-default.md) | Detach from the terminal by default | Accepted |
| [0003](0003-edge-routing.md) | Route lane-crossing edges as a one-row curve plus a vertical run | Accepted |
| [0004](0004-readme-screenshots.md) | Generate README screenshots from declarative fixtures | Accepted |
| [0005](0005-commit-detail-on-demand.md) | Fetch commit details on demand | Accepted |
| [0006](0006-file-diff-on-demand.md) | Fetch file diffs one file at a time, on demand | Accepted |
| [0007](0007-fetch-via-git-cli.md) | Delegate remote fetch to the git CLI | Accepted |
| [0008](0008-split-diff-client-side.md) | Build the side-by-side diff by parsing unified text client-side | Accepted |
| [0009](0009-command-log.md) | Record executed external commands in a ring buffer shown in the UI | Accepted |
| [0010](0010-no-browser-on-forward.md) | Do not open a browser when forwarding to a running server | Accepted |
| [0011](0011-signature-verification.md) | Delegate signature verification to the git/gpg CLI and cache verdicts | Accepted |
| [0012](0012-user-action-log.md) | Record user actions client-side and merge them into the log | Accepted |
| [0013](0013-pr-links-via-gh.md) | Fetch PR data lazily through the gh CLI with a TTL cache | Accepted |
| [0014](0014-branch-operations.md) | Run branch operations from badge context menus via the git CLI | Accepted |
| [0015](0015-client-settings.md) | Store client settings in localStorage, starting with button styles | Accepted |
| [0016](0016-octicons.md) | Adopt Octicons for the icon set | Accepted |
| [0017](0017-primer-design-direction.md) | Follow GitHub Primer when a UI design decision is unclear | Accepted |
| [0018](0018-squash-merge-links.md) | Draw squash-merge links from gh merged-PR data | Accepted |
| [0019](0019-i18n.md) | Hand-rolled typed dictionaries for i18n, language switched in settings | Accepted |
| [0020](0020-lane-principles.md) | Lane assignment: HEAD pins the straight leftmost line, forks go right, merges come from the right | Accepted |
| [0021](0021-tag-operations.md) | Tag operations also delegate to the git CLI, from row and badge menus | Accepted |
| [0022](0022-pane-split.md) | Pane splitting targets repository comparison, two side-by-side panes first | Accepted |
| [0023](0023-progressive-loading.md) | Stage loading: instant list, parallel repositories, paged rows | Accepted |
| [0024](0024-quality-and-responsibility.md) | Three-stage quality gates and a four-pillar responsibility scope | Accepted |
| [0025](0025-timestamp-rendering.md) | One client setting governs every timestamp, absolute time stays in the tooltip | Accepted |
| [0026](0026-app-mode-window.md) | Open a dedicated window via the browser's app mode, not a native GUI | Accepted |
| [0027](0027-uncommitted-changes-row.md) | Show uncommitted changes as a synthetic row above HEAD | Accepted |
| [0028](0028-worktrees.md) | Handle git worktrees by nesting them in the drawer and marking their branches | Accepted |
| [0029](0029-line-ending-changes.md) | Show line-ending changes with a mark at the line end and a label on the file | Accepted |
| [0030](0030-release-safeguards.md) | Check the tag, take notes from the changelog, and approve publishing | Accepted |
| [0031](0031-wording-only-changes.md) | Exempt a one-language rewording from the bilingual check by a commit mark | Accepted |
| [0032](0032-static-crt-on-windows.md) | Link the C runtime statically on Windows | Accepted |
| [0033](0033-diff-attribute.md) | Decide binary diffs by the diff attribute, as git diff does | Accepted |
| [0034](0034-debian-packages.md) | Ship Debian packages for the shared APT registry | Accepted |
| [0035](0035-graph-node-navigation.md) | Navigate, compare and check out from graph nodes | Accepted |
| [0036](0036-stash-node.md) | Draw a stash apart from the line it sits on | Accepted |
| [0037](0037-deferred-signature-check.md) | Show the graph first and check signatures after it | Accepted |
| [0038](0038-loopback-request-guard.md) | Answer only requests addressed to the loopback server from its own page | Accepted |
| [0039](0039-server-records.md) | Keep a record of each running server and let the CLI find it | Accepted |
| [0040](0040-lane-colors-by-what-is-in-use.md) | Choose a lane's color by the lanes in use | Accepted |
| [0041](0041-diff-stats-per-commit.md) | Show how many lines each commit adds and deletes | Accepted |
| [0042](0042-terrain-mode.md) | Show the history as terrain, raised by lines added and deleted | Superseded by 0044 |
| [0043](0043-cumulative-chart.md) | Chart the lines added and deleted, summed over time | Accepted |
| [0044](0044-graph-thickness.md) | Give the rows' graph a thickness of the lines each commit changed | Accepted |
| [0045](0045-tilt-thickness.md) | Tilt the graph's thickness by dragging its background | Accepted |
| [0046](0046-line-count-bars.md) | Draw a row's line counts as bars | Accepted |
| [0047](0047-net-candles.md) | Add candles and each period's lines to the chart of lines over time | Accepted |
| [0048](0048-chart-commits-under-cursor.md) | List the commits under the cursor of the chart of lines over time | Accepted |
| [0049](0049-chart-timeframe.md) | Choose the timeframe of the candles and bars | Accepted |
| [0050](0050-calendar.md) | A calendar of the history under the rows | Accepted |
| [0051](0051-chart-range.md) | Narrow the chart's range, and cut it by quarter or year | Accepted |
| [0052](0052-line-counts-off.md) | Let the rows leave out their line counts | Accepted |
| [0053](0053-binary-files-in-the-list.md) | Name binary files in the changed-files list | Accepted |
| [0054](0054-filter-nested-rows.md) | Let the drawer filter find nested rows | Accepted |
| [0055](0055-drawer-add-panel.md) | Add a repository from a button in the drawer's head | Accepted |
| [0056](0056-week-start.md) | Choose the day a week starts on | Accepted |
| [0057](0057-segmented-button-style.md) | Let the calendar's shading buttons follow the button style | Accepted |
| [0058](0058-thickness-depth-order.md) | Order the thickness by depth, the added side in front | Accepted |
| [0059](0059-thickness-outline-setting.md) | Make the thickness's outline a setting, off by default | Accepted |
| [0060](0060-add-row.md) | Add a repository from a row at the end of the list | Accepted |
| [0061](0061-diff-context.md) | Read more of a file around its diff | Accepted |
| [0062](0062-open-with-editors.md) | Open a file with an editor from a list the user keeps | Accepted |
| [0063](0063-request-token.md) | Require a secret made at each start on every API request | Accepted |
| [0064](0064-prove-the-secret.md) | Trust a running server only once it proves it holds the secret | Accepted |
| [0065](0065-thickness-joint-outline.md) | Outline a lane's two sides as one shape | Accepted |
| [0066](0066-growing-background-batches.md) | Start background batches small and double them | Accepted |
| [0067](0067-commit-body-on-hover.md) | Show a commit's message body when the pointer rests on its row | Accepted |
| [0068](0068-read-only-changed-paths.md) | Read the working tree only at a path the uncommitted changes list | Accepted |
| [0069](0069-committed-read-limit.md) | Read a committed file under the working tree's size limit | Accepted |
| [0070](0070-open-in-working-tree.md) | Open only a file that lies in the working tree | Accepted |
| [0071](0071-other-accounts-in-scope.md) | Defend the server against other accounts on its machine | Accepted |
| [0072](0072-no-browser-showing-the-secret.md) | Open no browser that would show the secret to other accounts | Accepted |
| [0073](0073-page-under-a-path-of-each-start.md) | Open the page under a path of each start, and accept what a page left running | Accepted |
| [0074](0074-prove-before-stopping.md) | Prove the secret before stopping a server or re-verifying its signatures | Accepted |
| [0075](0075-prove-before-opening.md) | Prove the server again just before handing out its page | Superseded by 0080 |
| [0076](0076-post-the-secret.md) | Hand the secret over in a POST, at a fixed address | Accepted |
| [0077](0077-private-records-on-windows.md) | Give the server records an access list of their own on Windows | Accepted |
| [0078](0078-show-a-file-run-nothing.md) | Show a changed file in the file manager, and run nothing | Accepted |
| [0079](0079-accept-the-cache-with-the-service-worker.md) | Accept what another account's page leaves in the cache, as its service worker is | Accepted |
| [0080](0080-prove-once-before-forwarding.md) | Prove the server once when forwarding to it | Accepted |
| [0081](0081-a-person-accepts-each-release.md) | A person accepts each release | Accepted |
| [0082](0082-the-event-stream-carries-the-secret-in-its-header.md) | The event stream carries the secret in its header | Accepted |
| [0083](0083-batches-carry-what-they-settled.md) | A background batch carries what it settled | Accepted |
| [0084](0084-say-when-the-server-finds-no-git.md) | Say when the server finds no git | Accepted |
| [0085](0085-compare-a-commit-with-its-base.md) | Compare a commit with its base from where it parts from it | Accepted |
| [0086](0086-chart-and-calendar-count-one-branch.md) | The chart and the calendar count one branch's commits | Accepted |
| [0087](0087-final-newline-in-words.md) | Show a missing final newline in words on the line | Accepted |
