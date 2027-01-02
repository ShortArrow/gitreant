import { execFileSync, type ChildProcess } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import type { FullConfig } from "@playwright/test";
import { atTime, commit, git, initRepo as initRepoAt } from "./git";
import { buildAndServe, serverSecret } from "./server";

const PORT = 4599;

const frontendDir = process.cwd();
const tmpDir = path.join(frontendDir, "e2e", ".tmp");

function initRepo(name: string): string {
  return initRepoAt(path.join(tmpDir, name));
}

/** repoA: a branch that is merged back -> two lanes and a merge node.
 * Carries real file changes and a message body for the detail-pane test.
 * Commit times are pinned: on fast machines several commits land in the same
 * second otherwise, and timestamp ties reorder the walk (and thus lanes and
 * colors) differently per platform. */
function makeRepoA(): string {
  const dir = initRepo("repoA");
  const t = 1_700_000_000;
  writeFileSync(path.join(dir, "README.md"), "one\n");
  git(dir, ["add", "."]);
  commit(dir, "root", t);
  writeFileSync(path.join(dir, "README.md"), "one\ntwo\n");
  git(dir, ["add", "."]);
  commit(
    dir,
    "main-1\n\nSecond line of the description\nwraps in the source.\n- first item\n- second item that wraps\n  onto a continuation line\n\n    make loady\n```\ncargo test\n```",
    t + 10,
  );
  git(dir, ["switch", "-c", "feature", "-q"]);
  commit(dir, "feature-1", t + 20);
  git(dir, ["switch", "main", "-q"]);
  mkdirSync(path.join(dir, "src", "lib"), { recursive: true });
  writeFileSync(path.join(dir, "src", "lib", "one.ts"), "1\n");
  writeFileSync(path.join(dir, "src", "lib", "two.ts"), "2\n");
  git(dir, ["add", "."]);
  commit(dir, "main-2", t + 30);
  git(
    dir,
    ["merge", "--no-ff", "feature", "-q", "-m", "merge feature"],
    atTime(t + 40),
  );
  git(dir, ["update-ref", "refs/remotes/origin/main", "HEAD"]);
  return dir; // 5 commits
}

/** repoB: a branch that never merges -> two lanes, no merge node.
 * Times pinned for the same determinism reason as repoA. */
function makeRepoB(): string {
  const dir = initRepo("repoB");
  const t = 1_700_000_000;
  commit(dir, "init", t);
  git(dir, ["switch", "-c", "topic", "-q"]);
  commit(dir, "topic-1", t + 10);
  git(dir, ["switch", "main", "-q"]);
  commit(dir, "main-1", t + 20);
  return dir; // 3 commits
}

/** repoC: linear, used by the add/remove test (not served initially). */
function makeRepoC(): string {
  const dir = initRepo("repoC");
  commit(dir, "one");
  commit(dir, "two");
  return dir; // 2 commits
}

/**
 * repoD: a feature merged back only after many commits on main, so the
 * merge-to-parent edge spans many rows (not served initially).
 */
function makeRepoD(): string {
  const dir = initRepo("repoD");
  const t = 1_700_000_000;
  commit(dir, "root", t);
  git(dir, ["switch", "-c", "feature", "-q"]);
  commit(dir, "feature-1", t + 10);
  git(dir, ["switch", "main", "-q"]);
  for (let i = 1; i <= 10; i++) {
    commit(dir, `main-${i}`, t + 10 + i * 10);
  }
  git(
    dir,
    ["merge", "--no-ff", "feature", "-q", "-m", "merge feature"],
    atTime(t + 200),
  );
  return dir; // 13 commits
}

/** repoE: linear with one commit; the reload test commits into it live. */
function makeRepoE(): string {
  const dir = initRepo("repoE");
  commit(dir, "e-1");
  return dir; // 1 commit
}

/** repoF: a clone with a file-transport origin; the fetch test commits into
 * the origin live. Returns both paths. */
function makeRepoF(): { origin: string; clone: string } {
  const origin = initRepo("repoF-origin");
  commit(origin, "f-1");
  // One tag on the origin, one only in the clone: after a fetch the badges
  // must tell them apart.
  git(origin, ["tag", "vremote"]);
  git(tmpDir, ["clone", "-q", "repoF-origin", "repoF"]);
  const clone = path.join(tmpDir, "repoF");
  git(clone, ["config", "commit.gpgsign", "false"]);
  git(clone, ["config", "tag.gpgsign", "false"]);
  git(clone, ["tag", "vlocal"]);
  return { origin, clone }; // 1 commit
}

/** repoG: its only remote is unreachable, so fetching it always fails. */
function makeRepoG(): string {
  const dir = initRepo("repoG");
  commit(dir, "g-1");
  git(dir, ["remote", "add", "origin", "gitreant-missing/remote"]);
  return dir; // 1 commit
}

/** repoH: an unsigned root with a (fake-)signed tip commit. Only the gpgsig
 * header's presence matters — nothing verifies it. */
function makeRepoH(): string {
  const dir = initRepo("repoH");
  commit(dir, "unsigned base");
  const out = (args: string[], input?: string) =>
    execFileSync("git", args, { cwd: dir, input, encoding: "utf8" }).trim();
  const tree = out(["rev-parse", "HEAD^{tree}"]);
  const parent = out(["rev-parse", "HEAD"]);
  const raw =
    `tree ${tree}\nparent ${parent}\n` +
    "author Tester <tester@example.com> 1700000100 +0000\n" +
    "committer Tester <tester@example.com> 1700000100 +0000\n" +
    "gpgsig -----BEGIN PGP SIGNATURE-----\n fake\n -----END PGP SIGNATURE-----\n" +
    "\nsigned tip\n";
  const id = out(
    ["hash-object", "-w", "-t", "commit", "--literally", "--stdin"],
    raw,
  );
  git(dir, ["update-ref", "refs/heads/main", id]);
  return dir; // 2 commits
}

/** repoI: a commit signed with a real throwaway gpg key, so the server's
 * verification marks it Verified. Skipped (null) when gpg is unavailable.
 * The GNUPGHOME set here stays in process.env so the spawned server inherits
 * it and verifies against the same keyring. */
function makeRepoI(): string | null {
  try {
    // Windows can have two gpg flavors on the PATH (native and Git's MSYS
    // build) that disagree about path syntax. Resolve one binary and pin it
    // everywhere: key generation, the signing commit (gpg.program), and the
    // server's later verification (repo-local gpg.program config).
    const gpg = resolveGpg();
    if (process.platform === "win32") {
      gpgconfBin = path.join(path.dirname(gpg), "gpgconf.exe");
    }
    const home = path.join(tmpDir, "gnupg");
    mkdirSync(home, { recursive: true, mode: 0o700 });
    process.env.GNUPGHOME = gpgHomePath(gpg, home);
    execFileSync(
      gpg,
      [
        "--batch",
        "--pinentry-mode",
        "loopback",
        "--passphrase",
        "",
        "--quick-gen-key",
        "Tester <tester@example.com>",
        "ed25519",
        "sign",
        "never",
      ],
      { stdio: ["ignore", "pipe", "pipe"] },
    );

    const dir = initRepo("repoI");
    git(dir, ["config", "gpg.program", gpg]);
    const t = 1_700_000_000;
    commit(dir, "unsigned base", t);
    git(
      dir,
      [
        "-c",
        "user.signingkey=tester@example.com",
        "-c",
        "commit.gpgsign=true",
        "commit",
        "--allow-empty",
        "-q",
        "-m",
        "verified tip",
      ],
      atTime(t + 10),
    );
    return dir; // 2 commits
  } catch (e) {
    // No gpg, or a broken gpg setup: the Verified-badge test just skips.
    const stderr = (e as { stderr?: Buffer }).stderr?.toString() ?? String(e);
    console.warn(`repoI skipped (gpg unavailable?): ${stderr.trim()}`);
    if (process.env.GNUPGHOME) {
      // A half-done setup may have started an agent holding files in .tmp.
      try {
        execFileSync(
          gpgconfBin,
          ["--homedir", process.env.GNUPGHOME, "--kill", "all"],
          { stdio: "ignore" },
        );
      } catch {
        // Best effort.
      }
      delete process.env.GNUPGHOME;
    }
    return null;
  }
}

/** The absolute path of the gpg the PATH resolves to (throws when absent). */
function resolveGpg(): string {
  if (process.platform !== "win32") {
    execFileSync("gpg", ["--version"], { stdio: "ignore" });
    return "gpg";
  }
  return execFileSync("where.exe", ["gpg"], { encoding: "utf8" })
    .split(/\r?\n/)[0]
    .trim();
}

/** GNUPGHOME in the form the resolved gpg understands. Git for Windows ships
 * an MSYS gpg that only takes POSIX paths (/v/...), while a native gpg wants
 * the Windows form. */
function gpgHomePath(gpg: string, home: string): string {
  if (process.platform !== "win32") return home;
  if (/\\usr\\bin\\gpg\.exe$/i.test(gpg)) {
    return `/${home[0].toLowerCase()}${home.slice(2).replaceAll("\\", "/")}`;
  }
  return home.replaceAll("\\", "/");
}

/** repoJ: two diverged branches for the branch-menu (checkout/merge) test,
 * which mutates it — no other test may depend on its state. */
function makeRepoJ(): string {
  const dir = initRepo("repoJ");
  const t = 1_700_000_000;
  commit(dir, "j-1", t);
  git(dir, ["switch", "-c", "topic", "-q"]);
  commit(dir, "t-1", t + 10);
  git(dir, ["switch", "main", "-q"]);
  commit(dir, "j-2", t + 20);
  return dir; // 3 commits
}

/** repoK: a multi-line file change plus a github.com origin URL (never
 * fetched), for the diff line-selection and permalink test. */
function makeRepoK(): string {
  const dir = initRepo("repoK");
  const t = 1_700_000_000;
  writeFileSync(path.join(dir, "list.txt"), "alpha\nbeta\ngamma\n");
  git(dir, ["add", "."]);
  commit(dir, "k-1", t);
  writeFileSync(
    path.join(dir, "list.txt"),
    "alpha\nbeta\ndelta\nepsilon\ngamma\n",
  );
  git(dir, ["add", "."]);
  commit(dir, "k-2", t + 10);
  git(dir, ["remote", "add", "origin", "https://github.com/example/repoK.git"]);
  return dir; // 2 commits
}

/** repoL: a tag and a stash next to a branch, for the badge-kind test. */
function makeRepoL(): string {
  const dir = initRepo("repoL");
  const t = 1_700_000_000;
  writeFileSync(path.join(dir, "note.txt"), "one\n");
  git(dir, ["add", "."]);
  commit(dir, "l-1", t);
  git(dir, ["tag", "v1.0"]);
  writeFileSync(path.join(dir, "note.txt"), "two\n");
  git(dir, ["stash", "push", "-q"], atTime(t + 10));
  return dir;
}

/** repoM: a stash created with `-u`, so the stash commit fans out to both an
 * index and an untracked-files helper parent (three parents) — the internal
 * structure the stash-internals toggle folds away or reveals with dashed
 * links. */
function makeRepoM(): string {
  const dir = initRepo("repoM");
  const t = 1_700_000_000;
  writeFileSync(path.join(dir, "note.txt"), "one\n");
  git(dir, ["add", "."]);
  commit(dir, "m-1", t);
  // A tracked change plus an untracked file, stashed together.
  writeFileSync(path.join(dir, "note.txt"), "two\n");
  writeFileSync(path.join(dir, "scratch.txt"), "wip\n");
  git(dir, ["stash", "push", "-u", "-q"], atTime(t + 10));
  return dir;
}

/** repoN: a commit authored with a GitHub `noreply` email, so the server
 * resolves an avatar URL from the string alone (no network). */
function makeRepoN(): string {
  const dir = initRepo("repoN");
  const t = 1_700_000_000;
  commit(dir, "n-1", t, {
    GIT_AUTHOR_EMAIL: "1+octocat@users.noreply.github.com",
    GIT_COMMITTER_EMAIL: "1+octocat@users.noreply.github.com",
  });
  return dir;
}

/** repoO: a superproject with one submodule, so the drawer can group them.
 * The submodule is added over the file transport (opt-in for recent git).
 * The submodule's clone then names a github.com origin (never fetched) and
 * the superproject has none, so a web page can only come from the
 * submodule's own origin. */
function makeRepoO(): string {
  const child = initRepo("repoO-sub");
  commit(child, "sub-1", 1_700_000_000);
  const parent = initRepo("repoO");
  commit(parent, "o-1", 1_700_000_000);
  git(parent, [
    "-c",
    "protocol.file.allow=always",
    "submodule",
    "add",
    "../repoO-sub",
    "sub",
  ]);
  commit(parent, "add submodule", 1_700_000_010);
  git(path.join(parent, "sub"), [
    "remote",
    "set-url",
    "origin",
    "https://github.com/example/repoO-sub.git",
  ]);
  return parent;
}

/** repoP: a tracked edit and an untracked file left uncommitted, so the
 * graph shows the working tree as a row above HEAD. No test may commit
 * or clean it. */
function makeRepoP(): string {
  const dir = initRepo("repoP");
  const t = 1_700_000_000;
  writeFileSync(path.join(dir, "note.txt"), "one\n");
  git(dir, ["add", "."]);
  commit(dir, "p-1", t);
  commit(dir, "p-2", t + 10);
  writeFileSync(path.join(dir, "note.txt"), "one\ntwo\n");
  writeFileSync(path.join(dir, "scratch.txt"), "wip\n");
  return dir; // 2 commits
}

/** repoQ: a repository with a linked worktree (`git worktree add`) that has
 * a `topic` branch checked out one commit ahead of main. Returns both paths;
 * the worktree is added by the test through the drawer, never directly. */
function makeRepoQ(): { main: string; worktree: string } {
  const main = initRepo("repoQ");
  const t = 1_700_000_000;
  commit(main, "q-1", t);
  const worktree = path.join(tmpDir, "repoQ-wt");
  git(main, ["worktree", "add", "-q", worktree, "-b", "topic"]);
  git(worktree, ["config", "commit.gpgsign", "false"]);
  commit(worktree, "t-1", t + 10);
  return { main, worktree };
}

/** repoR: line-ending conversions, committed and uncommitted. "convert"
 * turns eol.txt from LF to CRLF, takes the final newline off last.md, edits
 * text.txt and adds the binary data.bin; the working tree then converts
 * text.txt as well, puts the final newline back in last.md, and leaves the
 * binary blob.bin untracked. Endings stay byte-exact (no autocrlf). */
function makeRepoR(): string {
  const dir = initRepo("repoR");
  git(dir, ["config", "core.autocrlf", "false"]);
  const t = 1_700_000_000;
  writeFileSync(path.join(dir, "eol.txt"), "one\ntwo\n");
  writeFileSync(path.join(dir, "text.txt"), "one\n");
  writeFileSync(path.join(dir, "last.md"), "one\ntwo\n");
  git(dir, ["add", "."]);
  commit(dir, "r-1", t);
  writeFileSync(path.join(dir, "eol.txt"), "one\r\ntwo\r\n");
  writeFileSync(path.join(dir, "text.txt"), "one\ntwo\n");
  writeFileSync(path.join(dir, "last.md"), "one\ntwo");
  writeFileSync(path.join(dir, "data.bin"), Buffer.from([0, 1, 2, 3]));
  git(dir, ["add", "."]);
  commit(dir, "convert", t + 10);
  writeFileSync(path.join(dir, "text.txt"), "one\r\ntwo\r\n");
  writeFileSync(path.join(dir, "last.md"), "one\ntwo\n");
  writeFileSync(path.join(dir, "blob.bin"), Buffer.from([0, 9, 9, 9]));
  return dir; // 2 commits, text.txt converted in the working tree
}

/** repoS: a superproject whose submodule sits two levels down, so
 * `.gitmodules` names its path with a `/`. */
function makeRepoS(): string {
  const child = initRepo("repoS-deep");
  commit(child, "deep-1", 1_700_000_000);
  const parent = initRepo("repoS");
  commit(parent, "s-1", 1_700_000_000);
  git(parent, [
    "-c",
    "protocol.file.allow=always",
    "submodule",
    "add",
    "../repoS-deep",
    "libs/deep",
  ]);
  commit(parent, "add submodule", 1_700_000_010);
  return parent;
}

/** repoT: a 60-line file whose 30th line "t-2" changes, so its diff hides
 * unchanged lines above and below the one hunk. */
function makeRepoT(): string {
  const dir = initRepo("repoT");
  const lines = Array.from({ length: 60 }, (_, i) => `line ${i + 1}`);
  writeFileSync(path.join(dir, "long.txt"), lines.join("\n") + "\n");
  git(dir, ["add", "."]);
  commit(dir, "t-1", 1_700_000_000);
  lines[29] = "line 30, changed";
  writeFileSync(path.join(dir, "long.txt"), lines.join("\n") + "\n");
  git(dir, ["add", "."]);
  commit(dir, "t-2", 1_700_000_010);
  return dir;
}

/** repoU: one commit of three lines, counted only by the test that adds it,
 * so its count is not already known when the test reads it. */
function makeRepoU(): string {
  const dir = initRepo("repoU");
  writeFileSync(path.join(dir, "u.txt"), "1\n2\n3\n");
  git(dir, ["add", "."]);
  commit(dir, "u-1", 1_700_000_000);
  return dir;
}

/** repoV: like repoU, for the test of a view answered late. */
function makeRepoV(): string {
  const dir = initRepo("repoV");
  writeFileSync(path.join(dir, "v.txt"), "1\n2\n");
  git(dir, ["add", "."]);
  commit(dir, "v-1", 1_700_000_000);
  return dir;
}

/** repoW: a history longer than the pane, each commit adding one line. */
function makeRepoW(): string {
  return makeLinearRepo("repoW", "w");
}

/** repoX: a history counted in several batches, no other test reads. */
function makeRepoX(): string {
  return makeLinearRepo("repoX", "x");
}

/** A repository `name` of 150 commits summarised `<prefix>-1` and on,
 * each adding one line, built in one fast-import so they stay quick to
 * make. */
function makeLinearRepo(name: string, prefix: string): string {
  const dir = initRepo(name);
  const data = (text: string) => `data ${Buffer.byteLength(text)}\n${text}\n`;
  let stream = "";
  let content = "";
  for (let i = 1; i <= 150; i++) {
    content += `${i}\n`;
    stream +=
      "commit refs/heads/main\n" +
      `committer Tester <tester@example.com> ${1_700_000_000 + i} +0000\n` +
      data(`${prefix}-${i}`) +
      `M 100644 inline ${prefix}.txt\n` +
      data(content);
  }
  execFileSync("git", ["fast-import", "--quiet"], { cwd: dir, input: stream });
  git(dir, ["checkout", "-q", "main"]);
  return dir;
}

/** repoY: four years of history, a commit a week, each adding one line,
 * for the calendar reaching back page by page. */
function makeRepoY(): string {
  const dir = initRepo("repoY");
  const data = (text: string) => `data ${Buffer.byteLength(text)}\n${text}\n`;
  let stream = "";
  let content = "";
  for (let i = 1; i <= 208; i++) {
    content += `${i}\n`;
    stream +=
      "commit refs/heads/main\n" +
      `committer Tester <tester@example.com> ${1_600_000_000 + i * 7 * 86_400} +0000\n` +
      data(`y-${i}`) +
      "M 100644 inline y.txt\n" +
      data(content);
  }
  execFileSync("git", ["fast-import", "--quiet"], { cwd: dir, input: stream });
  git(dir, ["checkout", "-q", "main"]);
  return dir;
}

/** repoZ: one lane whose second commit both adds and deletes lines, so
 * the lane has a thickness on both sides, for the outline test. */
function makeRepoZ(): string {
  const dir = initRepo("repoZ");
  const t = 1_700_000_000;
  writeFileSync(path.join(dir, "z.txt"), "one\ntwo\nthree\n");
  git(dir, ["add", "."]);
  commit(dir, "z-1", t);
  writeFileSync(path.join(dir, "z.txt"), "one\nfour\nfive\n");
  git(dir, ["add", "."]);
  commit(dir, "z-2", t + 10);
  return dir;
}

/** Set by makeRepoI; the teardown must talk to the same gpg installation. */
let gpgconfBin = "gpgconf";

let server: ChildProcess | undefined;

export default async function globalSetup(_config: FullConfig) {
  // Fresh fixtures every run.
  rmSync(tmpDir, { recursive: true, force: true });
  mkdirSync(tmpDir, { recursive: true });

  const repoA = makeRepoA();
  const repoB = makeRepoB();
  const repoC = makeRepoC();
  const repoD = makeRepoD();
  const repoE = makeRepoE();
  const repoF = makeRepoF();
  const repoG = makeRepoG();
  const repoH = makeRepoH();
  const repoI = makeRepoI();
  const repoJ = makeRepoJ();
  const repoK = makeRepoK();
  const repoL = makeRepoL();
  const repoM = makeRepoM();
  const repoN = makeRepoN();
  const repoO = makeRepoO();
  const repoP = makeRepoP();
  const repoQ = makeRepoQ();
  const repoR = makeRepoR();
  const repoS = makeRepoS();
  const repoT = makeRepoT();
  const repoU = makeRepoU();
  const repoV = makeRepoV();
  const repoW = makeRepoW();
  const repoX = makeRepoX();
  const repoY = makeRepoY();
  const repoZ = makeRepoZ();

  // Serve repoA and repoB; repoC..H are added by tests.
  server = await buildAndServe(PORT, [repoA, repoB]);
  const secret = serverSecret(PORT);

  // Expose the extra fixture paths to the specs.
  writeFileSync(
    path.join(tmpDir, "fixtures.json"),
    JSON.stringify(
      {
        repoA,
        repoC,
        repoD,
        repoE,
        repoF: repoF.clone,
        repoFOrigin: repoF.origin,
        repoG,
        repoH,
        repoI,
        repoJ,
        repoK,
        repoL,
        repoM,
        repoN,
        repoO,
        repoP,
        repoQ: repoQ.main,
        repoQWorktree: repoQ.worktree,
        repoR,
        repoS,
        repoT,
        repoU,
        repoV,
        repoW,
        repoX,
        repoY,
        repoZ,
        secret,
      },
      null,
      2,
    ),
  );

  // Returned function runs as global teardown.
  return async () => {
    server?.kill();
    // Stop the throwaway keyring's gpg-agent: it holds socket files inside
    // GNUPGHOME, which would make the next run's cleanup of .tmp fail.
    // Even a failed repoI setup can have started an agent (gen-key succeeds,
    // signing fails), so key off GNUPGHOME alone.
    if (process.env.GNUPGHOME) {
      try {
        execFileSync(
          gpgconfBin,
          ["--homedir", process.env.GNUPGHOME, "--kill", "all"],
          { stdio: "ignore" },
        );
      } catch {
        // Best effort; a lingering agent times out on its own eventually.
      }
    }
  };
}
