# Contributing to gitreant

## Development setup

Requirements: Rust (stable), Node.js + pnpm, and on Linux the Wayland
client headers (`libwayland-dev` on Debian and Ubuntu).

```console
$ cargo run -- .            # backend (:4000)
$ cd frontend && pnpm dev   # frontend (Vite, proxies /api to :4000)
```

Every API request carries the server's secret (ADR 0063), which the page
also takes from a `#token=…` fragment: open the Vite page with the
`token` of the backend's record as that fragment: `<port>.json` in
`servers` under `GITREANT_STATE_DIR`, else in `gitreant/servers` under the
state directory
(`%LOCALAPPDATA%` on Windows, `~/Library/Caches` on macOS,
`$XDG_RUNTIME_DIR` or the XDG state directory elsewhere).

A release binary with the frontend embedded:

```console
$ make build     # build the frontend and embed it into a release binary
$ ./target/release/gitreant
```

The pnpm version this project runs is declared once, in
`frontend/package.json` — `packageManager` for CI, and `devEngines` for the
version managers that read it. Whatever provisions your pnpm (mise, Corepack,
a manual install), take the version from there; CI reads the same field
rather than carrying its own copy.

## Architecture

Single binary. Backend in Rust (`axum`), frontend in TypeScript (React + Vite).

```
main (CLI) ──▶ server (axum) ──▶ app (session) ──▶ domain (graph layout)
                                       └──────────▶ git (gix adapter)
```

- **domain**: pure function that assigns lanes (columns) and colors to a
  commit list. No external I/O.
- **git**: adapter that reads repositories with `gix` (gitoxide, pure Rust)
  and converts them into a topologically ordered commit list.
- **app**: manages the set of displayed repositories and composes layout
  results with metadata into JSON views.
- **server**: REST + SSE endpoints, SPA serving via `rust-embed`, and
  single-instance detection over loopback.
- **frontend**: receives lane-precomputed JSON and draws the graph with
  hand-rolled SVG.

The modules are exposed through `src/lib.rs` only for the integration tests.
The library is not a public API, so its items can change in any release;
the version number tracks the command-line interface.

## API

The `/api/*` routes are defined in one place — the `router()` function in
`src/server/api.rs`. Read it there rather than a table here, which only
duplicates the code and drifts out of date. Conventions across the routes:
a repository is addressed by its `id` (its canonical path), request and
response bodies are JSON, and `/api/events` is a Server-Sent Events stream.

## Tests

```console
$ cargo test                    # Rust: domain / git / server
$ cd frontend && pnpm test:unit # Vitest: pure frontend functions
$ cd frontend && pnpm test:e2e  # Playwright E2E (generates fixtures, starts server)
$ cd frontend && pnpm test:storybook  # Playwright against the built Storybook
```

- `domain`: unit tests for lane assignment (empty, linear, branch/merge,
  freed-lane reuse).
- `git`: characterization tests against generated real repositories
  (graph reading and single-commit details with file changes).
- `server`: ping / add / remove / dedup / shutdown / 404 fallback over a real
  socket.
- `detach`: runs the real binary to verify detach-by-default, `--shutdown`,
  `restart` (same repositories come back up), and single-instance forwarding.
- `unit` (Vitest): pure frontend functions — unified-diff parsing, file-tree
  building, edge paths, theme resolution, width clamping.
- `e2e` (Playwright): drawer listing, tab open/close, graph rendering
  (nodes/lanes), commit details and diffs, SSE live updates, fetch, and
  repository add/remove in a real browser. Fixture repository generation and
  server startup are handled by `frontend/e2e/global-setup.ts`.
- `storybook` (Playwright): opens the output of `pnpm build-storybook`,
  checks that RepoCard's controls list the props docgen extracted, and
  renders every story, failing on a console error or a request to `/api`.

A test that passes shows only that it agrees with the code as it is.
`tests/breaks.txt` lists one-place breaks of the code, each with the test
that must fail on it, and `.github/scripts/check-breaks.sh` applies them
one at a time and reports every break no test caught:

```console
$ bash .github/scripts/check-breaks.sh           # every break
$ bash .github/scripts/check-breaks.sh tests/breaks.txt origin  # those naming "origin"
```

It rebuilds for every break, so CI runs it on one runner only. A new
test that pins a line gets a record there.

A test that automates a row of docs/ACCEPTANCE.md says Given, When, Then in
its doc comment and names the row there with a line of the form
`/// docs/ACCEPTANCE.md: the row's Do text`. The row names the test in its
`Automated test` column. The third columns of
docs/ACCEPTANCE.md and docs/ACCEPTANCE.jp.md must have, row for row, the
same named test, or a mark in both rows; either mark text counts. A row
without a named test carries the mark (`no test named` or `テスト名なし`).
The mark says only that no test is named in that cell; other tests, such as
the browser tests, may still cover the step.
.github/scripts/check-acceptance-tests.sh fails CI when the third columns
of the two files do not match row for row as described above, when a row
has neither a named test nor the mark, or when a row and a test do not
agree. It also fails when a row naming a test has the same Do text as
another row of the same file.

When each layer must be green — and what gitreant does and does not take
responsibility for — is defined in [QUALITY.md](QUALITY.md).

## CI

`.github/workflows/ci.yml` runs:

- **scope**: answers whether the change needs the jobs that build and test
  the program, using `.github/scripts/needs-build.sh`. When every file a pull
  request or a push to `main` changes is a document, the jobs `rust`,
  `rustfmt`, `rust-version`, `android`, `deb`, `web`, `e2e` and `breaks` are
  skipped.
  The documents are `README.md`, `CHANGELOG.md`, `.github/SECURITY.md`,
  Markdown files directly in `docs/`, and PNG, SVG, JPG, JPEG, GIF or WebP
  files directly in `docs/images/`. The decision records in `docs/adr/` are
  not documents here because `tests/docs.rs` reads them. When the changed files
  cannot be listed, the jobs run. A push to `main` is compared with the push
  before it, so its run is never cancelled by a later push
- **rust**: `cargo build` + `cargo test` on Linux / macOS / Windows
- **rustfmt**: `cargo fmt --check`; run `cargo fmt` before committing Rust
- **web**: frontend `pnpm peers check`, `pnpm build` (includes type check),
  `pnpm build-storybook` and `pnpm test:storybook`
- **e2e**: Playwright E2E on Ubuntu
- **docs-tandem**: bilingual documents update together — when both `X.jp.md`
  and `X.md` exist, or `README.md` and `docs/README.jp.md`, a change to one
  side must change the other in the same push
  (`.github/scripts/check-docs-tandem.sh`); a change that only re-breaks
  lines is exempt, since Japanese paragraphs are kept on one line (a break
  inside one renders as a stray space), and so is a file changed only by
  commits marked `[wording-only]` in their message, for rewording one
  language without changing what it says (`[jp-only]` and `[en-only]` do the
  same for one named side)
  ([ADR 0031](adr/0031-wording-only-changes.md)). Structural consistency of
  the ADR indexes (same ADR set, matching slugs, honest links) is a regular
  `cargo test` (`tests/docs.rs`); Japanese is canonical and English bodies
  may be pre-linked before they exist.
- **editorconfig**: every tracked text file keeps the charset, line endings,
  final newline, trailing whitespace and indent style its `.editorconfig`
  sections give it (`.github/scripts/check-editorconfig.sh`); indent size is
  not checked

The Linux build installs `libwayland-dev` because `rfd` links against the
system libwayland.

## Storybook

```console
$ cd frontend
$ pnpm storybook          # dev server (:6006)
$ pnpm build-storybook    # static build
```

`Drawer` (list / collapsed / empty) and `RepoCard` (merge history / linear /
read error) can be checked in isolation with mock data.

## README screenshots

```console
$ cd frontend
$ pnpm screenshot    # regenerates docs/images/screenshot-{dark,light}.png
```

The screenshots are taken from fixture repositories described declaratively in
`frontend/screenshot/scenario.ts` — edit its branch/commit/merge steps to
change the graph topology shown in the README, then regenerate.

## App icon

```console
$ cd frontend
$ pnpm icon    # regenerates public/{favicon.ico,favicon.svg,icon.svg,icon-512.png}
```

The master is the Inkscape file `frontend/icon/gitreant.svg`. It carries
three drawings of the treant, one top-level layer each, drawn for the size
they are meant for: "512px main" (128px and up), "64px faceup" (24-64px)
and "16px outline" (16-20px). `pnpm icon` strips the editor metadata, gives
the main and faceup frames a white outline one pixel wide at the target
size (the 16px glyph draws its own), and renders `icon-512.png` and
`favicon.ico` when Inkscape is installed, otherwise the committed ones
stay. `favicon.ico` holds one frame per size from 16 to 256px, each from
the drawing made for it, so browsers pick the frame they need; `favicon.svg`
(faceup) covers other sizes and `icon.svg` (main) is the README logo. Vite
copies `public/` into `dist`, so the binary serves the icons at the site
root, and on Windows `build.rs` embeds the same `favicon.ico` as the
executable's icon resource through `winresource`.

## Releasing

How a release is guarded is [ADR 0030](adr/0030-release-safeguards.md).

1. Pass the release gate in [QUALITY.md](QUALITY.md): the full E2E suite,
   the `pnpm screenshot` assertions, and a person passing
   [ACCEPTANCE.md](ACCEPTANCE.md).
2. Move the `[Unreleased]` entries of [CHANGELOG.md](../CHANGELOG.md) under
   a `## [X.Y.Z] - YYYY-MM-DD` heading and add its compare link. The
   section becomes the GitHub Release notes as written, so links in it are
   absolute URLs.
3. Bump the version to `X.Y.Z` on `main`, in one commit with the changelog
   section: `version` in `Cargo.toml` and in `frontend/package.json`, and
   the `gitreant` entry in `Cargo.lock` (`cargo update -p gitreant
   --offline`). Every cargo step in the release runs with `--locked`, so a
   stale `Cargo.lock` fails the release before anything is built. CI fails
   while the version in `Cargo.toml` has no changelog section.
4. Optionally rehearse with a prerelease tag (`vX.Y.Z-rc.N`): it runs the
   tests and builds and creates a prerelease GitHub Release with generated
   notes, but never publishes to crates.io. Delete the rehearsal's release
   and tag afterwards (`gh release delete vX.Y.Z-rc.N --cleanup-tag`).
5. Push a signed `vX.Y.Z` tag on `main`. `.github/workflows/release.yml`
   then:
   1. checks that the tag is on `main`, matches `Cargo.toml` and has a
      changelog section;
   2. runs `cargo test --locked` on every platform it ships for;
   3. builds the native binaries with the frontend embedded, builds the
      Debian packages from the Linux ones and installs them with apt in
      containers ([ADR 0034](adr/0034-debian-packages.md)), attests them
      all (SLSA provenance) and attaches them, with a `SHA256SUMS`, to a
      GitHub Release whose notes are the changelog section. The APT
      registry ([ShortArrow/pkg](https://github.com/ShortArrow/pkg)) picks
      the packages up from there within the hour and publishes them once
      its maintainer approves;
   4. waits for approval in the `release` environment, then publishes the
      crate to crates.io via OIDC Trusted Publishing. The published package
      ships the prebuilt `frontend/dist` (see the `include` list in
      Cargo.toml), so `cargo install gitreant` needs no Node.js. Reject the
      approval to hold a release back from crates.io.

One-time setup, outside the repository:

- Create the `release` environment (Settings → Environments) with yourself
  as a required reviewer and a deployment rule admitting only `v*` tags.
- Register this repository, `release.yml` and the `release` environment as
  a Trusted Publisher for the `gitreant` crate on crates.io (Settings →
  Trusted Publishing). No registry token is stored anywhere.

The workflows pin actions to commit SHAs with the release in a trailing
comment. Dependabot (`.github/dependabot.yml`) opens one weekly pull request
that moves both. To update one by hand, take the SHA of the release's tag
(`gh api repos/OWNER/ACTION/commits/vX.Y.Z --jq .sha`) and update the
comment with it.

## Architecture decisions

Design decisions and their rationale are recorded as ADRs under
[adr/](adr/).

## Language

gitreant is developed in public, so what goes to GitHub is in English:
commit messages, pull request descriptions, issues and comments.

The documents with a Japanese version (the README, FEATURES, ROADMAP,
QUALITY, ACCEPTANCE and every ADR) are kept in both languages, and a change to one
changes the other in the same push, which CI checks (see `docs-tandem`
under [CI](#ci)). The README's Japanese version,
[README.jp.md](README.jp.md), lives in this folder rather than beside the
root `README.md`; the check pairs the two by name. Every other document,
this one included, is English only.
