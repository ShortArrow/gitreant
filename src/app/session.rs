//! The set of repositories currently on display.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;

use crate::git::{
    count_command, count_lines, discover_repo, git_available, gpg_available,
    read_repo_with_progress, uncommitted_paths, verification_state, verify_command,
    verify_signatures, LineCount, RepoData, SignatureCheck,
};

use super::view::{build_view, CommitStat, RepoView};

/// A commit to count, with its first parent (none for a root commit).
pub type CountTarget = (String, Option<String>);

/// What a view read left for the background to finish, in display order.
#[derive(Debug, Default, PartialEq)]
pub struct Pending {
    /// Signed commits with no verdict yet (ADR 0037).
    pub signatures: Vec<String>,
    /// Commits not counted yet (ADR 0041).
    pub counts: Vec<CountTarget>,
}

/// An external command a signature check ran, so the server can log it.
#[derive(Debug, Clone)]
pub struct ExecutedCommand {
    /// The repository id (canonical path) the command ran in.
    pub repo: String,
    pub command: String,
    pub ok: bool,
    /// stderr on failure, empty on success.
    pub message: String,
}

/// How a repository came to be shown (ADR 0039).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Via {
    /// Given when the server started.
    Startup,
    /// Added by a request without `Origin`, such as the CLI handing a path
    /// to a running server.
    Cli,
    /// Added from the server's own page.
    Browser,
}

/// When and how a repository came to be shown.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Added {
    pub via: Via,
    /// Why the page added it (`add`, `submodule` or `worktree`), as the page
    /// claims; absent for anything but a browser.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Unix seconds.
    pub at: i64,
}

impl Added {
    /// Added this moment.
    pub fn now(via: Via, reason: Option<&str>) -> Self {
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs() as i64);
        Self {
            via,
            reason: reason.map(str::to_string),
            at,
        }
    }
}

/// An ordered, de-duplicated set of repository roots. Repository contents are
/// re-read on demand so the views always reflect the current state on disk.
#[derive(Default)]
pub struct Session {
    paths: Vec<PathBuf>,
    /// How each repository in `paths` came, kept from its first add.
    added: HashMap<PathBuf, Added>,
    /// Raw `%G?` status and `%GK` key id per commit id. Commits are
    /// immutable, so a verdict is kept until
    /// [`Session::clear_verify_cache`] forgets it, as after a keyring change.
    verify_cache: HashMap<String, SignatureCheck>,
    /// Bumped whenever the cache is cleared, so a check that started
    /// before cannot store verdicts from the old keyring.
    verify_generation: u64,
    /// Lines added and deleted per commit id, or none when the commit
    /// could not be counted. A commit never changes, so neither does this.
    line_counts: HashMap<String, Option<LineCount>>,
}

impl Session {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add the repository containing `path`. Returns `Ok(true)` if it was newly
    /// added, `Ok(false)` if it was already present. Either way the returned id
    /// (canonical path string, matching `RepoView::id`) identifies the repository.
    pub fn add(&mut self, path: &Path) -> Result<(String, bool), String> {
        self.add_from(path, Added::now(Via::Startup, None))
    }

    /// [`Session::add`], recording how the repository came; a repository
    /// already present keeps the record of its first add.
    pub fn add_from(&mut self, path: &Path, added: Added) -> Result<(String, bool), String> {
        let root = discover_repo(path)?;
        let key = canonical(&root);
        let id = key.to_string_lossy().into_owned();
        if self.paths.iter().any(|p| p == &key) {
            return Ok((id, false));
        }
        self.added.insert(key.clone(), added);
        self.paths.push(key);
        Ok((id, true))
    }

    /// Remove the repository identified by `id` (its canonical path string, as
    /// exposed in `RepoView::id`). Returns whether anything was removed.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.paths.len();
        self.paths.retain(|p| p.to_string_lossy() != id);
        self.added.retain(|p, _| p.to_string_lossy() != id);
        before != self.paths.len()
    }

    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }

    /// The root path of the repository identified by `id`, if displayed.
    pub fn path_of(&self, id: &str) -> Option<&PathBuf> {
        self.paths.iter().find(|p| p.to_string_lossy() == id)
    }

    /// How the repository identified by `id` came, while it is shown.
    pub fn added_of(&self, id: &str) -> Option<&Added> {
        self.path_of(id).and_then(|path| self.added.get(path))
    }

    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    /// Forget every cached signature verdict so the next view read verifies
    /// them again — e.g. after the local gpg keyring gained a missing key.
    pub fn clear_verify_cache(&mut self) {
        self.verify_cache.clear();
        self.verify_generation += 1;
    }

    /// The cache's current generation, taken before a check starts.
    pub fn verify_generation(&self) -> u64 {
        self.verify_generation
    }

    /// Cache the verdicts a check that began at `generation` found for
    /// `ids`; an id it found nothing for is settled as "no verdict", so a
    /// broken gpg setup does not re-run (and re-log) the check on every
    /// read. Stores nothing, and returns false, when the cache was cleared
    /// since.
    pub fn store_verdicts(
        &mut self,
        generation: u64,
        ids: &[String],
        mut verdicts: HashMap<String, SignatureCheck>,
    ) -> bool {
        if generation != self.verify_generation {
            return false;
        }
        for id in ids {
            let verdict = verdicts.remove(id).unwrap_or(('?', None));
            self.verify_cache.insert(id.clone(), verdict);
        }
        true
    }

    /// Keep the counts a batch found for `ids`; an id it found nothing for
    /// is settled as uncountable, so a failing count is not retried (and
    /// re-announced) on every read.
    pub fn store_counts(&mut self, ids: &[String], mut counts: HashMap<String, LineCount>) {
        for id in ids {
            self.line_counts.insert(id.clone(), counts.remove(id));
        }
    }
}

/// Read one repository and build its view, reporting the running commit
/// count while the walk proceeds. Signatures are not checked here
/// (ADR 0037): the view carries the verdicts already cached, and the signed
/// commits still to check come back, in display order, for
/// [`verify_batch`]; so do the commits still to count, for
/// [`count_batch`] (ADR 0041).
///
/// The session is locked only around its shared caches — never across the
/// repository read — so commit-detail and diff requests stay responsive
/// while a large repository is analyzed.
pub fn read_view(
    session: &Mutex<Session>,
    path: &Path,
    on_commits: impl FnMut(usize),
) -> (RepoView, Pending) {
    read_view_with(session, path, ExternalTools::detect(), on_commits)
}

/// Which of the external tools a read leaves work to are found, by what
/// the missing one stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalTools {
    /// Everything the background work runs is found.
    All,
    /// No gpg answers; signatures are only shown as present.
    NoGpg,
    /// No `git` answers, so neither signatures nor line counts can be had
    /// (ADR 0084).
    NoGit,
}

impl ExternalTools {
    /// The tools this process finds, looked up once per process.
    pub fn detect() -> Self {
        let git = git_available();
        Self::from_found(git, git && gpg_available())
    }

    /// The state for `git` found or not and gpg answering or not.
    fn from_found(git: bool, gpg: bool) -> Self {
        match (git, gpg) {
            (false, _) => ExternalTools::NoGit,
            (true, false) => ExternalTools::NoGpg,
            (true, true) => ExternalTools::All,
        }
    }
}

/// [`read_view`], told which external tools are found; a signature check
/// is left pending only when they all are.
fn read_view_with(
    session: &Mutex<Session>,
    path: &Path,
    tools: ExternalTools,
    mut on_commits: impl FnMut(usize),
) -> (RepoView, Pending) {
    // Forward the walk's running count sparsely: the server throttles by
    // time on top, this only bounds the callback overhead. 64 is
    // fine-grained enough that even a medium repository surfaces a moving
    // counter.
    let walked = read_repo_with_progress(path, |commits| {
        if commits % 64 == 0 {
            on_commits(commits);
        }
    });
    match walked {
        Ok(mut data) => {
            on_commits(data.commits.len());
            let signatures = stamp_verdicts(session, &mut data, tools == ExternalTools::All);
            // Whatever the working tree holds against HEAD rides above it
            // as one synthetic row; the count is all the view needs.
            let uncommitted = uncommitted_paths(path).len();
            let mut view = build_view(path, &data, uncommitted);
            let waiting: HashSet<&str> = signatures.iter().map(String::as_str).collect();
            for commit in &mut view.commits {
                commit.verifying = waiting.contains(commit.id.as_str());
            }
            let mut counts = stamp_counts(session, &mut view);
            if tools == ExternalTools::NoGit {
                counts.clear();
                view.git_missing = true;
            }
            (view, Pending { signatures, counts })
        }
        Err(message) => (RepoView::error(path, message), Pending::default()),
    }
}

/// Stamp every commit with its known count and return the commits with
/// none yet, with their first parents, in display order. The uncommitted
/// row is no commit and is never counted.
fn stamp_counts(session: &Mutex<Session>, view: &mut RepoView) -> Vec<CountTarget> {
    let session = session.lock().expect("session mutex");
    let mut pending = Vec::new();
    for commit in view.commits.iter_mut().filter(|c| c.uncommitted.is_none()) {
        match session.line_counts.get(&commit.id) {
            Some(count) => {
                commit.stat = count.map(|(added, deleted)| CommitStat { added, deleted });
            }
            None => pending.push((commit.id.clone(), commit.parents.first().cloned())),
        }
    }
    pending
}

/// Stamp every signed commit with its cached verdict and return the signed
/// commits with none yet, in display order — none when `can_verify` is
/// false.
fn stamp_verdicts(session: &Mutex<Session>, data: &mut RepoData, can_verify: bool) -> Vec<String> {
    let session = session.lock().expect("session mutex");
    let mut pending = Vec::new();
    for commit in data.commits.iter_mut().filter(|c| c.signature.is_some()) {
        match session.verify_cache.get(&commit.id) {
            Some((status, key)) => {
                commit.verified = verification_state(*status);
                commit.signature_key = key.clone();
            }
            None if can_verify => pending.push(commit.id.clone()),
            None => {}
        }
    }
    pending
}

/// Check the signatures of `ids` via the git/gpg CLI (ADR 0011) and cache
/// the verdicts, unless the cache was cleared while the check ran. Returns
/// the command, for the server's command log.
pub fn verify_batch(session: &Mutex<Session>, path: &Path, ids: &[String]) -> ExecutedCommand {
    let generation = session.lock().expect("session mutex").verify_generation();
    let result = verify_signatures(path, ids);
    let (verdicts, ok, message) = match result {
        Ok(verdicts) => (verdicts, true, String::new()),
        Err(message) => (HashMap::new(), false, message),
    };
    session
        .lock()
        .expect("session mutex")
        .store_verdicts(generation, ids, verdicts);
    ExecutedCommand {
        repo: path.to_string_lossy().into_owned(),
        command: verify_command(path, ids),
        ok,
        message,
    }
}

/// Count the lines `commits` added and deleted via the git CLI (ADR 0041)
/// and keep the counts. Returns the command, for the server's command log.
pub fn count_batch(
    session: &Mutex<Session>,
    path: &Path,
    commits: &[CountTarget],
) -> ExecutedCommand {
    let (counts, ok, message) = match count_lines(path, commits) {
        Ok(counts) => (counts, true, String::new()),
        Err(message) => (HashMap::new(), false, message),
    };
    let ids: Vec<String> = commits.iter().map(|(id, _)| id.clone()).collect();
    session
        .lock()
        .expect("session mutex")
        .store_counts(&ids, counts);
    ExecutedCommand {
        repo: path.to_string_lossy().into_owned(),
        command: count_command(path, commits.len()),
        ok,
        message,
    }
}

/// What a count settled for one commit, as a read would stamp it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CountedCommit {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stat: Option<CommitStat>,
}

/// What a check settled for one signed commit, as a read would stamp it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VerifiedCommit {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verified: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature_key: Option<String>,
}

/// The counts kept for `commits`, in their order; a commit not counted yet
/// is left out.
pub fn counted(session: &Mutex<Session>, commits: &[CountTarget]) -> Vec<CountedCommit> {
    let session = session.lock().expect("session mutex");
    commits
        .iter()
        .filter_map(|(id, _)| {
            let count = session.line_counts.get(id)?;
            Some(CountedCommit {
                id: id.clone(),
                stat: count.map(|(added, deleted)| CommitStat { added, deleted }),
            })
        })
        .collect()
}

/// The verdicts cached for `ids`, in their order; a commit not checked yet,
/// or checked before the cache was cleared, is left out.
pub fn verified(session: &Mutex<Session>, ids: &[String]) -> Vec<VerifiedCommit> {
    let session = session.lock().expect("session mutex");
    ids.iter()
        .filter_map(|id| {
            let (status, key) = session.verify_cache.get(id)?;
            Some(VerifiedCommit {
                id: id.clone(),
                verified: verification_state(*status),
                signature_key: key.clone(),
            })
        })
        .collect()
}

/// Best-effort canonical form for de-duplication and display; falls back to
/// the input when the path cannot be canonicalized.
pub fn canonical(path: &Path) -> PathBuf {
    strip_verbatim(fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()))
}

/// On Windows `fs::canonicalize` returns verbatim paths (`\\?\C:\...`,
/// `\\?\UNC\server\share\...`); strip the prefix so ids stay human-readable.
fn strip_verbatim(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn init_repo(dir: &Path) {
        Command::new("git")
            .current_dir(dir)
            .args(["init", "-q"])
            .status()
            .unwrap();
    }

    #[test]
    fn adding_same_repo_twice_is_deduplicated() {
        let tmp = tempfile::tempdir().unwrap();
        init_repo(tmp.path());

        let mut session = Session::new();
        assert!(session.add(tmp.path()).unwrap().1);
        // Adding a subpath resolves to the same repository root.
        assert!(!session.add(tmp.path()).unwrap().1);
        assert_eq!(session.paths().len(), 1);
    }

    #[test]
    fn removing_by_id_drops_the_repository() {
        let tmp = tempfile::tempdir().unwrap();
        init_repo(tmp.path());

        let mut session = Session::new();
        session.add(tmp.path()).unwrap();
        let id = session.paths()[0].to_string_lossy().into_owned();

        assert!(session.remove(&id));
        assert!(session.is_empty());
        // Removing again is a no-op.
        assert!(!session.remove(&id));
    }

    #[test]
    fn repo_id_has_no_windows_verbatim_prefix() {
        let tmp = tempfile::tempdir().unwrap();
        init_repo(tmp.path());

        let mut session = Session::new();
        let (id, _) = session.add(tmp.path()).unwrap();
        assert!(
            !id.starts_with(r"\\?\"),
            "id should be human-readable, got {id}"
        );
    }

    #[test]
    fn strip_verbatim_handles_drive_and_unc_prefixes() {
        assert_eq!(
            strip_verbatim(PathBuf::from(r"\\?\C:\repos\demo")),
            PathBuf::from(r"C:\repos\demo")
        );
        assert_eq!(
            strip_verbatim(PathBuf::from(r"\\?\UNC\server\share\demo")),
            PathBuf::from(r"\\server\share\demo")
        );
        assert_eq!(
            strip_verbatim(PathBuf::from("/plain/path")),
            PathBuf::from("/plain/path")
        );
    }

    #[test]
    fn read_view_builds_the_view_of_one_repository() {
        let tmp = tempfile::tempdir().unwrap();
        init_repo(tmp.path());
        let mut session = Session::new();
        session.add(tmp.path()).unwrap();
        let path = session.paths()[0].clone();

        let (view, pending) = read_view(&Mutex::new(session), &path, |_| {});
        assert!(view.error.is_none());
        assert_eq!(view.commits.len(), 0);
        assert_eq!(pending, Pending::default());
    }

    /// A repository with an unsigned root and a tip carrying a gpgsig header
    /// nothing can verify; returns its path and the tip's id.
    fn fake_signed_repo(dir: &Path) -> (PathBuf, String) {
        let git = |args: &[&str], input: Option<&str>| -> String {
            let mut child = Command::new("git")
                .current_dir(dir)
                .args(args)
                .env("GIT_AUTHOR_NAME", "T")
                .env("GIT_AUTHOR_EMAIL", "t@e.com")
                .env("GIT_COMMITTER_NAME", "T")
                .env("GIT_COMMITTER_EMAIL", "t@e.com")
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            if let Some(input) = input {
                use std::io::Write;
                child
                    .stdin
                    .take()
                    .unwrap()
                    .write_all(input.as_bytes())
                    .unwrap();
            }
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success(), "git {args:?} failed");
            String::from_utf8(out.stdout).unwrap().trim().to_string()
        };
        git(&["init", "-q", "-b", "main"], None);
        git(
            &[
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "base",
            ],
            None,
        );
        let tree = git(&["rev-parse", "HEAD^{tree}"], None);
        let parent = git(&["rev-parse", "HEAD"], None);
        let raw = [
            format!("tree {tree}"),
            format!("parent {parent}"),
            "author T <t@e.com> 1700000100 +0000".to_string(),
            "committer T <t@e.com> 1700000100 +0000".to_string(),
            "gpgsig -----BEGIN PGP SIGNATURE-----".to_string(),
            " fake".to_string(),
            " -----END PGP SIGNATURE-----".to_string(),
            String::new(),
            "signed tip".to_string(),
            String::new(),
        ]
        .join("\n");
        let tip = git(
            &[
                "hash-object",
                "-w",
                "-t",
                "commit",
                "--literally",
                "--stdin",
            ],
            Some(&raw),
        );
        git(&["update-ref", "refs/heads/main", &tip], None);
        (canonical(dir), tip)
    }

    #[test]
    fn a_read_leaves_unchecked_signatures_pending_for_later() {
        let tmp = tempfile::tempdir().unwrap();
        let (path, tip) = fake_signed_repo(tmp.path());
        let session = Mutex::new(Session::new());

        let (view, pending) = read_view_with(&session, &path, ExternalTools::All, |_| {});
        assert_eq!(pending.signatures, vec![tip.clone()]);
        let verifying =
            |view: &RepoView, id: &str| view.commits.iter().find(|c| c.id == id).unwrap().verifying;
        assert!(verifying(&view, &tip));
        assert_eq!(view.commits.iter().filter(|c| c.verifying).count(), 1);

        // Without gpg nothing can be checked, so nothing waits.
        let (view, pending) = read_view_with(&session, &path, ExternalTools::NoGpg, |_| {});
        assert!(pending.signatures.is_empty());
        assert!(!verifying(&view, &tip));
    }

    #[test]
    fn a_read_leaves_uncounted_commits_pending_until_a_batch_counts_them() {
        let tmp = tempfile::tempdir().unwrap();
        let (path, tip) = fake_signed_repo(tmp.path());
        let session = Mutex::new(Session::new());

        let (view, pending) = read_view_with(&session, &path, ExternalTools::NoGpg, |_| {});
        let base = view
            .commits
            .iter()
            .find(|c| c.id != tip)
            .unwrap()
            .id
            .clone();
        assert_eq!(
            pending.counts,
            vec![(tip.clone(), Some(base.clone())), (base.clone(), None)]
        );
        assert!(view.commits.iter().all(|c| c.stat.is_none()));

        let executed = count_batch(&session, &path, &pending.counts);
        assert!(executed.ok, "{}", executed.message);
        assert!(executed.command.contains("diff-tree"));
        let (view, pending) = read_view_with(&session, &path, ExternalTools::NoGpg, |_| {});
        assert!(pending.counts.is_empty());
        let stat = view.commits.iter().find(|c| c.id == tip).unwrap().stat;
        assert_eq!(
            stat,
            Some(CommitStat {
                added: 0,
                deleted: 0
            })
        );
    }

    #[test]
    fn a_count_that_fails_is_not_tried_again() {
        let tmp = tempfile::tempdir().unwrap();
        let (path, tip) = fake_signed_repo(tmp.path());
        let session = Mutex::new(Session::new());
        let missing = tmp.path().join("missing");

        let executed = count_batch(&session, &missing, &[(tip.clone(), None)]);
        assert!(!executed.ok);
        let (view, pending) = read_view_with(&session, &path, ExternalTools::NoGpg, |_| {});
        assert!(!pending.counts.iter().any(|(id, _)| id == &tip));
        assert!(view
            .commits
            .iter()
            .find(|c| c.id == tip)
            .unwrap()
            .stat
            .is_none());
    }

    #[test]
    fn a_cached_verdict_is_stamped_and_no_longer_pending() {
        let tmp = tempfile::tempdir().unwrap();
        let (path, tip) = fake_signed_repo(tmp.path());
        let session = Mutex::new(Session::new());
        {
            let mut session = session.lock().unwrap();
            let generation = session.verify_generation();
            let verdicts = HashMap::from([(tip.clone(), ('G', Some("ABCD1234".to_string())))]);
            assert!(session.store_verdicts(generation, std::slice::from_ref(&tip), verdicts));
        }

        let (view, pending) = read_view_with(&session, &path, ExternalTools::All, |_| {});
        assert!(pending.signatures.is_empty());
        let commit = view.commits.iter().find(|c| c.id == tip).unwrap();
        assert_eq!(commit.verified, Some(true));
        assert_eq!(commit.signature_key.as_deref(), Some("ABCD1234"));
        assert!(!commit.verifying);
    }

    #[test]
    fn without_git_nothing_else_counts() {
        assert_eq!(ExternalTools::from_found(false, true), ExternalTools::NoGit);
        assert_eq!(
            ExternalTools::from_found(false, false),
            ExternalTools::NoGit
        );
        assert_eq!(ExternalTools::from_found(true, false), ExternalTools::NoGpg);
        assert_eq!(ExternalTools::from_found(true, true), ExternalTools::All);
    }

    #[test]
    fn without_git_a_read_leaves_nothing_pending_and_says_why() {
        let tmp = tempfile::tempdir().unwrap();
        let (path, tip) = fake_signed_repo(tmp.path());
        let session = Mutex::new(Session::new());

        let (view, pending) = read_view_with(&session, &path, ExternalTools::NoGit, |_| {});
        assert!(pending.signatures.is_empty());
        assert!(pending.counts.is_empty());
        assert!(view.git_missing);
        assert!(!view.commits.iter().find(|c| c.id == tip).unwrap().verifying);

        for tools in [ExternalTools::NoGpg, ExternalTools::All] {
            let (view, pending) = read_view_with(&session, &path, tools, |_| {});
            assert!(!view.git_missing, "{tools:?}");
            assert!(!pending.counts.is_empty(), "{tools:?}");
        }
    }

    #[test]
    fn a_counted_batch_tells_what_a_read_would_show() {
        let tmp = tempfile::tempdir().unwrap();
        let (path, _) = fake_signed_repo(tmp.path());
        let session = Mutex::new(Session::new());
        let (_, pending) = read_view_with(&session, &path, ExternalTools::NoGpg, |_| {});
        assert!(counted(&session, &pending.counts).is_empty());

        count_batch(&session, &path, &pending.counts);
        let (view, _) = read_view_with(&session, &path, ExternalTools::NoGpg, |_| {});
        let shown: Vec<CountedCommit> = view
            .commits
            .iter()
            .filter(|c| c.uncommitted.is_none())
            .map(|c| CountedCommit {
                id: c.id.clone(),
                stat: c.stat,
            })
            .collect();
        assert_eq!(shown.len(), 2);
        assert_eq!(counted(&session, &pending.counts), shown);
    }

    #[test]
    fn a_checked_batch_tells_each_verdict_it_cached() {
        let session = Mutex::new(Session::new());
        let [good, bad, unknown, unchecked] = ["a", "b", "c", "d"].map(|c| c.repeat(40));
        {
            let mut session = session.lock().unwrap();
            let generation = session.verify_generation();
            let verdicts = HashMap::from([
                (good.clone(), ('G', Some("ABCD1234".to_string()))),
                (bad.clone(), ('B', None)),
            ]);
            let ids = [good.clone(), bad.clone(), unknown.clone()];
            assert!(session.store_verdicts(generation, &ids, verdicts));
        }
        let ids = [good.clone(), bad.clone(), unknown.clone(), unchecked];
        assert_eq!(
            verified(&session, &ids),
            vec![
                VerifiedCommit {
                    id: good,
                    verified: Some(true),
                    signature_key: Some("ABCD1234".to_string()),
                },
                VerifiedCommit {
                    id: bad,
                    verified: Some(false),
                    signature_key: None,
                },
                VerifiedCommit {
                    id: unknown,
                    verified: None,
                    signature_key: None,
                },
            ]
        );
    }

    #[test]
    fn verdicts_from_before_a_cleared_cache_are_dropped() {
        let mut session = Session::new();
        let generation = session.verify_generation();
        session.clear_verify_cache();
        let ids = vec!["a".repeat(40)];
        assert!(!session.store_verdicts(generation, &ids, HashMap::new()));
        assert!(session.verify_cache.is_empty());

        // A run that misses a commit still settles it, as "no verdict".
        let generation = session.verify_generation();
        assert!(session.store_verdicts(generation, &ids, HashMap::new()));
        assert_eq!(session.verify_cache.get(&ids[0]), Some(&('?', None)));
    }

    #[test]
    fn a_new_session_is_empty_until_a_repository_is_added() {
        let tmp = tempfile::tempdir().unwrap();
        init_repo(tmp.path());
        let mut session = Session::new();

        assert!(session.is_empty());
        session.add(tmp.path()).unwrap();
        assert!(!session.is_empty());
    }

    #[test]
    fn removing_one_repository_keeps_how_the_other_came() {
        let kept = tempfile::tempdir().unwrap();
        let removed = tempfile::tempdir().unwrap();
        init_repo(kept.path());
        init_repo(removed.path());
        let mut session = Session::new();
        let (kept_id, _) = session
            .add_from(kept.path(), Added::now(Via::Browser, Some("add")))
            .unwrap();
        let (removed_id, _) = session.add(removed.path()).unwrap();

        session.remove(&removed_id);

        assert_eq!(session.added_of(&kept_id).unwrap().via, Via::Browser);
    }

    /// A repository of `count` commits in one line, written by one
    /// `git fast-import`.
    fn linear_repo(dir: &Path, count: usize) {
        use std::io::Write;
        init_repo(dir);
        let mut stream = String::new();
        for n in 1..=count {
            stream.push_str("commit refs/heads/line\n");
            stream.push_str(&format!("mark :{n}\n"));
            stream.push_str(&format!(
                "committer Tester <tester@example.com> {} +0000\n",
                1_700_000_000 + n
            ));
            stream.push_str("data 2\nc\n");
            if n > 1 {
                stream.push_str(&format!("from :{}\n", n - 1));
            }
            stream.push('\n');
        }
        let mut child = Command::new("git")
            .current_dir(dir)
            .args(["fast-import", "--quiet"])
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stream.as_bytes())
            .unwrap();
        assert!(child.wait().unwrap().success());
    }

    #[test]
    fn progress_is_reported_every_64_commits_and_at_the_end() {
        let tmp = tempfile::tempdir().unwrap();
        linear_repo(tmp.path(), 129);
        let session = Mutex::new(Session::new());
        let mut reported = Vec::new();

        let (view, _) = read_view_with(&session, tmp.path(), ExternalTools::NoGit, |commits| {
            reported.push(commits)
        });

        assert_eq!(view.total, 129);
        assert_eq!(reported, [64, 128, 129]);
    }

    #[test]
    fn a_repository_remembers_how_it_came() {
        let tmp = tempfile::tempdir().unwrap();
        init_repo(tmp.path());
        let mut session = Session::new();

        let (id, _) = session.add(tmp.path()).unwrap();
        assert_eq!(session.added_of(&id).unwrap().via, Via::Startup);
        // Adding it again keeps the first record.
        session
            .add_from(tmp.path(), Added::now(Via::Browser, Some("add")))
            .unwrap();
        assert_eq!(session.added_of(&id).unwrap().via, Via::Startup);

        session.remove(&id);
        assert!(session.added_of(&id).is_none());
        session
            .add_from(tmp.path(), Added::now(Via::Browser, Some("submodule")))
            .unwrap();
        let added = session.added_of(&id).unwrap();
        assert_eq!(added.via, Via::Browser);
        assert_eq!(added.reason.as_deref(), Some("submodule"));
        assert!(added.at > 1_700_000_000);
    }

    #[test]
    fn adding_non_repository_errors() {
        let tmp = tempfile::tempdir().unwrap();
        let mut session = Session::new();
        assert!(session.add(tmp.path()).is_err());
    }

    #[test]
    fn views_verify_signed_commits_via_gpg_and_report_the_command() {
        if !crate::git::gpg_available() {
            eprintln!("skipping: gpg is not on the PATH");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        // Forward slashes: an MSYS gpg (Git for Windows) treats a backslashed
        // GNUPGHOME as relative; both gpg flavors accept the C:/-style form.
        let home = tmp
            .path()
            .join("gnupg")
            .to_string_lossy()
            .replace('\\', "/");
        std::fs::create_dir(&home).unwrap();
        // The verification child processes inherit this process environment.
        std::env::set_var("GNUPGHOME", &home);

        let run = |dir: &Path, args: &[&str]| {
            Command::new(args[0])
                .args(&args[1..])
                .current_dir(dir)
                .env("GNUPGHOME", &home)
                .env("GIT_AUTHOR_NAME", "Tester")
                .env("GIT_AUTHOR_EMAIL", "tester@example.com")
                .env("GIT_COMMITTER_NAME", "Tester")
                .env("GIT_COMMITTER_EMAIL", "tester@example.com")
                .status()
                .unwrap()
                .success()
        };
        let sh = |dir: &Path, args: &[&str]| {
            assert!(run(dir, args), "command failed: {args:?}");
        };
        // An MSYS gpg (Git for Windows) cannot take a Windows GNUPGHOME even
        // with forward slashes; skip rather than fail on such setups.
        if !run(
            tmp.path(),
            &[
                "gpg",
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
        ) {
            eprintln!("skipping: this gpg cannot use the test GNUPGHOME");
            return;
        }

        let repo = tmp.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        sh(&repo, &["git", "init", "-q", "-b", "main"]);
        sh(
            &repo,
            &[
                "git",
                "-c",
                "user.signingkey=tester@example.com",
                "commit",
                "-S",
                "--allow-empty",
                "-q",
                "-m",
                "signed",
            ],
        );

        let mut session = Session::new();
        session.add(&repo).unwrap();
        let path = session.paths()[0].clone();
        let session = Mutex::new(session);

        // The read itself waits for nothing; the check runs as a batch.
        let (view, pending) = read_view(&session, &path, |_| {});
        assert_eq!(view.commits[0].signature.as_deref(), Some("openpgp"));
        assert_eq!(view.commits[0].verified, None);
        assert!(view.commits[0].verifying);
        let executed = verify_batch(&session, &path, &pending.signatures);
        assert!(executed.command.contains("%H %G?"));
        assert!(executed.ok);

        let (view, pending) = read_view(&session, &path, |_| {});
        assert!(pending.signatures.is_empty());
        assert!(!view.commits[0].verifying);
        assert_eq!(view.commits[0].verified, Some(true));
        let key = view.commits[0].signature_key.as_deref().unwrap_or("");
        assert!(
            key.len() >= 8 && key.chars().all(|c| c.is_ascii_hexdigit()),
            "expected a hex key id, got {key:?}"
        );
    }

    #[test]
    fn the_changes_row_is_never_left_to_count() {
        let tmp = tempfile::tempdir().unwrap();
        let (path, _) = fake_signed_repo(tmp.path());
        std::fs::write(tmp.path().join("new.txt"), "x\n").unwrap();
        let session = Mutex::new(Session::new());
        let (view, pending) = read_view_with(&session, &path, ExternalTools::NoGpg, |_| {});
        assert_eq!(view.commits[0].id, crate::git::UNCOMMITTED_ID);
        assert!(!pending.counts.is_empty());
        assert!(pending
            .counts
            .iter()
            .all(|(id, _)| id != crate::git::UNCOMMITTED_ID));
    }
}
