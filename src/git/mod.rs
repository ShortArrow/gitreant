//! Adapter over `gix` that reads a local repository into plain data the rest of
//! the app can consume. Isolates the (evolving) gitoxide API from the domain.

mod avatar;
mod branch;
mod command;
mod detail;
mod diff_attributes;
mod diffstat;
mod fetch;
mod file;
mod gpg;
mod prs;
mod repo;
mod status;
mod submodule;
mod tag;
mod uncommitted;
mod verify;
mod version;
mod worktrees;

pub use avatar::{avatar_search_command, gh_search_avatar, noreply_avatar_url};
pub use branch::{
    checkout, checkout_command, checkout_detached, checkout_detached_command, create_branch,
    create_branch_command, merge, merge_command,
};
pub(crate) use command::hide_console;
pub use detail::{
    merge_base, read_commit, read_commit_body, read_commit_diff, read_file_diff, read_range_diff,
    BranchPoint, CommitDetail, FileChange, FileDiff,
};
pub use diffstat::{count_command, count_lines, LineCount};
pub use fetch::{fetch_command, fetch_remotes, tag_remotes, RemoteTagList};
pub use file::read_file;
pub use gpg::{git_gpg, GitGpg};
pub use prs::{
    gh_available, list_merged_prs, list_prs, merged_pr_command, pr_command, MergedPullRequest,
    PullRequest,
};
pub use repo::{
    discover_repo, github_web_url, read_repo, read_repo_with_progress, CommitMeta, RefInfo,
    RepoData,
};
pub use status::{read_status, RepoStatus};
pub use submodule::{gitlink_updates, read_submodules, GitlinkUpdate, Submodule};
pub use tag::{create_tag, create_tag_command, delete_tag, delete_tag_command};
pub use uncommitted::{
    opens_in_working_tree, read_uncommitted, read_uncommitted_diff, read_uncommitted_diffs,
    uncommitted_paths, UncommittedPath, UNCOMMITTED_ID,
};
pub use verify::{
    git_available, gpg_available, verification_state, verify_command, verify_signatures,
    SignatureCheck,
};
pub use version::{git_version, too_old};
pub use worktrees::{read_worktrees, Worktree};
