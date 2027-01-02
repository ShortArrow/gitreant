//! Characterization test for the git adapter: build a real repository with a
//! branch and a merge, then check the adapter reads it and the layout is sound.

use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

use gitreant::domain::layout;
use gitreant::git::{
    gitlink_updates, merge_base, opens_in_working_tree, read_commit, read_commit_body,
    read_commit_diff, read_file, read_file_diff, read_range_diff, read_repo,
    read_repo_with_progress, read_status, read_submodules, read_uncommitted, read_uncommitted_diff,
    read_uncommitted_diffs, read_worktrees, uncommitted_paths, FileChange, UNCOMMITTED_ID,
};

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "Tester")
        .env("GIT_AUTHOR_EMAIL", "tester@example.com")
        .env("GIT_COMMITTER_NAME", "Tester")
        .env("GIT_COMMITTER_EMAIL", "tester@example.com")
        .status()
        .expect("run git");
    assert!(status.success(), "git {:?} failed", args);
}

/// Commit with a controlled timestamp so ordering is deterministic.
fn commit(dir: &Path, message: &str, epoch: i64) {
    let date = format!("@{epoch} +0000");
    let status = Command::new("git")
        .current_dir(dir)
        .args(["commit", "--allow-empty", "-m", message])
        .env("GIT_AUTHOR_NAME", "Tester")
        .env("GIT_AUTHOR_EMAIL", "tester@example.com")
        .env("GIT_COMMITTER_NAME", "Tester")
        .env("GIT_COMMITTER_EMAIL", "tester@example.com")
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_DATE", &date)
        .status()
        .expect("run git commit");
    assert!(status.success(), "git commit failed");
}

#[test]
fn reading_reports_a_running_commit_count() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    for i in 0..3 {
        commit(dir, &format!("c{i}"), 1000 + i);
    }

    let mut counts = Vec::new();
    let repo = read_repo_with_progress(dir, |n| counts.push(n)).expect("read repo");
    assert_eq!(counts, vec![1, 2, 3]);
    assert_eq!(repo.commits.len(), 3);
}

#[test]
fn the_default_branch_is_the_one_origin_head_names() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    commit(dir, "root", 1000);
    assert_eq!(read_repo(dir).unwrap().default_branch, None);

    git(dir, &["update-ref", "refs/remotes/origin/trunk", "HEAD"]);
    git(
        dir,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/trunk",
        ],
    );
    assert_eq!(
        read_repo(dir).unwrap().default_branch.as_deref(),
        Some("trunk")
    );
}

#[test]
fn the_branch_point_of_a_commit_and_a_branch() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    commit(dir, "root", 1000);
    git(dir, &["switch", "-q", "-c", "topic"]);
    commit(dir, "topic-1", 1005);
    git(dir, &["switch", "-q", "main"]);
    commit(dir, "main-1", 1010);
    let id = |rev: &str| {
        String::from_utf8(
            Command::new("git")
                .current_dir(dir)
                .args(["rev-parse", rev])
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .to_string()
    };

    let point = merge_base(dir, "main", &id("topic")).expect("a branch point");
    assert_eq!(point.id, id("main~1"));
    assert_eq!(point.summary, "root");
    assert_eq!(point.author, "Tester");
    assert_eq!(point.time, 1000);
    assert!(merge_base(dir, "no-such-branch", &id("topic")).is_err());
}

/// Two histories that share no commit have no branch point, and the answer
/// names both commits.
#[test]
fn histories_that_share_no_commit_have_no_branch_point() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    commit(dir, "root", 1000);
    git(dir, &["switch", "-q", "--orphan", "apart"]);
    commit(dir, "apart-root", 1005);
    let main = git_stdout(dir, &["rev-parse", "main"]);
    let apart = git_stdout(dir, &["rev-parse", "apart"]);

    let refusal = merge_base(dir, "main", &apart).expect_err("no branch point");
    assert_eq!(
        refusal,
        format!(
            "no branch point of main and {apart}: Could not find a merge-base between commits {main} and {apart}"
        )
    );
}

#[test]
fn remote_refs_carry_their_remote_name() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();

    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    commit(dir, "root", 1000);
    git(dir, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    // The remote's symbolic HEAD (origin/HEAD -> origin/main) must not
    // surface as a bogus "HEAD" branch badge.
    git(
        dir,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );

    let repo = read_repo(dir).expect("read repo");

    let local = repo
        .refs
        .iter()
        .find(|r| r.name == "main" && r.remote.is_none())
        .expect("local main ref");
    let remote = repo
        .refs
        .iter()
        .find(|r| r.remote.as_deref() == Some("origin"))
        .expect("remote-tracking ref");
    assert_eq!(remote.name, "main");
    assert_eq!(remote.target, local.target);
    assert!(
        !repo.refs.iter().any(|r| r.name == "HEAD"),
        "the remote symbolic HEAD must be excluded"
    );
}

#[test]
fn read_status_counts_uncommitted_unpushed_and_local_branches() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    commit(dir, "root", 1000);
    // An untracked file is an uncommitted change.
    std::fs::write(dir.join("new.txt"), "hi\n").unwrap();
    // A second branch that tracks no upstream.
    git(dir, &["branch", "feature"]);

    let status = read_status(dir);
    assert_eq!(status.dirty, 1, "one untracked file");
    // The drawer counts exactly what the graph's changes row counts, and
    // both list untracked files the way the user's git status does: an
    // untracked directory is one entry under the default setting.
    std::fs::create_dir(dir.join("scratch")).unwrap();
    std::fs::write(dir.join("scratch/a.txt"), "a\n").unwrap();
    std::fs::write(dir.join("scratch/b.txt"), "b\n").unwrap();
    assert_eq!(read_status(dir).dirty, uncommitted_paths(dir).len());
    assert_eq!(read_status(dir).dirty, 2);
    git(dir, &["config", "status.showUntrackedFiles", "all"]);
    assert_eq!(read_status(dir).dirty, 3, "the user's setting is honoured");
    assert_eq!(status.local_branches, 2, "main and feature track nothing");
    // With no remote, every commit is unpushed.
    assert!(status.unpushed >= 1, "the root commit is unpushed");
}

#[test]
fn reads_commit_detail_with_message_body_and_file_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();

    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);

    std::fs::write(dir.join("README.md"), "one\ntwo\n").unwrap();
    git(dir, &["add", "README.md"]);
    commit(dir, "add README", 1000);

    std::fs::write(dir.join("README.md"), "one\nTWO\nthree\n").unwrap();
    std::fs::write(dir.join("notes.txt"), "hello\n").unwrap();
    git(dir, &["add", "README.md", "notes.txt"]);
    commit(
        dir,
        "update README and add notes\n\nExplains why the notes exist.",
        1001,
    );

    let repo = read_repo(dir).expect("read repo");
    let head = &repo.commits[0];
    let root = &repo.commits[1];

    let detail = read_commit(dir, &head.id).expect("read head detail");
    assert_eq!(detail.id, head.id);
    assert!(
        detail.message.contains("Explains why the notes exist."),
        "full message body missing: {:?}",
        detail.message
    );
    assert_eq!(detail.author, "Tester");
    assert_eq!(detail.email, "tester@example.com");
    assert_eq!(detail.parents, vec![root.id.clone()]);

    // README.md modified (1 line replaced + 1 added), notes.txt added.
    let mut files = detail.files.clone();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    assert_eq!(files.len(), 2, "files: {files:?}");
    assert_eq!(files[0].path, "README.md");
    assert_eq!(files[0].status, "M");
    assert_eq!((files[0].additions, files[0].deletions), (2, 1));
    assert_eq!(files[1].path, "notes.txt");
    assert_eq!(files[1].status, "A");
    assert_eq!((files[1].additions, files[1].deletions), (1, 0));

    // The root commit diffs against the empty tree: everything is an addition.
    let detail = read_commit(dir, &root.id).expect("read root detail");
    assert!(detail.parents.is_empty());
    assert_eq!(detail.files.len(), 1);
    assert_eq!(detail.files[0].status, "A");
    assert_eq!(detail.files[0].additions, 2);

    // An unknown id is an error, not a panic.
    assert!(read_commit(dir, "0000000000000000000000000000000000000000").is_err());
}

#[test]
fn reads_a_commit_message_body_without_its_summary() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();

    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    std::fs::write(dir.join("a.txt"), "a\n").unwrap();
    git(dir, &["add", "a.txt"]);
    commit(dir, "summary only", 1000);
    std::fs::write(dir.join("a.txt"), "b\n").unwrap();
    git(dir, &["add", "a.txt"]);
    commit(
        dir,
        "change a\n\nWhy a changed.\n\n- first\n- second\n",
        1001,
    );

    let repo = read_repo(dir).expect("read repo");
    assert_eq!(
        read_commit_body(dir, &repo.commits[0].id).unwrap(),
        "Why a changed.\n\n- first\n- second"
    );
    assert_eq!(read_commit_body(dir, &repo.commits[1].id).unwrap(), "");

    std::fs::write(dir.join("a.txt"), "c\n").unwrap();
    git(dir, &["add", "a.txt"]);
    commit(
        dir,
        "line one\nline two\n\nWhy.\n\nSigned-off-by: Tester <tester@example.com>\n",
        1002,
    );
    let head = &read_repo(dir).expect("read repo").commits[0].id;
    assert_eq!(
        read_commit_body(dir, head).unwrap(),
        "line two\n\nWhy.\n\nSigned-off-by: Tester <tester@example.com>",
        "everything after the first line, as the detail pane splits it"
    );
    assert!(read_commit_body(dir, "0000000000000000000000000000000000000000").is_err());
}

#[test]
fn reads_file_diff_hunks() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();

    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    std::fs::write(dir.join("README.md"), "one\ntwo\n").unwrap();
    git(dir, &["add", "README.md"]);
    commit(dir, "add README", 1000);
    std::fs::write(dir.join("README.md"), "one\nTWO\nthree\n").unwrap();
    git(dir, &["add", "README.md"]);
    commit(dir, "update README", 1001);

    let repo = read_repo(dir).expect("read repo");
    let head = &repo.commits[0].id;
    let root = &repo.commits[1].id;

    // Modification: unified hunks against the first parent.
    let diff = read_file_diff(dir, head, "README.md").expect("head diff");
    assert_eq!(diff.status, "M");
    assert!(!diff.binary);
    assert!(
        diff.text.contains("@@"),
        "hunk header missing: {}",
        diff.text
    );
    assert!(diff.text.contains("-two"), "removal missing: {}", diff.text);
    assert!(
        diff.text.contains("+TWO"),
        "addition missing: {}",
        diff.text
    );
    assert!(diff.text.contains(" one"), "context missing: {}", diff.text);

    // Addition in a root commit: everything is new.
    let diff = read_file_diff(dir, root, "README.md").expect("root diff");
    assert_eq!(diff.status, "A");
    assert!(
        diff.text.contains("+one"),
        "added line missing: {}",
        diff.text
    );

    // A path the commit does not touch is an error, not a panic.
    assert!(read_file_diff(dir, head, "missing.txt").is_err());
}

#[test]
fn file_diff_covers_deletions_and_binary_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();

    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    std::fs::write(dir.join("gone.txt"), "gone\n").unwrap();
    std::fs::write(dir.join("data.bin"), [0u8, 1, 2, 3, 0, 255]).unwrap();
    git(dir, &["add", "."]);
    commit(dir, "root", 1000);
    git(dir, &["rm", "-q", "gone.txt"]);
    std::fs::write(dir.join("data.bin"), [0u8, 9, 9, 9]).unwrap();
    git(dir, &["add", "."]);
    commit(dir, "delete text, change binary", 1001);

    let repo = read_repo(dir).expect("read repo");
    let head = &repo.commits[0].id;

    let deleted = read_file_diff(dir, head, "gone.txt").expect("deletion diff");
    assert_eq!(deleted.status, "D");
    assert!(!deleted.binary);
    assert!(
        deleted.text.contains("-gone"),
        "removal missing: {}",
        deleted.text
    );

    let binary = read_file_diff(dir, head, "data.bin").expect("binary diff");
    assert_eq!(binary.status, "M");
    assert!(binary.binary, "NUL bytes must be detected as binary");
    assert_eq!(binary.text, "", "binary diffs carry no text");
}

/// A repository whose `.gitattributes` decides how each file diffs:
/// `-diff`, the `binary` macro, a driver configured as binary and a
/// `.gitattributes` in a subdirectory make text binary, `diff` makes NUL
/// bytes text, and the rest is detected.
fn repo_with_diff_attributes(dir: &Path) {
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    git(dir, &["config", "diff.pdf.binary", "true"]);
    std::fs::write(
        dir.join(".gitattributes"),
        "*.dat -diff\n*.lock binary\n*.pdf diff=pdf\n*.raw diff\n",
    )
    .unwrap();
    std::fs::create_dir(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub/.gitattributes"), "*.txt -diff\n").unwrap();
    for name in ["a.dat", "b.lock", "c.pdf", "sub/e.txt", "plain.txt"] {
        std::fs::write(dir.join(name), "one\n").unwrap();
    }
    std::fs::write(dir.join("d.raw"), b"one\0\n").unwrap();
    git(dir, &["add", "."]);
    commit(dir, "root", 1000);
    for name in ["a.dat", "b.lock", "c.pdf", "sub/e.txt", "plain.txt"] {
        std::fs::write(dir.join(name), "one\ntwo\n").unwrap();
    }
    std::fs::write(dir.join("d.raw"), b"one\0\ntwo\n").unwrap();
    git(dir, &["add", "."]);
    commit(dir, "change every file", 1001);
}

#[test]
fn commit_diffs_follow_the_diff_attribute() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    repo_with_diff_attributes(dir);
    let head = read_repo(dir).expect("read repo").commits[0].id.clone();

    let files = read_commit(dir, &head).expect("read commit").files;
    let counts: HashMap<String, (usize, usize)> = files
        .iter()
        .map(|f| (f.path.clone(), (f.additions, f.deletions)))
        .collect();
    let listed: HashMap<String, bool> = files.iter().map(|f| (f.path.clone(), f.binary)).collect();
    let binary: HashMap<String, bool> = read_commit_diff(dir, &head)
        .expect("commit diff")
        .into_iter()
        .map(|d| (d.path, d.binary))
        .collect();

    for name in ["a.dat", "b.lock", "c.pdf", "sub/e.txt"] {
        assert_eq!(counts[name], (0, 0), "{name} counts no lines");
        assert!(listed[name], "{name} is listed as binary");
        assert!(binary[name], "{name} diffs as binary");
        assert!(read_file_diff(dir, &head, name).unwrap().binary, "{name}");
    }
    for name in ["plain.txt", "d.raw"] {
        assert_eq!(counts[name], (1, 0), "{name} counts its line");
        assert!(!listed[name], "{name} is listed as text");
        assert!(!binary[name], "{name} diffs as text");
    }
}

#[test]
fn commit_diffs_take_attributes_from_the_working_tree() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    repo_with_diff_attributes(dir);
    let head = read_repo(dir).expect("read repo").commits[0].id.clone();
    std::fs::write(dir.join(".gitattributes"), "plain.txt -diff\n").unwrap();

    let diff = read_file_diff(dir, &head, "plain.txt").expect("diff");
    assert!(diff.binary, "the uncommitted .gitattributes applies");
    let dat = read_file_diff(dir, &head, "a.dat").expect("diff");
    assert!(
        !dat.binary,
        "the committed .gitattributes no longer applies"
    );

    std::fs::remove_dir_all(dir.join("sub")).unwrap();
    let e = read_file_diff(dir, &head, "sub/e.txt").expect("diff");
    assert!(
        !e.binary,
        "a .gitattributes left only in the index is not read"
    );
}

#[test]
fn an_untracked_file_follows_the_diff_attribute() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    repo_with_diff_attributes(dir);
    git(dir, &["config", "status.showUntrackedFiles", "all"]);
    std::fs::write(dir.join("new.dat"), "one\ntwo\n").unwrap();
    std::fs::write(dir.join("new.raw"), b"one\0\n").unwrap();

    let files = read_uncommitted(dir).expect("uncommitted").files;
    let counts = |name: &str| {
        let f = files.iter().find(|f| f.path == name).expect(name);
        (f.additions, f.deletions)
    };
    assert_eq!(counts("new.dat"), (0, 0));
    assert_eq!(counts("new.raw"), (1, 0));
    let listed = |name: &str| files.iter().find(|f| f.path == name).expect(name).binary;
    assert!(listed("new.dat"));
    assert!(!listed("new.raw"));
    assert!(read_uncommitted_diff(dir, "new.dat").unwrap().binary);
    assert!(!read_uncommitted_diff(dir, "new.raw").unwrap().binary);
}

#[test]
fn a_tracked_binary_change_is_listed_as_binary() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    repo_with_diff_attributes(dir);
    std::fs::write(dir.join("a.dat"), "one\ntwo\nthree\n").unwrap();
    std::fs::write(dir.join("plain.txt"), "one\ntwo\nthree\n").unwrap();

    let files = read_uncommitted(dir).expect("uncommitted").files;
    let file = |name: &str| files.iter().find(|f| f.path == name).expect(name);
    assert!(file("a.dat").binary);
    assert_eq!((file("a.dat").additions, file("a.dat").deletions), (0, 0));
    assert!(!file("plain.txt").binary);
    assert_eq!(
        (file("plain.txt").additions, file("plain.txt").deletions),
        (1, 0)
    );
}

#[test]
fn reads_the_whole_commit_diff_at_once() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();

    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    std::fs::write(dir.join("a.txt"), "a\n").unwrap();
    git(dir, &["add", "a.txt"]);
    commit(dir, "root", 1000);
    std::fs::write(dir.join("a.txt"), "A\n").unwrap();
    std::fs::write(dir.join("b.txt"), "b\n").unwrap();
    git(dir, &["add", "a.txt", "b.txt"]);
    commit(dir, "change a, add b", 1001);

    let repo = read_repo(dir).expect("read repo");
    let mut diffs = read_commit_diff(dir, &repo.commits[0].id).expect("whole-commit diff");
    diffs.sort_by(|x, y| x.path.cmp(&y.path));

    assert_eq!(diffs.len(), 2, "diffs: {diffs:?}");
    assert_eq!(
        (diffs[0].path.as_str(), diffs[0].status.as_str()),
        ("a.txt", "M")
    );
    assert!(
        diffs[0].text.contains("-a"),
        "removal missing: {}",
        diffs[0].text
    );
    assert!(
        diffs[0].text.contains("+A"),
        "addition missing: {}",
        diffs[0].text
    );
    assert_eq!(
        (diffs[1].path.as_str(), diffs[1].status.as_str()),
        ("b.txt", "A")
    );
    assert!(
        diffs[1].text.contains("+b"),
        "added line missing: {}",
        diffs[1].text
    );
}

#[test]
fn diffs_two_commits_against_each_other() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    std::fs::write(
        dir.join("a.txt"),
        "one
",
    )
    .unwrap();
    std::fs::write(
        dir.join("gone.txt"),
        "bye
",
    )
    .unwrap();
    std::fs::write(
        dir.join("same.txt"),
        "kept
",
    )
    .unwrap();
    git(dir, &["add", "."]);
    commit(dir, "base", 1000);
    std::fs::write(
        dir.join("a.txt"),
        "one
two
",
    )
    .unwrap();
    git(dir, &["add", "."]);
    commit(dir, "middle", 1001);
    std::fs::remove_file(dir.join("gone.txt")).unwrap();
    std::fs::write(
        dir.join("new.txt"),
        "hi
",
    )
    .unwrap();
    git(dir, &["add", "-A"]);
    commit(dir, "target", 1002);

    let repo = read_repo(dir).expect("read repo");
    let target = &repo.commits[0].id;
    let base = &repo.commits[2].id;

    // Both steps at once, skipping the commit between; unchanged files stay out.
    let diffs: HashMap<String, (String, String)> = read_range_diff(dir, base, target)
        .expect("range diff")
        .into_iter()
        .map(|d| (d.path, (d.status, d.text)))
        .collect();
    assert_eq!(diffs.len(), 3, "{diffs:?}");
    assert_eq!(diffs["a.txt"].0, "M");
    assert!(diffs["a.txt"].1.contains("+two"), "{:?}", diffs["a.txt"]);
    assert_eq!(diffs["gone.txt"].0, "D");
    assert_eq!(diffs["new.txt"].0, "A");

    // Swapped, the same changes run the other way.
    let reversed = read_range_diff(dir, target, base).expect("reversed");
    let gone = reversed.iter().find(|d| d.path == "gone.txt").unwrap();
    assert_eq!(gone.status, "A");

    assert!(read_range_diff(dir, base, "0000000000000000000000000000000000000000").is_err());
}

#[test]
fn commit_detail_reports_signature_presence() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();

    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    commit(dir, "root", 1000);

    let repo = read_repo(dir).expect("read repo");
    let unsigned = read_commit(dir, &repo.commits[0].id).expect("unsigned detail");
    assert_eq!(unsigned.signature, None);

    // Craft a commit object with a (fake) OpenPGP signature header; only the
    // header's presence is detected, no verification happens.
    let tree = git_stdout(dir, &["rev-parse", "HEAD^{tree}"]);
    let raw = format!(
        "tree {tree}\n\
         author Tester <tester@example.com> 1000 +0000\n\
         committer Tester <tester@example.com> 1000 +0000\n\
         gpgsig -----BEGIN PGP SIGNATURE-----\n \n fake\n -----END PGP SIGNATURE-----\n\
         \nsigned commit\n"
    );
    let id = git_hash_commit(dir, &raw);
    let signed = read_commit(dir, &id).expect("signed detail");
    assert_eq!(signed.signature.as_deref(), Some("openpgp"));

    // SSH signatures and unrecognized armor headers are classified too.
    let raw = format!(
        "tree {tree}\n\
         author Tester <tester@example.com> 1000 +0000\n\
         committer Tester <tester@example.com> 1000 +0000\n\
         gpgsig -----BEGIN SSH SIGNATURE-----\n fake\n -----END SSH SIGNATURE-----\n\
         \nssh-signed commit\n"
    );
    let id = git_hash_commit(dir, &raw);
    let signed = read_commit(dir, &id).expect("ssh detail");
    assert_eq!(signed.signature.as_deref(), Some("ssh"));

    let raw = format!(
        "tree {tree}\n\
         author Tester <tester@example.com> 1000 +0000\n\
         committer Tester <tester@example.com> 1000 +0000\n\
         gpgsig mystery-blob\n\
         \noddly signed commit\n"
    );
    let id = git_hash_commit(dir, &raw);
    let signed = read_commit(dir, &id).expect("unknown detail");
    assert_eq!(signed.signature.as_deref(), Some("unknown"));
}

#[test]
fn an_smime_signature_reads_as_x509() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    commit(dir, "root", 1000);
    let tree = git_stdout(dir, &["rev-parse", "HEAD^{tree}"]);
    let raw = format!(
        "tree {tree}\n\
         author Tester <tester@example.com> 1000 +0000\n\
         committer Tester <tester@example.com> 1000 +0000\n\
         gpgsig -----BEGIN SIGNED MESSAGE-----\n fake\n -----END SIGNED MESSAGE-----\n\
         \nsmime-signed commit\n"
    );
    let id = git_hash_commit(dir, &raw);

    let signed = read_commit(dir, &id).expect("x509 detail");

    assert_eq!(signed.signature.as_deref(), Some("x509"));
}

#[test]
fn repo_commits_carry_their_signature_kind() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();

    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    commit(dir, "unsigned root", 1000);

    // Put a (fake-)signed commit on top of the branch.
    let tree = git_stdout(dir, &["rev-parse", "HEAD^{tree}"]);
    let parent = git_stdout(dir, &["rev-parse", "HEAD"]);
    let raw = format!(
        "tree {tree}\n\
         parent {parent}\n\
         author Tester <tester@example.com> 1001 +0000\n\
         committer Tester <tester@example.com> 1001 +0000\n\
         gpgsig -----BEGIN PGP SIGNATURE-----\n fake\n -----END PGP SIGNATURE-----\n\
         \nsigned tip\n"
    );
    let id = git_hash_commit(dir, &raw);
    git(dir, &["update-ref", "refs/heads/main", &id]);

    let repo = read_repo(dir).expect("read repo");
    assert_eq!(repo.commits.len(), 2);
    assert_eq!(repo.commits[0].summary, "signed tip");
    assert_eq!(repo.commits[0].signature.as_deref(), Some("openpgp"));
    assert_eq!(repo.commits[1].signature, None);
}

fn git_stdout(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run git");
    assert!(out.status.success(), "git {args:?} failed");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// Store a raw commit object and return its id.
fn git_hash_commit(dir: &Path, raw: &str) -> String {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new("git")
        .current_dir(dir)
        .args([
            "hash-object",
            "-w",
            "-t",
            "commit",
            "--literally",
            "--stdin",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn git hash-object");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(raw.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "git hash-object failed");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

#[test]
fn reads_branch_and_merge_repo() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();

    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    commit(dir, "root", 1000);
    commit(dir, "main-1", 1001);
    git(dir, &["switch", "-c", "feature", "-q"]);
    commit(dir, "feature-1", 1002);
    git(dir, &["switch", "main", "-q"]);
    commit(dir, "main-2", 1003);
    git(
        dir,
        &["merge", "--no-ff", "feature", "-q", "-m", "merge feature"],
    );

    let repo = read_repo(dir).expect("read repo");

    // root, main-1, feature-1, main-2, and the merge = 5 commits.
    assert_eq!(repo.commits.len(), 5, "unexpected commit count");

    // The merge commit is newest and has two parents.
    let merge = &repo.commits[0];
    assert_eq!(merge.summary, "merge feature");
    assert_eq!(merge.parents.len(), 2);

    // Topological invariant: every parent appears after its child.
    let position: HashMap<&str, usize> = repo
        .commits
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id.as_str(), i))
        .collect();
    for (i, c) in repo.commits.iter().enumerate() {
        for parent in &c.parents {
            let pi = position[parent.as_str()];
            assert!(pi > i, "parent {parent} must come after child {}", c.id);
        }
    }

    // Refs include both branches.
    let ref_names: Vec<&str> = repo.refs.iter().map(|r| r.name.as_str()).collect();
    assert!(ref_names.contains(&"main"), "refs: {ref_names:?}");
    assert!(ref_names.contains(&"feature"), "refs: {ref_names:?}");
    assert!(repo.head.is_some());

    // The layout spans two lanes (main + feature) and places every commit.
    let graph = layout(&repo.commit_inputs(), repo.head.as_deref());
    assert_eq!(graph.nodes.len(), 5);
    assert!(
        graph.lane_count >= 2,
        "expected >=2 lanes, got {}",
        graph.lane_count
    );
}

#[test]
fn submodules_and_their_pointer_history_are_read() {
    let tmp = tempfile::tempdir().unwrap();
    let child = tmp.path().join("child");
    std::fs::create_dir(&child).unwrap();
    git(&child, &["init", "-q", "-b", "main"]);
    git(&child, &["config", "commit.gpgsign", "false"]);
    commit(&child, "c1", 1000);

    let parent = tmp.path().join("parent");
    std::fs::create_dir(&parent).unwrap();
    git(&parent, &["init", "-q", "-b", "main"]);
    git(&parent, &["config", "commit.gpgsign", "false"]);
    commit(&parent, "p1", 1000);
    git(
        &parent,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "../child",
            "sub",
        ],
    );
    commit(&parent, "add submodule", 1010);

    // Advance the submodule working copy and record the new pointer.
    let sub_dir = parent.join("sub");
    git(&sub_dir, &["config", "commit.gpgsign", "false"]);
    commit(&sub_dir, "c2", 1020);
    git(&parent, &["add", "sub"]);
    commit(&parent, "bump submodule", 1030);

    let subs = read_submodules(&parent);
    assert_eq!(subs.len(), 1);
    assert_eq!(subs[0].rel, "sub");
    assert_eq!(subs[0].path, sub_dir);

    // The submodule opens as a repository of its own (its .git is a gitfile).
    let sub_repo = read_repo(&sub_dir).expect("read submodule repo");
    assert_eq!(sub_repo.commits.len(), 2);

    // Newest first: the bump points at the submodule's current HEAD, the
    // adding commit at its first commit.
    let updates = gitlink_updates(&parent, "sub");
    assert_eq!(updates.len(), 2);
    let head = Command::new("git")
        .current_dir(&sub_dir)
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("rev-parse");
    let head = String::from_utf8_lossy(&head.stdout).trim().to_string();
    assert_eq!(updates[0].sha, head);
    assert_ne!(updates[1].sha, head);
}

#[test]
fn uncommitted_changes_list_files_with_counts_and_diff_against_head() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    std::fs::write(dir.join("note.txt"), "one\n").unwrap();
    std::fs::write(dir.join("gone.txt"), "bye\n").unwrap();
    git(dir, &["add", "."]);
    commit(dir, "root", 1000);
    let head = read_repo(dir).expect("read repo").head.expect("head");

    // A tracked edit, a staged addition, an untracked file and a deletion:
    // every kind of change the working tree can hold against HEAD.
    std::fs::write(dir.join("note.txt"), "one\ntwo\n").unwrap();
    std::fs::write(dir.join("staged.txt"), "s1\ns2\n").unwrap();
    git(dir, &["add", "staged.txt"]);
    std::fs::write(dir.join("scratch.txt"), "wip\n").unwrap();
    std::fs::remove_file(dir.join("gone.txt")).unwrap();

    let detail = read_uncommitted(dir).expect("read uncommitted changes");
    assert_eq!(detail.id, UNCOMMITTED_ID);
    assert_eq!(detail.parents, vec![head]);
    let files: HashMap<&str, &FileChange> =
        detail.files.iter().map(|f| (f.path.as_str(), f)).collect();
    let expect = |path: &str, status: &str, additions: usize, deletions: usize| {
        let file = files.get(path).unwrap_or_else(|| panic!("{path} missing"));
        assert_eq!(file.status, status, "{path} status");
        assert_eq!(
            (file.additions, file.deletions),
            (additions, deletions),
            "{path} counts"
        );
    };
    expect("note.txt", "M", 1, 0);
    expect("staged.txt", "A", 2, 0);
    expect("scratch.txt", "A", 1, 0);
    expect("gone.txt", "D", 0, 1);
    assert_eq!(detail.files.len(), 4);

    // A tracked file diffs through git (filters and all); an untracked one
    // diffs against nothing.
    let note = read_uncommitted_diff(dir, "note.txt").expect("note diff");
    assert_eq!(note.status, "M");
    assert!(!note.binary);
    assert!(
        note.text.starts_with("@@"),
        "hunks only, got {:?}",
        note.text
    );
    assert!(note.text.contains("+two\n"), "got {:?}", note.text);
    let scratch = read_uncommitted_diff(dir, "scratch.txt").expect("scratch diff");
    assert_eq!(scratch.status, "A");
    assert!(scratch.text.contains("+wip\n"), "got {:?}", scratch.text);
    let gone = read_uncommitted_diff(dir, "gone.txt").expect("gone diff");
    assert_eq!(gone.status, "D");
    assert!(gone.text.contains("-bye\n"), "got {:?}", gone.text);

    let all = read_uncommitted_diffs(dir).expect("all diffs");
    assert_eq!(all.len(), 4);

    // An untracked embedded repository shows up as a directory entry that
    // git will not descend into; it must neither error nor sink the other
    // diffs.
    let nested = dir.join("nested");
    std::fs::create_dir(&nested).unwrap();
    git(&nested, &["init", "-q", "-b", "main"]);
    std::fs::write(nested.join("inner.txt"), "in\n").unwrap();
    let detail = read_uncommitted(dir).expect("with an embedded repository");
    let entry = detail
        .files
        .iter()
        .find(|f| f.path == "nested/")
        .expect("the embedded repository is listed as a directory");
    assert_eq!(
        (entry.status.as_str(), entry.additions, entry.deletions),
        ("A", 0, 0)
    );
    let all = read_uncommitted_diffs(dir).expect("diffs survive the directory");
    assert_eq!(all.len(), 5);
    let dir_diff = read_uncommitted_diff(dir, "nested/").expect("directory diff");
    assert_eq!((dir_diff.binary, dir_diff.text.as_str()), (false, ""));

    // An unchanged path is not part of the uncommitted changes.
    assert!(read_uncommitted_diff(dir, "missing.txt").is_err());

    // Pathspecs are literal: a file named like a glob diffs only itself.
    std::fs::write(dir.join("a[1].txt"), "one\n").unwrap();
    std::fs::write(dir.join("a1.txt"), "one\n").unwrap();
    git(dir, &["add", "a[1].txt", "a1.txt"]);
    commit(dir, "globby names", 1001);
    std::fs::write(dir.join("a[1].txt"), "one\nbracket\n").unwrap();
    std::fs::write(dir.join("a1.txt"), "one\nplain\n").unwrap();
    let bracket = read_uncommitted_diff(dir, "a[1].txt").expect("bracket diff");
    assert!(
        bracket.text.contains("+bracket\n"),
        "got {:?}",
        bracket.text
    );
    assert!(
        !bracket.text.contains("+plain\n"),
        "globbed onto a1.txt: {:?}",
        bracket.text
    );
    assert_eq!(
        bracket.text.lines().filter(|l| l.starts_with("@@")).count(),
        1
    );
}

#[test]
fn a_clean_working_tree_has_no_uncommitted_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    std::fs::write(dir.join("note.txt"), "one\n").unwrap();
    git(dir, &["add", "."]);
    commit(dir, "root", 1000);

    assert!(uncommitted_paths(dir).is_empty());
    assert!(read_uncommitted(dir)
        .expect("clean detail")
        .files
        .is_empty());
}

#[test]
fn linked_worktrees_are_listed_from_either_side() {
    let tmp = tempfile::tempdir().unwrap();
    let main = tmp.path().join("main");
    std::fs::create_dir(&main).unwrap();
    git(&main, &["init", "-q", "-b", "main"]);
    git(&main, &["config", "commit.gpgsign", "false"]);
    commit(&main, "root", 1000);
    let linked = tmp.path().join("feature-wt");
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            linked.to_str().unwrap(),
            "-b",
            "feature",
        ],
    );
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap();

    // From the main worktree: the linked one, on its own branch.
    let from_main = read_worktrees(&main);
    assert_eq!(from_main.len(), 1, "{from_main:?}");
    assert_eq!(from_main[0].name, "feature-wt");
    assert_eq!(from_main[0].branch.as_deref(), Some("feature"));
    assert!(!from_main[0].main);
    assert_eq!(canon(&from_main[0].path), canon(&linked));

    // From the linked worktree: the main one, on main.
    let from_linked = read_worktrees(&linked);
    assert_eq!(from_linked.len(), 1, "{from_linked:?}");
    assert!(from_linked[0].main);
    assert_eq!(from_linked[0].name, "main");
    assert_eq!(from_linked[0].branch.as_deref(), Some("main"));
    assert_eq!(canon(&from_linked[0].path), canon(&main));

    // A linked worktree reads as a repository of its own: shared refs, its
    // own HEAD, and it carries its relatives.
    let repo = read_repo(&linked).expect("read the linked worktree");
    assert_eq!(repo.head_branch.as_deref(), Some("feature"));
    assert!(repo
        .refs
        .iter()
        .any(|r| r.name == "main" && r.remote.is_none()));
    assert_eq!(repo.worktrees.len(), 1);
    assert!(repo.worktrees[0].main);

    // A linked worktree whose directory was deleted (prunable) is not
    // offered: it cannot be opened.
    let gone = tmp.path().join("gone-wt");
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            gone.to_str().unwrap(),
            "-b",
            "gone",
        ],
    );
    assert_eq!(read_worktrees(&main).len(), 2);
    std::fs::remove_dir_all(&gone).unwrap();
    let remaining = read_worktrees(&main);
    let names: Vec<&str> = remaining.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, vec!["feature-wt"], "the pruned worktree must vanish");

    // A repository with a single worktree lists nothing.
    let alone = tmp.path().join("alone");
    std::fs::create_dir(&alone).unwrap();
    git(&alone, &["init", "-q", "-b", "main"]);
    git(&alone, &["config", "commit.gpgsign", "false"]);
    commit(&alone, "root", 1000);
    assert!(read_worktrees(&alone).is_empty());
    assert!(read_repo(&alone).unwrap().worktrees.is_empty());
}

#[test]
fn line_ending_only_changes_are_flagged_and_keep_their_carriage_returns() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    // Byte-exact line endings: no conversion on add or checkout.
    git(dir, &["config", "core.autocrlf", "false"]);
    std::fs::write(dir.join("eol.txt"), "one\ntwo\n").unwrap();
    std::fs::write(dir.join("both.txt"), "one\ntwo\n").unwrap();
    std::fs::write(dir.join("text.txt"), "one\n").unwrap();
    git(dir, &["add", "."]);
    commit(dir, "root", 1000);

    // eol.txt only changes its endings; both.txt changes endings and a
    // word; text.txt gains a line.
    std::fs::write(dir.join("eol.txt"), "one\r\ntwo\r\n").unwrap();
    std::fs::write(dir.join("both.txt"), "one\r\nTWO\r\n").unwrap();
    std::fs::write(dir.join("text.txt"), "one\ntwo\n").unwrap();

    let flags = |files: &[FileChange]| -> HashMap<String, bool> {
        files.iter().map(|f| (f.path.clone(), f.eol_only)).collect()
    };
    let expected: HashMap<String, bool> = [
        ("eol.txt".to_string(), true),
        ("both.txt".to_string(), false),
        ("text.txt".to_string(), false),
    ]
    .into();

    // Uncommitted: the flag, and the CR survives into the diff text.
    let detail = read_uncommitted(dir).expect("uncommitted detail");
    assert_eq!(
        flags(&detail.files),
        expected,
        "uncommitted flags: {:?}",
        detail.files
    );
    let diff = read_uncommitted_diff(dir, "eol.txt").expect("uncommitted eol diff");
    assert!(diff.text.contains("-one\n"), "got {:?}", diff.text);
    assert!(diff.text.contains("+one\r\n"), "got {:?}", diff.text);

    // Committed: the same change read back from history.
    git(dir, &["add", "."]);
    commit(dir, "convert", 1001);
    let head = read_repo(dir).expect("read repo").commits[0].id.clone();
    let detail = read_commit(dir, &head).expect("commit detail");
    assert_eq!(
        flags(&detail.files),
        expected,
        "commit flags: {:?}",
        detail.files
    );
    let diff = read_file_diff(dir, &head, "eol.txt").expect("commit eol diff");
    assert!(diff.text.contains("-one\n"), "got {:?}", diff.text);
    assert!(diff.text.contains("+one\r\n"), "got {:?}", diff.text);
}

#[test]
fn a_changed_final_newline_shows_its_direction_and_is_no_line_ending_change() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    git(dir, &["config", "core.autocrlf", "false"]);
    let write = |lost: &str, gained: &str, mixed: &str| {
        std::fs::write(dir.join("lost.txt"), lost).unwrap();
        std::fs::write(dir.join("gained.txt"), gained).unwrap();
        std::fs::write(dir.join("mixed.txt"), mixed).unwrap();
    };
    write("one\ntwo\n", "one\ntwo", "one\ntwo\n");
    git(dir, &["add", "."]);
    commit(dir, "root", 1000);
    write("one\ntwo", "one\ntwo\n", "one\r\ntwo");

    let marker = "\\ No newline at end of file\n";
    let lost = format!("@@ -1,2 +1,2 @@\n one\n-two\n+two\n{marker}");
    let gained = format!("@@ -1,2 +1,2 @@\n one\n-two\n{marker}+two\n");
    let check = |files: &[FileChange]| {
        let mut seen: Vec<_> = files
            .iter()
            .map(|f| (f.path.as_str(), f.additions, f.deletions, f.eol_only))
            .collect();
        seen.sort();
        assert_eq!(
            seen,
            [
                ("gained.txt", 1, 1, false),
                ("lost.txt", 1, 1, false),
                ("mixed.txt", 2, 2, false),
            ]
        );
    };

    let text = |file: &str| read_uncommitted_diff(dir, file).unwrap().text;
    assert_eq!(text("lost.txt"), lost);
    assert_eq!(text("gained.txt"), gained);
    check(&read_uncommitted(dir).unwrap().files);

    git(dir, &["add", "."]);
    commit(dir, "change", 1001);
    let head = read_repo(dir).unwrap().commits[0].id.clone();
    let text = |file: &str| read_file_diff(dir, &head, file).unwrap().text;
    assert_eq!(text("lost.txt"), lost);
    assert_eq!(text("gained.txt"), gained);
    check(&read_commit(dir, &head).unwrap().files);
}

#[test]
fn a_file_stored_in_another_encoding_keeps_its_line_ending_label() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    git(dir, &["config", "core.autocrlf", "false"]);
    let write = |ending: &str, gained: &str| {
        let wide =
            |text: String| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        std::fs::write(dir.join("ending.txt"), wide(format!("one{ending}"))).unwrap();
        std::fs::write(dir.join("gained.txt"), wide(format!("one{gained}"))).unwrap();
        let big_endian: Vec<u8> = format!("以上{ending}")
            .encode_utf16()
            .flat_map(u16::to_be_bytes)
            .collect();
        std::fs::write(dir.join("lost a b.be"), big_endian).unwrap();
    };
    std::fs::write(
        dir.join(".gitattributes"),
        "*.txt working-tree-encoding=UTF-16LE\n*.be working-tree-encoding=UTF-16BE\n",
    )
    .unwrap();
    write("\n", "");
    git(dir, &["add", "."]);
    commit(dir, "root", 1000);
    write("\r\n", "\n");
    std::fs::write(dir.join("lost a b.be"), [0x4e, 0xe5, 0x4e, 0x0a]).unwrap();

    let files = read_uncommitted(dir).unwrap().files;
    let mut flags: Vec<_> = files
        .iter()
        .map(|f| (f.path.as_str(), f.eol_only))
        .collect();
    flags.sort();
    assert_eq!(
        flags,
        [
            ("ending.txt", true),
            ("gained.txt", false),
            ("lost a b.be", false)
        ]
    );
}

#[test]
fn reads_a_file_on_the_side_a_diff_leads_to() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    let dir = repo.as_path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    std::fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    std::fs::write(dir.join("data.bin"), [0u8, 1, 2]).unwrap();
    git(dir, &["add", "."]);
    commit(dir, "root", 1000);
    std::fs::write(dir.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    git(dir, &["add", "."]);
    commit(dir, "grow", 1001);
    std::fs::write(dir.join("a.txt"), "edited\n").unwrap();
    let head = read_repo(dir).expect("read repo").commits[0].id.clone();

    let at = |id: &str, file: &str| read_file(dir, id, file).expect(file);
    assert_eq!(at(&head, "a.txt").as_deref(), Some("one\ntwo\nthree\n"));
    assert_eq!(at(UNCOMMITTED_ID, "a.txt").as_deref(), Some("edited\n"));
    assert_eq!(
        at(&head, "data.bin"),
        None,
        "a binary file reads as nothing"
    );
    assert_eq!(at(&head, "missing.txt"), None);
    assert_eq!(at(UNCOMMITTED_ID, "missing.txt"), None);

    // Only paths inside the working tree are read.
    std::fs::write(tmp.path().join("outside.txt"), "secret\n").unwrap();
    assert_eq!(at(UNCOMMITTED_ID, "../outside.txt"), None);
    let absolute = dir.join("a.txt").to_string_lossy().into_owned();
    assert_eq!(at(UNCOMMITTED_ID, &absolute), None);

    // A diff tells the new side's length, so its end needs no read.
    let committed = read_file_diff(dir, &head, "a.txt").expect("diff");
    assert_eq!(committed.lines, Some(3));
    let working = read_uncommitted_diff(dir, "a.txt").expect("diff");
    assert_eq!(working.lines, Some(1));
}

/// A committed file is read under the working tree's size limit, so a
/// large blob in the history never lands in memory or in a response.
#[test]
fn reads_nothing_from_a_committed_file_over_the_size_limit() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    let limit = 4 * 1024 * 1024;
    std::fs::write(dir.join("at.txt"), "a".repeat(limit)).unwrap();
    std::fs::write(dir.join("over.txt"), "a".repeat(limit + 1)).unwrap();
    git(dir, &["add", "."]);
    commit(dir, "root", 1000);
    let head = read_repo(dir).expect("read repo").commits[0].id.clone();

    let at = |file: &str| read_file(dir, &head, file).expect(file);
    assert_eq!(at("at.txt").map(|text| text.len()), Some(limit));
    assert_eq!(at("over.txt").map(|text| text.len()), None);
}

/// The working tree side reads only a path the uncommitted changes list,
/// so the repository's own files and ignored files stay out of reach.
#[test]
fn reads_only_a_changed_path_from_the_working_tree() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    git(
        dir,
        &[
            "config",
            "remote.origin.url",
            "https://user:token@example.com/r.git",
        ],
    );
    std::fs::write(dir.join(".gitignore"), ".env\n").unwrap();
    std::fs::write(dir.join("kept.txt"), "kept\n").unwrap();
    git(dir, &["add", "."]);
    commit(dir, "root", 1000);
    std::fs::write(dir.join(".env"), "SECRET=1\n").unwrap();
    std::fs::write(dir.join("new.txt"), "new\n").unwrap();

    let at = |file: &str| read_file(dir, UNCOMMITTED_ID, file).expect(file);
    assert_eq!(at("new.txt").as_deref(), Some("new\n"));
    assert_eq!(at(".git/config"), None);
    assert_eq!(at(".GIT/config"), None);
    assert_eq!(at(".git/HEAD"), None);
    assert_eq!(at(".env"), None, "an ignored file is not a change");
    assert_eq!(at("kept.txt"), None, "an unchanged file is not a change");
}

/// A listed path that leads into `.git`, through a junction or a name the
/// file system resolves there, reads nothing.
#[cfg(windows)]
#[test]
fn reads_nothing_a_listed_path_leads_into_git() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    git(dir, &["config", "status.showUntrackedFiles", "all"]);
    git(dir, &["config", "core.protectNTFS", "false"]);
    std::fs::write(dir.join(".gitignore"), "/private/\n").unwrap();
    std::fs::create_dir(dir.join("private")).unwrap();
    std::fs::write(dir.join("private").join(".env"), "SECRET=1\n").unwrap();
    git(dir, &["add", ".gitignore"]);
    commit(dir, "root", 1000);
    let junction = |name: &str, target: &str| {
        let status = Command::new("cmd")
            .current_dir(dir)
            .args(["/c", "mklink", "/J", name, target])
            .output()
            .unwrap()
            .status;
        assert!(status.success(), "mklink {name}");
    };
    junction("junc", ".git");
    junction("jp", "private");
    let blob = git_stdout(dir, &["hash-object", "-w", ".git/config"]);
    let entry = |path: &str| format!("100644,{},{path}", blob.trim());
    git(
        dir,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &entry(".git./config"),
        ],
    );
    let inner = dir.join("inner");
    std::fs::create_dir(&inner).unwrap();
    git(&inner, &["init", "-q"]);
    git(
        dir,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &entry("inner/.git./config"),
        ],
    );
    let worktree = tmp.path().join("wt");
    let worktree_arg = worktree.to_string_lossy().into_owned();
    git(dir, &["worktree", "add", "-q", &worktree_arg]);
    git(
        &worktree,
        &["update-index", "--add", "--cacheinfo", &entry(".git.")],
    );

    let cases = [
        (dir, "junc/config"),
        (dir, "jp/.env"),
        (dir, ".git./config"),
        (dir, "inner/.git./config"),
        (worktree.as_path(), ".git."),
    ];
    for (root, path) in cases {
        let listed = uncommitted_paths(root);
        assert!(listed.iter().any(|c| c.path == path), "{path} is listed");
        assert_reads_nothing(root, path);
        assert_reads_nothing(&root.canonicalize().unwrap(), path);
    }
}

/// A deletion staged for a name that still opens `.git` on disk does not
/// count `.git`'s lines either.
#[cfg(windows)]
#[test]
fn a_staged_deletion_reads_nothing_through_its_alias() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    git(dir, &["config", "core.protectNTFS", "false"]);
    let blob = git_stdout(dir, &["hash-object", "-w", "--stdin"]);
    let entry = format!("100644,{},.git./config", blob.trim());
    git(dir, &["update-index", "--add", "--cacheinfo", &entry]);
    commit(dir, "root", 1000);
    git(dir, &["rm", "-q", "--cached", ".git./config"]);

    let listed = uncommitted_paths(dir);
    assert!(listed
        .iter()
        .any(|c| c.path == ".git./config" && c.status == "D"));
    let diff = read_uncommitted_diff(dir, ".git./config").expect("diff");
    assert_eq!(diff.lines, None);
}

/// Neither the file route nor the uncommitted diffs show `path`'s content.
fn assert_reads_nothing(root: &Path, path: &str) {
    let read = read_file(root, UNCOMMITTED_ID, path).expect(path);
    assert_eq!(read, None, "{path}");
    let leaked = |text: &str| text.contains("repositoryformatversion") || text.contains("SECRET");
    let diff = read_uncommitted_diff(root, path).expect(path);
    assert!(!leaked(&diff.text), "{path} diff: {}", diff.text);
    let diffs = read_uncommitted_diffs(root).expect("diffs");
    assert!(
        diffs.iter().all(|d| !leaked(&d.text)),
        "{path} in the diffs"
    );
}

/// A git directory kept inside the working tree under another name reads
/// nothing, though git status lists its files as untracked.
#[test]
fn reads_nothing_from_a_git_directory_inside_the_working_tree() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let git_dir = dir.join("gd").to_string_lossy().into_owned();
    git(
        dir,
        &["init", "-q", "-b", "main", "--separate-git-dir", &git_dir],
    );
    git(dir, &["config", "commit.gpgsign", "false"]);
    git(dir, &["config", "status.showUntrackedFiles", "all"]);
    std::fs::write(
        dir.join("kept.txt"),
        "kept
",
    )
    .unwrap();
    git(dir, &["add", "kept.txt"]);
    commit(dir, "root", 1000);

    let listed = uncommitted_paths(dir);
    assert!(
        listed.iter().any(|c| c.path == "gd/config"),
        "gd/config is listed"
    );
    assert_reads_nothing(dir, "gd/config");
}

/// A directory linked out of the working tree leads no read out of it.
#[cfg(unix)]
#[test]
fn reads_no_file_through_a_linked_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    let outside = tmp.path().join("outside");
    std::fs::create_dir(&repo).unwrap();
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("secret.txt"), "secret\n").unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::os::unix::fs::symlink(&outside, repo.join("link")).unwrap();

    let read = read_file(&repo, UNCOMMITTED_ID, "link/secret.txt").expect("read");
    assert_eq!(read, None);
}

/// An untracked link to a file outside the working tree reads as the
/// address it holds, which is what git would record, and never as the
/// contents of the file at that address.
#[cfg(unix)]
#[test]
fn reads_a_linked_file_as_its_address() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    let outside = tmp.path().join("outside.txt");
    std::fs::create_dir(&repo).unwrap();
    std::fs::write(&outside, "SECRET\n").unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::os::unix::fs::symlink(&outside, repo.join("link.txt")).unwrap();
    let address = outside.to_string_lossy().into_owned();

    let read = read_file(&repo, UNCOMMITTED_ID, "link.txt").expect("read");
    assert_eq!(read, Some(address.clone()));
    let diff = read_uncommitted_diff(&repo, "link.txt").expect("diff");
    assert!(diff.text.contains(&address), "{}", diff.text);
    assert!(!diff.text.contains("SECRET"), "{}", diff.text);
}

/// A changed file whose name spells a git option is diffed as a file.
#[test]
fn diffs_a_file_named_like_an_option() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    std::fs::write(dir.join("--stat"), "one\n").unwrap();
    git(dir, &["add", "--", "--stat"]);
    git(dir, &["commit", "-q", "-m", "one"]);
    std::fs::write(dir.join("--stat"), "two\n").unwrap();

    let diff = read_uncommitted_diff(dir, "--stat").expect("diff");
    assert!(diff.text.contains("-one"), "{}", diff.text);
    assert!(diff.text.contains("+two"), "{}", diff.text);
}

/// Opening a file reaches only the working tree: not `.git`, not a path
/// that is not there, and not where a link leads out of the tree.
#[test]
fn opens_only_what_lies_in_the_working_tree() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::create_dir(repo.join("src")).unwrap();
    std::fs::write(repo.join("src").join("main.rs"), "fn main() {}\n").unwrap();

    assert!(opens_in_working_tree(&repo, "src/main.rs"));
    assert!(!opens_in_working_tree(&repo, ".git/config"));
    assert!(!opens_in_working_tree(&repo, ".GIT/config"));
    assert!(!opens_in_working_tree(&repo, "missing.txt"));
}

/// A link is opened only when it leads to a file in the working tree.
#[cfg(unix)]
#[test]
fn opens_a_link_only_into_the_working_tree() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(tmp.path().join("secret.txt"), "secret\n").unwrap();
    std::fs::write(repo.join("readme.md"), "hi\n").unwrap();
    let link =
        |target: &Path, name: &str| std::os::unix::fs::symlink(target, repo.join(name)).unwrap();
    link(&tmp.path().join("secret.txt"), "out");
    link(Path::new("readme.md"), "in");
    link(Path::new(".git/config"), "cfg");
    link(tmp.path(), "up");

    assert!(opens_in_working_tree(&repo, "in"));
    assert!(!opens_in_working_tree(&repo, "out"));
    assert!(!opens_in_working_tree(&repo, "cfg"));
    assert!(!opens_in_working_tree(&repo, "up/secret.txt"));
}

/// A junction leads nothing out of the working tree to open.
#[cfg(windows)]
#[test]
fn opens_nothing_through_a_junction() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    let outside = tmp.path().join("outside");
    std::fs::create_dir(&repo).unwrap();
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("secret.txt"), "secret\n").unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    let status = Command::new("cmd")
        .current_dir(&repo)
        .args(["/c", "mklink", "/J", "up"])
        .arg(&outside)
        .status()
        .unwrap();
    assert!(status.success(), "mklink");

    assert!(!opens_in_working_tree(&repo, "up/secret.txt"));
}

/// A tag or a branch whose name reads as an option, which a clone can
/// bring in, is still deleted, merged and switched to as the ref it names.
#[test]
fn a_ref_named_like_an_option_is_taken_as_a_name() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    commit(dir, "one", 1_700_000_000);
    let one = git_stdout(dir, &["rev-parse", "HEAD"]);
    commit(dir, "two", 1_700_000_010);
    let two = git_stdout(dir, &["rev-parse", "HEAD"]);
    git(dir, &["update-ref", "refs/tags/-d-x", "HEAD"]);
    git(dir, &["update-ref", "refs/tags/--ff-only", "HEAD"]);
    git(dir, &["update-ref", "refs/heads/--detach", "HEAD"]);
    git(dir, &["reset", "-q", "--hard", one.trim()]);

    gitreant::git::delete_tag(dir, "-d-x").unwrap();
    assert_eq!(git_stdout(dir, &["tag", "-l"]).trim(), "--ff-only");

    gitreant::git::merge(dir, "--ff-only").unwrap();
    assert_eq!(git_stdout(dir, &["rev-parse", "HEAD"]), two);

    gitreant::git::checkout(dir, "--detach").unwrap();
    assert_eq!(
        git_stdout(dir, &["symbolic-ref", "HEAD"]).trim(),
        "refs/heads/--detach"
    );
}

/// git reads a lone `-` as the branch checked out before, whatever comes
/// before it, so a tag or a branch a clone brings in under that name is
/// refused by name and nothing moves.
#[test]
fn a_ref_named_only_a_dash_is_refused_and_nothing_moves() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    commit(dir, "one", 1_700_000_000);
    let one = git_stdout(dir, &["rev-parse", "HEAD"]);
    git(dir, &["switch", "-q", "-c", "before"]);
    commit(dir, "two", 1_700_000_010);
    git(dir, &["switch", "-q", "main"]);
    git(dir, &["update-ref", "refs/tags/-", "HEAD"]);
    git(dir, &["update-ref", "refs/heads/-", "HEAD"]);

    let refused = gitreant::git::merge(dir, "-").unwrap_err();
    assert!(refused.contains("\"-\""), "{refused}");
    assert_eq!(git_stdout(dir, &["rev-parse", "HEAD"]), one);

    let refused = gitreant::git::checkout(dir, "-").unwrap_err();
    assert!(refused.contains("\"-\""), "{refused}");
    assert_eq!(
        git_stdout(dir, &["symbolic-ref", "HEAD"]).trim(),
        "refs/heads/main"
    );
}

#[test]
fn commits_a_remote_already_has_are_not_unpushed() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    commit(dir, "root", 1000);
    git(dir, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    assert_eq!(read_status(dir).unpushed, 0);
    commit(dir, "local", 1001);
    assert_eq!(read_status(dir).unpushed, 1);
}

#[test]
fn a_last_line_without_a_newline_is_counted() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    std::fs::write(dir.join("a.txt"), "one\ntwo").unwrap();
    git(dir, &["add", "."]);
    commit(dir, "root", 1000);
    let head = read_repo(dir).expect("read repo").commits[0].id.clone();
    assert_eq!(
        read_file_diff(dir, &head, "a.txt").expect("diff").lines,
        Some(2)
    );
}

#[test]
fn an_unconfigured_diff_driver_leaves_binary_to_the_content() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    std::fs::write(dir.join(".gitattributes"), "*.x diff=nodriver\n").unwrap();
    std::fs::write(dir.join("a.x"), b"one\0\n").unwrap();
    git(dir, &["add", "."]);
    commit(dir, "root", 1000);
    let head = read_repo(dir).expect("read repo").commits[0].id.clone();
    assert_eq!(read_file(dir, &head, "a.x").expect("a.x"), None);
}

#[test]
fn only_a_nul_byte_within_the_first_8000_bytes_makes_a_file_binary() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    git(dir, &["config", "core.autocrlf", "false"]);
    let mut late = vec![b'a'; 8000];
    late.push(0);
    let mut early = vec![b'a'; 7999];
    early.push(0);
    std::fs::write(dir.join("late.txt"), &late).unwrap();
    std::fs::write(dir.join("early.txt"), &early).unwrap();
    git(dir, &["add", "."]);
    commit(dir, "root", 1000);
    let head = read_repo(dir).expect("read repo").commits[0].id.clone();
    assert_eq!(
        read_file(dir, &head, "late.txt")
            .expect("late")
            .map(|t| t.len()),
        Some(8001)
    );
    assert_eq!(read_file(dir, &head, "early.txt").expect("early"), None);
}

#[test]
fn a_file_deleted_in_the_working_tree_has_no_lines_on_its_new_side() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    std::fs::write(dir.join("gone.txt"), "a\nb\n").unwrap();
    git(dir, &["add", "."]);
    commit(dir, "root", 1000);
    std::fs::remove_file(dir.join("gone.txt")).unwrap();

    let gone = read_uncommitted_diff(dir, "gone.txt").expect("gone diff");
    assert_eq!(gone.status, "D");
    assert_eq!(gone.lines, Some(0));
}

#[test]
fn a_grafted_commit_shows_the_parents_its_replacement_names() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    git(dir, &["config", "core.useReplaceRefs", "true"]);
    commit(dir, "root", 1000);
    std::fs::write(dir.join("m.txt"), "m\n").unwrap();
    git(dir, &["add", "."]);
    commit(dir, "middle", 1001);
    commit(dir, "tip", 1002);
    let before = read_repo(dir).expect("read repo").commits;
    let ids: Vec<String> = before.iter().map(|c| c.id.clone()).collect();
    assert_eq!(before.len(), 3);
    assert!(read_commit(dir, &ids[0]).expect("tip").files.is_empty());
    git(dir, &["replace", "--graft", &ids[0], &ids[2]]);

    let grafted = read_repo(dir).expect("read repo").commits;
    let tip = grafted.iter().find(|c| c.id == ids[0]).expect("the tip");
    assert_eq!(tip.parents, vec![ids[2].clone()]);
    assert!(grafted.iter().all(|c| c.id != ids[1]), "{grafted:?}");
    let detail = read_commit(dir, &ids[0]).expect("grafted tip");
    assert_eq!(detail.parents, vec![ids[2].clone()]);
    let changed: Vec<&str> = detail.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(changed, ["m.txt"]);
}

#[test]
fn a_detached_linked_worktree_lists_no_branch() {
    let tmp = tempfile::tempdir().unwrap();
    let main = tmp.path().join("main");
    std::fs::create_dir(&main).unwrap();
    git(&main, &["init", "-q", "-b", "main"]);
    git(&main, &["config", "commit.gpgsign", "false"]);
    commit(&main, "root", 1000);
    let linked = tmp.path().join("detached-wt");
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            linked.to_str().unwrap(),
        ],
    );

    let from_main = read_worktrees(&main);

    assert_eq!(from_main.len(), 1, "{from_main:?}");
    assert_eq!(from_main[0].name, "detached-wt");
    assert_eq!(from_main[0].branch, None);
    assert!(!from_main[0].main);
}

#[test]
fn a_bare_repository_lists_no_worktrees_even_with_a_linked_one() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("source");
    std::fs::create_dir(&source).unwrap();
    git(&source, &["init", "-q", "-b", "main"]);
    git(&source, &["config", "commit.gpgsign", "false"]);
    commit(&source, "root", 1000);
    let bare = tmp.path().join("bare.git");
    git(
        tmp.path(),
        &["clone", "-q", "--bare", "source", bare.to_str().unwrap()],
    );
    let linked = tmp.path().join("linked-wt");
    git(
        &bare,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            linked.to_str().unwrap(),
        ],
    );

    let other = tmp.path().join("other-wt");
    git(
        &bare,
        &["worktree", "add", "-q", "--detach", other.to_str().unwrap()],
    );

    let from_linked: Vec<String> = read_worktrees(&linked)
        .into_iter()
        .map(|w| w.name)
        .collect();
    assert_eq!(from_linked, vec!["other-wt"], "the fixture is readable");
    assert!(read_worktrees(&bare).is_empty());
}

#[test]
fn a_driver_with_no_binary_setting_leaves_it_to_the_content() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    std::fs::write(dir.join(".gitattributes"), "*.x diff=unset-driver\n").unwrap();
    std::fs::write(dir.join("text.x"), "one\n").unwrap();
    std::fs::write(dir.join("zero.x"), b"one\0\n").unwrap();
    git(dir, &["add", "."]);
    commit(dir, "root", 1000);
    std::fs::write(dir.join("text.x"), "one\ntwo\n").unwrap();
    std::fs::write(dir.join("zero.x"), b"one\0\ntwo\n").unwrap();
    git(dir, &["add", "."]);
    commit(dir, "change both", 1001);
    let head = read_repo(dir).expect("read repo").commits[0].id.clone();

    assert!(!read_file_diff(dir, &head, "text.x").unwrap().binary);
    assert!(read_file_diff(dir, &head, "zero.x").unwrap().binary);
}

#[test]
fn info_attributes_decide_how_a_file_diffs() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    std::fs::create_dir_all(dir.join(".git/info")).unwrap();
    std::fs::write(dir.join(".git/info/attributes"), "held.txt -diff\n").unwrap();
    for name in ["held.txt", "plain.txt"] {
        std::fs::write(dir.join(name), "one\n").unwrap();
    }
    git(dir, &["add", "."]);
    commit(dir, "root", 1000);
    for name in ["held.txt", "plain.txt"] {
        std::fs::write(dir.join(name), "one\ntwo\n").unwrap();
    }
    git(dir, &["add", "."]);
    commit(dir, "change both", 1001);
    let head = read_repo(dir).expect("read repo").commits[0].id.clone();

    assert!(read_file_diff(dir, &head, "held.txt").unwrap().binary);
    assert!(!read_file_diff(dir, &head, "plain.txt").unwrap().binary);
}

#[test]
fn a_branch_with_an_upstream_is_not_counted_as_local_only() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("work");
    std::fs::create_dir(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["config", "commit.gpgsign", "false"]);
    commit(&dir, "root", 1000);
    let remote = tmp.path().join("remote.git");
    git(tmp.path(), &["init", "-q", "--bare", "remote.git"]);
    git(&dir, &["remote", "add", "origin", remote.to_str().unwrap()]);
    git(&dir, &["push", "-q", "-u", "origin", "main"]);
    git(&dir, &["branch", "feature"]);

    assert_eq!(read_status(&dir).local_branches, 1, "only feature");
}
