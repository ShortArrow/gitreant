//! Read the details of a single commit: full message and per-file changes.

use std::path::Path;

use super::diff_attributes::DiffAttributes;

/// One changed file in a commit, with line counts against the first parent.
#[derive(Debug, Clone, PartialEq)]
pub struct FileChange {
    /// Path relative to the repository root.
    pub path: String,
    /// "A" (added), "M" (modified), "D" (deleted) or "R" (rewritten).
    pub status: String,
    pub additions: usize,
    pub deletions: usize,
    /// The file changed nothing but its line endings (LF and CRLF swapped
    /// on some lines); its diff pairs every line with itself.
    pub eol_only: bool,
    /// The file diffs as binary, so it has no lines to count.
    pub binary: bool,
}

/// A single commit with everything the detail pane shows.
#[derive(Debug, Clone, PartialEq)]
pub struct CommitDetail {
    pub id: String,
    /// Full commit message (summary and body).
    pub message: String,
    pub author: String,
    pub email: String,
    /// Committer time, seconds since the Unix epoch.
    pub time: i64,
    pub parents: Vec<String>,
    /// Kind of the embedded signature ("openpgp", "ssh", "x509" or "unknown"),
    /// if the commit is signed. Presence only — no verification happens.
    pub signature: Option<String>,
    /// Changes against the first parent (or the empty tree for a root commit).
    pub files: Vec<FileChange>,
}

/// Read commit `id` from the repository at `path`.
pub fn read_commit(path: &Path, id: &str) -> Result<CommitDetail, String> {
    let repo = gix::discover(path).map_err(|e| format!("open {path:?}: {e}"))?;
    let commit = find_commit(&repo, id)?;

    let message = commit
        .message_raw()
        .map(|m| m.to_string())
        .unwrap_or_default();
    let (author, email) = commit
        .author()
        .map(|a| (a.name.to_string(), a.email.to_string()))
        .unwrap_or_default();
    let time = commit.time().map(|t| t.seconds).unwrap_or(0);
    let parents: Vec<String> = commit
        .parent_ids()
        .map(|p| p.detach().to_string())
        .collect();
    let tree = commit.tree().map_err(|e| format!("tree: {e}"))?;
    let parent_tree = first_parent_tree(&repo, &commit)?;
    let files = changed_files(&repo, &parent_tree, &tree)?;

    Ok(CommitDetail {
        id: commit.id().detach().to_string(),
        message,
        author,
        email,
        time,
        parents,
        signature: signature_kind(&commit),
        files,
    })
}

/// The message of commit `id` after its first line, trimmed, trailers
/// included, or empty when the message has nothing more; the detail pane
/// splits a message the same way.
pub fn read_commit_body(path: &Path, id: &str) -> Result<String, String> {
    let repo = gix::discover(path).map_err(|e| format!("open {path:?}: {e}"))?;
    let commit = find_commit(&repo, id)?;
    let message = commit
        .message_raw()
        .map(|m| m.to_string())
        .unwrap_or_default();
    Ok(message
        .split_once('\n')
        .map(|(_, rest)| rest.trim().to_string())
        .unwrap_or_default())
}

/// Classify the commit's embedded signature by its armor header, if any.
pub(super) fn signature_kind(commit: &gix::Commit) -> Option<String> {
    let data = commit.decode().ok()?;
    let signature = data.extra_headers().pgp_signature()?;
    let kind = if signature.starts_with(b"-----BEGIN SSH SIGNATURE") {
        "ssh"
    } else if signature.starts_with(b"-----BEGIN PGP SIGNATURE") {
        "openpgp"
    } else if signature.starts_with(b"-----BEGIN SIGNED MESSAGE") {
        "x509"
    } else {
        "unknown"
    };
    Some(kind.to_string())
}

/// One file's changes in a commit, as a unified diff against the first parent.
#[derive(Debug, Clone, PartialEq)]
pub struct FileDiff {
    pub path: String,
    /// "A" (added), "M" (modified) or "D" (deleted).
    pub status: String,
    /// The file diffs as binary (its `diff` attribute, else a NUL byte on
    /// either side); `text` is empty then.
    pub binary: bool,
    /// Unified diff hunks ("@@ ..." headers with -/+/context lines).
    pub text: String,
    /// How many lines the new side has, so the end of its unchanged lines
    /// is known without reading it (ADR 0061); `None` when it cannot be read.
    pub lines: Option<usize>,
}

/// How many lines `data` holds, the last one counted without its newline.
pub(super) fn line_count(data: &[u8]) -> usize {
    let breaks = data.iter().filter(|&&b| b == b'\n').count();
    breaks + usize::from(data.last().is_some_and(|&b| b != b'\n'))
}

/// Diff one file of commit `id` against the first parent (or the empty tree).
pub fn read_file_diff(path: &Path, id: &str, file: &str) -> Result<FileDiff, String> {
    let repo = gix::discover(path).map_err(|e| format!("open {path:?}: {e}"))?;
    let commit = find_commit(&repo, id)?;
    let tree = commit.tree().map_err(|e| format!("tree: {e}"))?;
    let parent_tree = first_parent_tree(&repo, &commit)?;
    let mut attributes = DiffAttributes::of(&repo);
    diff_blobs(&mut attributes, &repo, &parent_tree, &tree, file)?
        .ok_or_else(|| format!("{file} is not part of commit {id}"))
}

/// Diff every file of commit `id` against the first parent, in one pass.
pub fn read_commit_diff(path: &Path, id: &str) -> Result<Vec<FileDiff>, String> {
    let repo = gix::discover(path).map_err(|e| format!("open {path:?}: {e}"))?;
    let commit = find_commit(&repo, id)?;
    let tree = commit.tree().map_err(|e| format!("tree: {e}"))?;
    let parent_tree = first_parent_tree(&repo, &commit)?;
    diff_trees(&repo, &parent_tree, &tree)
}

/// The commit two histories part at, summed up for showing.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BranchPoint {
    pub id: String,
    pub summary: String,
    pub author: String,
    pub time: i64,
}

/// Where `target` parts from the branch or other revision `base`, as
/// `git merge-base` finds it, so `base...target` diffs from there.
pub fn merge_base(path: &Path, base: &str, target: &str) -> Result<BranchPoint, String> {
    let repo = gix::discover(path).map_err(|e| format!("open {path:?}: {e}"))?;
    let base_id = repo
        .rev_parse_single(base)
        .map_err(|e| format!("{base}: {e}"))?
        .detach();
    let target_id = find_commit(&repo, target)?.id;
    let point = repo
        .merge_base(base_id, target_id)
        .map_err(|e| format!("no branch point of {base} and {target}: {e}"))?
        .ok_or_else(|| {
            format!(
                "no branch point of {base} and {target}: Could not find a merge-base between commits {base_id} and {target_id}"
            )
        })?;
    let commit = find_commit(&repo, &point.to_string())?;
    let author = commit.author().map_err(|e| format!("author: {e}"))?;
    Ok(BranchPoint {
        id: point.to_string(),
        summary: commit
            .message()
            .map(|m| m.summary().to_string())
            .unwrap_or_default(),
        author: author.name.to_string(),
        time: author.time().map(|t| t.seconds).unwrap_or(0),
    })
}

/// Diff every file that differs between commits `base` and `target`, as
/// changes from `base` to `target` (ADR 0035).
pub fn read_range_diff(path: &Path, base: &str, target: &str) -> Result<Vec<FileDiff>, String> {
    let repo = gix::discover(path).map_err(|e| format!("open {path:?}: {e}"))?;
    let old = find_commit(&repo, base)?
        .tree()
        .map_err(|e| format!("tree: {e}"))?;
    let new = find_commit(&repo, target)?
        .tree()
        .map_err(|e| format!("tree: {e}"))?;
    diff_trees(&repo, &old, &new)
}

/// Diff every file that differs between two trees, in one pass.
fn diff_trees(
    repo: &gix::Repository,
    old: &gix::Tree<'_>,
    new: &gix::Tree<'_>,
) -> Result<Vec<FileDiff>, String> {
    let mut attributes = DiffAttributes::of(repo);
    changed_files(repo, old, new)?
        .into_iter()
        .map(|file| {
            diff_blobs(&mut attributes, repo, old, new, &file.path)?
                .ok_or_else(|| format!("{} vanished while diffing", file.path))
        })
        .collect()
}

pub(super) fn find_commit<'repo>(
    repo: &'repo gix::Repository,
    id: &str,
) -> Result<gix::Commit<'repo>, String> {
    let oid = gix::ObjectId::from_hex(id.as_bytes()).map_err(|e| format!("bad id {id}: {e}"))?;
    repo.find_object(oid)
        .map_err(|e| format!("commit {id} not found: {e}"))?
        .try_into_commit()
        .map_err(|e| format!("{id} is not a commit: {e}"))
}

/// Diff the blobs at `file` between two trees; `None` when neither side has it.
fn diff_blobs(
    attributes: &mut DiffAttributes,
    repo: &gix::Repository,
    parent_tree: &gix::Tree<'_>,
    tree: &gix::Tree<'_>,
    file: &str,
) -> Result<Option<FileDiff>, String> {
    let old = blob_at(repo, parent_tree, file)?;
    let new = blob_at(repo, tree, file)?;
    let status = match (&old, &new) {
        (None, None) => return Ok(None),
        (None, Some(_)) => "A",
        (Some(_), None) => "D",
        (Some(_), Some(_)) => "M",
    };
    let old = old.unwrap_or_default();
    let new = new.unwrap_or_default();
    let binary = attributes.binary(file, &old, &new);
    Ok(Some(FileDiff {
        path: file.to_string(),
        status: status.to_string(),
        binary,
        text: if binary {
            String::new()
        } else {
            unified(&old, &new)
        },
        lines: Some(line_count(&new)),
    }))
}

fn first_parent_tree<'repo>(
    repo: &'repo gix::Repository,
    commit: &gix::Commit<'repo>,
) -> Result<gix::Tree<'repo>, String> {
    match commit.parent_ids().next() {
        Some(parent) => repo
            .find_object(parent)
            .map_err(|e| format!("parent: {e}"))?
            .try_into_commit()
            .map_err(|e| format!("parent: {e}"))?
            .tree()
            .map_err(|e| format!("parent tree: {e}")),
        None => Ok(repo.empty_tree()),
    }
}

/// The blob contents at `path` inside `tree`, if a file exists there.
pub(super) fn blob_at(
    repo: &gix::Repository,
    tree: &gix::Tree<'_>,
    path: &str,
) -> Result<Option<Vec<u8>>, String> {
    let Some(id) = blob_id_at(tree, path)? else {
        return Ok(None);
    };
    load_blob(repo, id, path).map(Some)
}

/// The id of the blob at `path` inside `tree`, if a file exists there.
pub(super) fn blob_id_at(
    tree: &gix::Tree<'_>,
    path: &str,
) -> Result<Option<gix::ObjectId>, String> {
    let Some(entry) = tree
        .lookup_entry_by_path(path)
        .map_err(|e| format!("lookup {path}: {e}"))?
    else {
        return Ok(None);
    };
    Ok(entry.mode().is_blob().then(|| entry.object_id()))
}

/// The contents of blob `id`, found at `path`.
pub(super) fn load_blob(
    repo: &gix::Repository,
    id: gix::ObjectId,
    path: &str,
) -> Result<Vec<u8>, String> {
    let blob = repo
        .find_object(id)
        .map_err(|e| format!("blob {path}: {e}"))?
        .try_into_blob()
        .map_err(|e| format!("{path} is not a blob: {e}"))?;
    Ok(blob.data.clone())
}

/// The unified hunks between two blobs, in the `git diff -u` text form.
pub(super) fn unified(old: &[u8], new: &[u8]) -> String {
    use gix::diff::blob::{
        unified_diff::{ConsumeHunk, ContextSize, DiffLineKind, HunkHeader},
        Algorithm, Diff, InternedInput, UnifiedDiff,
    };

    /// Renders each hunk in the classic `git diff -u` text form.
    struct Collect(String);
    impl ConsumeHunk for Collect {
        type Out = String;
        fn consume_hunk(
            &mut self,
            header: HunkHeader,
            lines: &[(DiffLineKind, &[u8])],
        ) -> std::io::Result<()> {
            use std::fmt::Write;
            let _ = writeln!(
                self.0,
                "@@ -{},{} +{},{} @@",
                header.before_hunk_start,
                header.before_hunk_len,
                header.after_hunk_start,
                header.after_hunk_len,
            );
            for (kind, content) in lines {
                self.0.push(match kind {
                    DiffLineKind::Context => ' ',
                    DiffLineKind::Add => '+',
                    DiffLineKind::Remove => '-',
                });
                let text = String::from_utf8_lossy(content);
                self.0.push_str(text.strip_suffix('\n').unwrap_or(&text));
                self.0.push('\n');
            }
            Ok(())
        }
        fn finish(self) -> String {
            self.0
        }
    }

    let old = String::from_utf8_lossy(old);
    let new = String::from_utf8_lossy(new);
    let input = InternedInput::new(old.as_ref(), new.as_ref());
    let diff = Diff::compute(Algorithm::Histogram, &input);
    UnifiedDiff::new(
        &diff,
        &input,
        Collect(String::new()),
        ContextSize::default(),
    )
    .consume()
    .unwrap_or_default()
}

/// The files that differ from tree `old` to tree `new`, with line counts.
fn changed_files(
    repo: &gix::Repository,
    old: &gix::Tree<'_>,
    new: &gix::Tree<'_>,
) -> Result<Vec<FileChange>, String> {
    let mut attributes = DiffAttributes::of(repo);

    let mut files = Vec::new();
    old.changes()
        .map_err(|e| format!("diff: {e}"))?
        .for_each_to_obtain_tree(new, |change| {
            if let Some(file) = file_change(&mut attributes, repo, change) {
                files.push(file);
            }
            Ok(std::ops::ControlFlow::Continue(()))
        })
        .map_err(|e| format!("diff: {e}"))?;
    Ok(files)
}

/// One changed file with its line counts, taken from the raw blobs exactly
/// as the diff pane shows them: a line whose ending changed counts as
/// changed, as it does for `git diff`.
fn file_change(
    attributes: &mut DiffAttributes,
    repo: &gix::Repository,
    change: gix::object::tree::diff::Change<'_, '_, '_>,
) -> Option<FileChange> {
    use gix::object::tree::diff::Change;

    if !change.entry_mode().is_blob() {
        return None;
    }
    let blob = |oid: gix::ObjectId| {
        repo.find_object(oid)
            .map(|o| o.data.clone())
            .unwrap_or_default()
    };
    let (status, old, new) = match change {
        Change::Addition { id, .. } => ("A", Vec::new(), blob(id.detach())),
        Change::Deletion { id, .. } => ("D", blob(id.detach()), Vec::new()),
        Change::Modification {
            previous_id, id, ..
        } => ("M", blob(previous_id.detach()), blob(id.detach())),
        Change::Rewrite { source_id, id, .. } => ("R", blob(source_id.detach()), blob(id.detach())),
    };
    let path = change.location().to_string();
    let binary = attributes.binary(&path, &old, &new);
    let (additions, deletions) = if binary {
        (0, 0)
    } else {
        line_counts(&old, &new)
    };
    Some(FileChange {
        path,
        status: status.to_string(),
        additions,
        deletions,
        eol_only: status == "M" && differ_only_in_line_endings(&old, &new),
        binary,
    })
}

/// Added and removed lines between two text blobs.
fn line_counts(old: &[u8], new: &[u8]) -> (usize, usize) {
    use gix::diff::blob::{Algorithm, Diff, InternedInput};

    let old = String::from_utf8_lossy(old);
    let new = String::from_utf8_lossy(new);
    let input = InternedInput::new(old.as_ref(), new.as_ref());
    let diff = Diff::compute(Algorithm::Histogram, &input);
    (
        diff.count_additions() as usize,
        diff.count_removals() as usize,
    )
}

/// The two contents are different, but identical once every CR that ends a
/// line is dropped.
fn differ_only_in_line_endings(old: &[u8], new: &[u8]) -> bool {
    fn without_cr_before_lf(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len());
        for (i, &b) in data.iter().enumerate() {
            if b == b'\r' && data.get(i + 1) == Some(&b'\n') {
                continue;
            }
            out.push(b);
        }
        out
    }
    old != new && without_cr_before_lf(old) == without_cr_before_lf(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_carriage_return_inside_a_line_is_a_real_change() {
        assert!(differ_only_in_line_endings(b"a\r\nb\n", b"a\nb\n"));
        assert!(!differ_only_in_line_endings(b"a\rb\n", b"ab\n"));
        assert!(!differ_only_in_line_endings(b"a\n", b"a\n"));
    }
}
