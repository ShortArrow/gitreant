//! The working tree's uncommitted changes — index and worktree against HEAD,
//! plus untracked files — shaped like a commit so the graph can show them as
//! one row above HEAD and the detail/diff panes can open them unchanged.
//!
//! The change list and the diffs of tracked files come from the `git` CLI,
//! so line-ending conversion, `.gitattributes` filters and ignore rules match
//! what the user's own `git status` / `git diff` show, and the user's
//! `status.showUntrackedFiles` setting decides how untracked files are
//! listed. An untracked file has nothing to diff against, so it is read
//! straight from disk, up to a size cap, and its `diff` attribute is looked
//! up the way the commit diffs do (ADR 0033).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use super::command::{git, Locks};
use super::detail::{
    blob_at, differ_only_in_line_endings, line_count, unified, CommitDetail, FileChange, FileDiff,
};
use super::diff_attributes::DiffAttributes;
use super::repo::open;

/// The id the changes row carries in place of a commit hash. Never a valid
/// object id, so it cannot collide with a real commit; the API dispatches
/// detail and diff requests on it.
pub const UNCOMMITTED_ID: &str = "uncommitted";

/// One path the working tree changed relative to HEAD.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UncommittedPath {
    /// Path relative to the repository root.
    pub path: String,
    /// "A" (added or untracked), "M" (modified) or "D" (deleted).
    pub status: String,
    /// Not in the index at all: diffs against nothing, counted from disk.
    pub untracked: bool,
}

/// Untracked files larger than this are not read: they count as binary,
/// so a stray VM image or dataset never lands in memory or in a response.
/// A file read whole, from the working tree or a commit, has the same limit.
pub const READ_LIMIT: u64 = 4 * 1024 * 1024;

/// Objects kept in memory while the changes are listed, so that files in one
/// directory do not each read its tree again.
const OBJECT_CACHE_BYTES: usize = 4 * 1024 * 1024;

impl UncommittedPath {
    /// An untracked directory git lists as one entry (the default
    /// `status.showUntrackedFiles=normal`, or an embedded repository).
    /// Listed as git status shows it, but there is no file to count or
    /// diff, so it reads as an empty addition.
    fn is_directory(&self) -> bool {
        self.untracked && self.path.ends_with('/')
    }
}

/// Every path changed against HEAD, staged or not, plus untracked files as
/// the user's `status.showUntrackedFiles` lists them (one entry per
/// untracked directory by default). Best effort: a repository git cannot
/// read yields an empty list.
pub fn uncommitted_paths(path: &Path) -> Vec<UncommittedPath> {
    output(path, &["status", "--porcelain", "-z", "--no-renames"])
        .map(|out| parse_status(&out))
        .unwrap_or_default()
}

/// The uncommitted changes as a commit-shaped detail: no author or time,
/// HEAD as the only parent, and the changed files with line counts. Fails
/// when there is no HEAD to compare against.
pub fn read_uncommitted(path: &Path) -> Result<CommitDetail, String> {
    let mut repo = open(path)?;
    repo.object_cache_size_if_unset(OBJECT_CACHE_BYTES);
    let head = repo
        .head_id()
        .map(|id| id.detach().to_string())
        .map_err(|e| format!("no HEAD to compare against: {e}"))?;
    let mut attributes = DiffAttributes::of(&repo);
    let counts = parse_numstat(&output(
        path,
        &["diff", "HEAD", "--numstat", "-z", "--no-renames"],
    )?);
    // Ignoring the CR at line ends, a file that changed nothing but its line
    // endings drops out of the listing altogether.
    let beyond_endings = output(
        path,
        &[
            "diff",
            "HEAD",
            "--numstat",
            "-z",
            "--no-renames",
            "--ignore-cr-at-eol",
        ],
    )
    .map(|out| parse_numstat(&out))
    .ok();
    let seem_endings_only: Vec<&str> = counts
        .keys()
        .filter(|file| {
            beyond_endings
                .as_ref()
                .is_some_and(|rest| !rest.contains_key(*file))
        })
        .map(String::as_str)
        .collect();
    let other_final_newline = other_final_newline(&repo, path, &seem_endings_only);
    let files = uncommitted_paths(path)
        .into_iter()
        .map(|entry| {
            let lines = if entry.is_directory() {
                Some((0, 0))
            } else if entry.untracked {
                untracked_counts(&mut attributes, path, &entry.path)
            } else {
                counts.get(&entry.path).copied().unwrap_or(Some((0, 0)))
            };
            let (additions, deletions) = lines.unwrap_or((0, 0));
            let eol_only = !entry.untracked
                && additions + deletions > 0
                && beyond_endings
                    .as_ref()
                    .is_some_and(|rest| !rest.contains_key(&entry.path))
                && !other_final_newline.contains(&entry.path);
            FileChange {
                path: entry.path,
                status: entry.status,
                additions,
                deletions,
                eol_only,
                binary: lines.is_none(),
            }
        })
        .collect();
    Ok(CommitDetail {
        id: UNCOMMITTED_ID.to_string(),
        message: "Uncommitted changes".to_string(),
        author: String::new(),
        email: String::new(),
        time: 0,
        parents: vec![head],
        signature: None,
        files,
    })
}

/// One changed file's diff against HEAD. `path` is the working tree's root
/// spelled without a verbatim `\\?\` prefix, as the session stores it: under
/// that prefix Windows keeps a name such as `.git.` apart from `.git`, so
/// the check on where a path leads would not see what git opens.
pub fn read_uncommitted_diff(path: &Path, file: &str) -> Result<FileDiff, String> {
    let entry = uncommitted_paths(path)
        .into_iter()
        .find(|e| e.path == file)
        .ok_or_else(|| format!("{file} has no uncommitted changes"))?;
    let repo = open(path)?;
    diff_entry(&repo, &mut DiffAttributes::of(&repo), path, &entry)
}

/// Every changed file's diff against HEAD, in status order. A file that
/// cannot be read right now (locked by another process, gone since the
/// status) is left out rather than sinking the whole set; asking for that
/// one file alone still reports the error. `path` is spelled as
/// [`read_uncommitted_diff`] requires.
pub fn read_uncommitted_diffs(path: &Path) -> Result<Vec<FileDiff>, String> {
    let repo = open(path)?;
    let mut attributes = DiffAttributes::of(&repo);
    Ok(uncommitted_paths(path)
        .iter()
        .filter_map(|entry| diff_entry(&repo, &mut attributes, path, entry).ok())
        .collect())
}

fn diff_entry(
    repo: &gix::Repository,
    attributes: &mut DiffAttributes,
    path: &Path,
    entry: &UncommittedPath,
) -> Result<FileDiff, String> {
    if entry.is_directory() {
        return Ok(FileDiff {
            path: entry.path.clone(),
            status: entry.status.clone(),
            binary: false,
            text: String::new(),
            lines: None,
        });
    }
    let on_disk = path.join(&entry.path);
    let on_disk_now = entry.status != "D" || std::fs::symlink_metadata(&on_disk).is_ok();
    if on_disk_now && !in_working_tree(repo, path, &entry.path) {
        return Ok(FileDiff {
            path: entry.path.clone(),
            status: entry.status.clone(),
            binary: true,
            text: String::new(),
            lines: None,
        });
    }
    if entry.untracked {
        let data = read_untracked(&on_disk, READ_LIMIT)?;
        let binary = data
            .as_deref()
            .is_none_or(|data| attributes.binary(&entry.path, &[], data));
        return Ok(FileDiff {
            path: entry.path.clone(),
            status: entry.status.clone(),
            binary,
            lines: data.as_deref().map(line_count),
            text: match data {
                Some(data) if !binary => unified(&[], &data),
                _ => String::new(),
            },
        });
    }
    // Literal pathspecs: a file named `a[1].txt` must not glob onto `a1.txt`.
    let out = output(
        path,
        &[
            "--literal-pathspecs",
            "diff",
            "HEAD",
            "--no-color",
            "--no-ext-diff",
            "--no-renames",
            "--",
            &entry.path,
        ],
    )?;
    let (binary, text) = parse_diff(&out);
    let lines = if on_disk.exists() {
        read_untracked(&on_disk, READ_LIMIT)
            .ok()
            .flatten()
            .map(|data| line_count(&data))
    } else {
        Some(0)
    };
    Ok(FileDiff {
        path: entry.path.clone(),
        status: entry.status.clone(),
        binary,
        text,
        lines,
    })
}

/// The files among `files` whose change adds or removes the final newline.
/// A file whose bytes in HEAD and on disk differ in line endings alone is
/// settled without git, which takes seconds to print the patch of thousands
/// of converted files. A file git cannot be asked about counts as changing.
fn other_final_newline(repo: &gix::Repository, root: &Path, files: &[&str]) -> HashSet<String> {
    const FILES_PER_RUN: usize = 100;
    let head = repo.head_commit().ok().and_then(|head| head.tree().ok());
    let unsettled: Vec<&str> = files
        .iter()
        .copied()
        .filter(|file| {
            !head
                .as_ref()
                .is_some_and(|head| converted_on_disk(repo, head, root, file))
        })
        .collect();
    unsettled
        .chunks(FILES_PER_RUN)
        .flat_map(|files| {
            let mut args = vec![
                "--literal-pathspecs",
                "diff",
                "HEAD",
                "-U0",
                "--no-prefix",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                "--",
            ];
            args.extend(files);
            match output(root, &args) {
                Ok(patch) => changing_final_newline(&patch),
                Err(_) => files.iter().map(|file| file.to_string()).collect(),
            }
        })
        .collect()
}

/// Whether the bytes of `file` in `head` and on disk differ in line endings
/// alone.
fn converted_on_disk(
    repo: &gix::Repository,
    head: &gix::Tree<'_>,
    root: &Path,
    file: &str,
) -> bool {
    if !in_working_tree(repo, root, file) {
        return false;
    }
    let old = blob_at(repo, head, file).ok().flatten();
    let new = read_untracked(&root.join(file), READ_LIMIT).ok().flatten();
    old.zip(new)
        .is_some_and(|(old, new)| differ_only_in_line_endings(&old, &new))
}

/// The files in a `git diff --no-prefix` patch whose final newline one
/// side has and the other lacks.
fn changing_final_newline(patch: &str) -> HashSet<String> {
    let mut changing = HashSet::new();
    let mut file = String::new();
    let mut in_hunks = false;
    let mut line_before = "";
    for line in patch.split('\n') {
        if line.starts_with("diff --git ") {
            in_hunks = false;
        } else if line.starts_with("@@") {
            in_hunks = true;
        } else if !in_hunks {
            if let Some(name) = line.strip_prefix("+++ ") {
                file = unquoted(name.strip_suffix('\t').unwrap_or(name));
            }
        } else if line.starts_with('\\') && !line_before.starts_with(' ') && !changing.remove(&file)
        {
            changing.insert(file.clone());
        }
        line_before = line;
    }
    changing
}

/// A path as a patch header names it. Git puts quotes around a name that
/// holds a quote, a backslash, a control character or, by default, bytes
/// beyond ASCII, and escapes those as C does.
fn unquoted(name: &str) -> String {
    let Some(quoted) = name.strip_prefix('"').and_then(|n| n.strip_suffix('"')) else {
        return name.to_string();
    };
    let mut bytes = quoted.bytes();
    let mut out = Vec::new();
    while let Some(byte) = bytes.next() {
        if byte != b'\\' {
            out.push(byte);
            continue;
        }
        out.push(match bytes.next() {
            Some(b'a') => 7,
            Some(b'b') => 8,
            Some(b't') => b'\t',
            Some(b'n') => b'\n',
            Some(b'v') => 11,
            Some(b'f') => 12,
            Some(b'r') => b'\r',
            Some(first @ b'0'..=b'3') => bytes
                .by_ref()
                .take(2)
                .fold(first - b'0', |value, digit| value << 3 | (digit & 7)),
            Some(other) => other,
            None => b'\\',
        });
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// An untracked file's bytes, as git would see them: a symbolic link is
/// its target text, not the file it points at. `None` when the file is
/// larger than `limit` — the caller treats it as binary.
pub(super) fn read_untracked(file: &Path, limit: u64) -> Result<Option<Vec<u8>>, String> {
    let describe = |e: std::io::Error| format!("read {}: {e}", file.display());
    let meta = std::fs::symlink_metadata(file).map_err(describe)?;
    if meta.file_type().is_symlink() {
        let target = std::fs::read_link(file).map_err(describe)?;
        return Ok(Some(target.to_string_lossy().into_owned().into_bytes()));
    }
    if meta.len() > limit {
        return Ok(None);
    }
    std::fs::read(file).map(Some).map_err(describe)
}

/// Whether `file` stays in the working tree on disk: no directory on its
/// way is a link or junction, which git walks as if it were a directory,
/// and no part of where it resolves under `root` is a `.git` directory or
/// file, which a name such as `.git.` or `GIT~1` reaches on Windows, nor
/// lies in `repo`'s git directories, whatever their names. A file that is
/// itself a link is read as its target text, so only its directory is
/// resolved.
pub(super) fn in_working_tree(repo: &gix::Repository, root: &Path, file: &str) -> bool {
    let on_disk = root.join(file);
    let Some(parent) = Path::new(file).parent() else {
        return false;
    };
    let mut on_way = root.to_path_buf();
    for part in parent.components() {
        on_way.push(part);
        match std::fs::symlink_metadata(&on_way) {
            Ok(meta) if !meta.file_type().is_symlink() => {}
            _ => return false,
        }
    }
    let is_link =
        std::fs::symlink_metadata(&on_disk).is_ok_and(|meta| meta.file_type().is_symlink());
    let resolved = if is_link {
        on_way.canonicalize()
    } else {
        on_disk.canonicalize()
    };
    resolved.is_ok_and(|resolved| lies_in_working_tree(repo, root, &resolved))
}

/// Whether opening `file` in the working tree `root` reaches only the
/// working tree (ADR 0070): it is there, no directory on its way is a link
/// or junction, and where it leads, through a link included, lies under
/// `root` outside every `.git` and the repository's git directories.
/// `root` is spelled as [`read_uncommitted_diff`] requires.
pub fn opens_in_working_tree(root: &Path, file: &str) -> bool {
    let Ok(repo) = gix::discover(root) else {
        return false;
    };
    in_working_tree(&repo, root, file)
        && root
            .join(file)
            .canonicalize()
            .is_ok_and(|target| lies_in_working_tree(&repo, root, &target))
}

/// Whether the canonical path `resolved` lies under `root` with no part
/// named `.git`, in any case, and outside `repo`'s git directories.
fn lies_in_working_tree(repo: &gix::Repository, root: &Path, resolved: &Path) -> bool {
    let Ok(root) = root.canonicalize() else {
        return false;
    };
    let in_git_dir = [repo.git_dir(), repo.common_dir()].iter().any(|dir| {
        dir.canonicalize()
            .is_ok_and(|dir| resolved.starts_with(dir))
    });
    !in_git_dir
        && resolved.strip_prefix(&root).is_ok_and(|inside| {
            inside
                .components()
                .all(|part| !part.as_os_str().eq_ignore_ascii_case(".git"))
        })
}

/// Run git in `path` and return its stdout; stderr becomes the error. Never
/// takes the index lock: this runs beside the user's own git commands.
fn output(path: &Path, args: &[&str]) -> Result<String, String> {
    git(path, args, Locks::Skip)
}

/// `status --porcelain -z`: NUL-separated `XY path` entries, X the index
/// state and Y the worktree state. Ignored files (`!!`) never show.
fn parse_status(out: &str) -> Vec<UncommittedPath> {
    out.split('\0')
        .filter(|entry| entry.len() > 3 && entry.is_char_boundary(2))
        .filter_map(|entry| {
            let (code, rest) = entry.split_at(2);
            let path = rest.strip_prefix(' ')?;
            if code == "!!" {
                return None;
            }
            let untracked = code == "??";
            let (x, y) = (code.as_bytes()[0], code.as_bytes()[1]);
            let status = if untracked || x == b'A' {
                "A"
            } else if x == b'D' || y == b'D' {
                "D"
            } else {
                "M"
            };
            Some(UncommittedPath {
                path: path.to_string(),
                status: status.to_string(),
                untracked,
            })
        })
        .collect()
}

/// `diff --numstat -z`: NUL-separated `added<TAB>deleted<TAB>path` entries;
/// a binary file counts as `-`, which reads as `None`.
fn parse_numstat(out: &str) -> HashMap<String, Option<(usize, usize)>> {
    out.split('\0')
        .filter_map(|entry| {
            let mut parts = entry.splitn(3, '\t');
            let additions = parts.next()?.trim().parse().ok();
            let deletions = parts.next()?.trim().parse().ok();
            let path = parts.next()?;
            Some((path.to_string(), additions.zip(deletions)))
        })
        .collect()
}

/// An untracked file's line counts, or `None` when it reads as binary; a
/// file that cannot be read counts nothing.
fn untracked_counts(
    attributes: &mut DiffAttributes,
    root: &Path,
    file: &str,
) -> Option<(usize, usize)> {
    match read_untracked(&root.join(file), READ_LIMIT) {
        Err(_) => Some((0, 0)),
        Ok(None) => None,
        Ok(Some(data)) if attributes.binary(file, &[], &data) => None,
        Ok(Some(data)) => Some(new_file_counts(&data)),
    }
}

/// Reduce `git diff` output to the hunks only (headers dropped), or a binary
/// marker. A CR ending a line is kept, as is git's marker for a missing final
/// newline.
fn parse_diff(out: &str) -> (bool, String) {
    if out.lines().any(|line| line.starts_with("Binary files ")) {
        return (true, String::new());
    }
    let mut text = String::new();
    let mut in_hunks = false;
    // `split_terminator`, not `lines`: `lines` also strips a CR before the
    // LF, which is the whole change when a line's ending changed.
    for line in out.split_terminator('\n') {
        if line.starts_with("@@") {
            in_hunks = true;
        }
        if !in_hunks {
            continue;
        }
        text.push_str(line);
        text.push('\n');
    }
    (false, text)
}

/// An untracked text file is all additions, one per line.
fn new_file_counts(data: &[u8]) -> (usize, usize) {
    (String::from_utf8_lossy(data).lines().count(), 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_porcelain_status_codes_into_file_statuses() {
        let entries = parse_status(
            " M src/a.rs\0?? new.txt\0A  staged.rs\0 D gone.rs\0MM both.rs\0!! ignored\0",
        );
        let summary: Vec<(&str, &str, bool)> = entries
            .iter()
            .map(|e| (e.path.as_str(), e.status.as_str(), e.untracked))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("src/a.rs", "M", false),
                ("new.txt", "A", true),
                ("staged.rs", "A", false),
                ("gone.rs", "D", false),
                ("both.rs", "M", false),
            ]
        );
        assert!(parse_status("").is_empty());
    }

    #[test]
    fn an_entry_that_names_no_path_is_dropped() {
        assert!(parse_status("?? \0").is_empty());
    }

    #[test]
    fn an_untracked_directory_entry_is_an_embedded_repository() {
        let entries = parse_status("?? nested/\0?? plain.txt\0");
        assert!(entries[0].is_directory());
        assert!(!entries[1].is_directory());
        assert!(!parse_status(" M src/\0")[0].is_directory());
    }

    #[test]
    fn parses_numstat_including_binary_dashes() {
        let counts = parse_numstat("3\t1\tsrc/a.rs\0-\t-\timage.png\0");
        assert_eq!(counts["src/a.rs"], Some((3, 1)));
        assert_eq!(counts["image.png"], None);
        assert!(parse_numstat("").is_empty());
    }

    #[test]
    fn keeps_only_the_hunks_of_a_git_diff() {
        let out = "diff --git a/n.txt b/n.txt\nindex 5626abf..814f4a4 100644\n--- a/n.txt\n+++ b/n.txt\n@@ -1 +1,2 @@\n one\n+two\n\\ No newline at end of file\n";
        assert_eq!(
            parse_diff(out),
            (
                false,
                "@@ -1 +1,2 @@\n one\n+two\n\\ No newline at end of file\n".to_string()
            )
        );
        assert_eq!(
            parse_diff("diff --git a/i.png b/i.png\nBinary files a/i.png and b/i.png differ\n"),
            (true, String::new())
        );
        assert_eq!(parse_diff(""), (false, String::new()));
    }

    #[test]
    fn a_patch_names_the_files_whose_final_newline_changes() {
        let marker = "\\ No newline at end of file";
        let file = |name: &str, hunk: String| {
            format!("diff --git {name} {name}\n--- {name}\t\n+++ {name}\t\n@@ -1 +1 @@\n{hunk}")
        };
        let patch = [
            file("lost it", format!("-a\n+a\n{marker}\n")),
            file("gained", format!("-a\n{marker}\n+a\n")),
            file("neither", format!("-a\n{marker}\n+a\r\n{marker}\n")),
            file("context", format!("-a\n+b\n c\n{marker}\n")),
            file(
                "lines that look like headers",
                format!("--- x\n+++ gained\n{marker}\n"),
            ),
            file(
                r#""\346\227\245 \"b\" \\ \t""#,
                format!("-a\n+a\n{marker}\n"),
            ),
        ]
        .concat();
        assert_eq!(
            changing_final_newline(&patch),
            [
                "lost it",
                "gained",
                "lines that look like headers",
                "日 \"b\" \\ \t",
            ]
            .map(String::from)
            .into()
        );
    }

    #[test]
    fn an_untracked_file_over_the_cap_is_not_read() {
        let tmp = tempfile::tempdir().unwrap();
        let big = tmp.path().join("big.bin");
        std::fs::write(&big, vec![b'x'; 64]).unwrap();
        assert_eq!(read_untracked(&big, 16).unwrap(), None);
        assert_eq!(read_untracked(&big, 64).unwrap().map(|d| d.len()), Some(64));
        assert!(read_untracked(&tmp.path().join("missing"), 16).is_err());
    }

    #[test]
    fn keeps_the_carriage_return_git_prints_on_a_line() {
        // A line-ending change is only visible through the CR git leaves on
        // the line; dropping it makes the two sides identical.
        let out =
            "diff --git a/n.txt b/n.txt\n--- a/n.txt\n+++ b/n.txt\n@@ -1 +1 @@\n-one\n+one\r\n";
        assert_eq!(
            parse_diff(out),
            (false, "@@ -1 +1 @@\n-one\n+one\r\n".to_string())
        );
    }

    #[test]
    fn counts_a_new_file_as_pure_additions() {
        assert_eq!(new_file_counts(b"one\ntwo\n"), (2, 0));
        assert_eq!(new_file_counts(b""), (0, 0));
    }
}
