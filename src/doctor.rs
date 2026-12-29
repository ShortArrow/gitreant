//! `gitreant doctor`: probe the external tools gitreant shells out to and
//! report what works, so a user can see at a glance why a feature (fetch,
//! PR links, signature verification) is inactive on their machine.

use std::process::Command;

/// One external dependency probed by `gitreant doctor`.
pub struct ToolReport {
    pub name: &'static str,
    pub required: bool,
    /// The features that stop working without this tool.
    pub purpose: &'static str,
    /// First line of `<tool> --version` when the tool answered.
    pub version: Option<String>,
    /// Which program answered and what chose it, where that is not plain.
    pub detail: Option<String>,
    /// What to change for the tool to serve its purpose, when it answered
    /// but will not.
    pub advice: Option<String>,
    /// Why the tool cannot serve its purpose though it answered: a git too
    /// old for the commands gitreant gives it.
    pub problem: Option<String>,
}

const TOOLS: [(&str, bool, &str); 3] = [
    (
        "git",
        true,
        "fetch, checkout, merge, tag and branch operations",
    ),
    (
        "gh",
        false,
        "pull-request links, squash-merge links and author avatars",
    ),
    ("gpg", false, "commit signature verification"),
];

/// Probe every external tool gitreant delegates to. gpg is the one git
/// runs to check signatures, which its configuration may name.
pub fn run_checks() -> Vec<ToolReport> {
    TOOLS
        .iter()
        .map(|&(name, required, purpose)| {
            let gpg = (name == "gpg").then(crate::git::git_gpg).flatten();
            let program = gpg.as_ref().map_or_else(
                || std::ffi::OsString::from(name),
                |gpg| gpg.program.clone().into(),
            );
            let version = probe(&program);
            ToolReport {
                name,
                required,
                purpose,
                problem: version
                    .as_deref()
                    .and_then(|banner| problem_with(name, banner)),
                version,
                detail: gpg.as_ref().map(|gpg| {
                    let source = gpg
                        .setting
                        .map_or("on the PATH".to_string(), |key| format!("from {key}"));
                    format!("{} ({source})", gpg.program.display())
                }),
                advice: gpg.filter(|gpg| gpg.bundled_with_git).map(|_| {
                    "git runs Git for Windows' own gpg, which cannot see the keys of \
                     GnuPG or Gpg4win: set gpg.program to their gpg.exe"
                        .to_string()
                }),
            }
        })
        .collect()
}

/// What stops the tool `name` that answered `banner` from serving
/// gitreant. Only git has such a floor: its ref commands need 2.24.
fn problem_with(name: &str, banner: &str) -> Option<String> {
    (name == "git")
        .then(|| crate::git::git_version(banner).and_then(crate::git::too_old))
        .flatten()
}

/// `Some(version banner)` when `<program> --version` runs and succeeds,
/// with no console window of its own, as the server runs it too.
fn probe(program: &std::ffi::OsStr) -> Option<String> {
    let mut command = Command::new(program);
    command.arg("--version");
    crate::git::hide_console(&mut command);
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    version_line(&String::from_utf8_lossy(&output.stdout))
}

/// The first non-empty line of a `--version` banner (gpg's spans many).
fn version_line(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_string)
}

/// Render the report as terminal lines. ASCII markers only: Windows
/// consoles do not reliably display unicode glyphs.
pub fn render(reports: &[ToolReport], server_running: bool, port: u16) -> String {
    let mut lines: Vec<String> = reports
        .iter()
        .map(|report| match (&report.version, &report.problem) {
            (Some(version), Some(problem)) => format!("[!!] {version} - {problem}"),
            (Some(version), None) => {
                let mut line = format!("[ok] {version} - {}", report.purpose);
                if let Some(detail) = &report.detail {
                    line.push_str(&format!("\n     {detail}"));
                }
                if let Some(advice) = &report.advice {
                    line.push_str(&format!("\n[--] {advice}"));
                }
                line
            }
            (None, _) if report.required => format!(
                "[!!] {} not found - required for {}",
                report.name, report.purpose
            ),
            (None, _) => format!(
                "[--] {} not found - optional, enables {}",
                report.name, report.purpose
            ),
        })
        .collect();
    lines.push(if server_running {
        format!("[ok] a gitreant server is running on port {port}")
    } else {
        format!("[--] no gitreant server running on port {port}")
    });
    lines.push(if all_required_present(reports) {
        "No problems found.".to_string()
    } else {
        "Problems found: install or update the tools marked [!!].".to_string()
    });
    lines.join("\n")
}

/// Whether every required tool answered and can serve gitreant: the
/// doctor's exit status.
pub fn all_required_present(reports: &[ToolReport]) -> bool {
    reports
        .iter()
        .all(|report| !report.required || report.version.is_some() && report.problem.is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(name: &'static str, required: bool, version: Option<&str>) -> ToolReport {
        ToolReport {
            name,
            required,
            purpose: "things",
            version: version.map(str::to_string),
            detail: None,
            advice: None,
            problem: None,
        }
    }

    fn checked(name: &'static str, required: bool, banner: &str) -> ToolReport {
        ToolReport {
            problem: problem_with(name, banner),
            ..report(name, required, Some(banner))
        }
    }

    #[test]
    fn version_line_takes_the_first_line_of_a_multi_line_banner() {
        let banner = "gpg (GnuPG) 2.4.5\nlibgcrypt 1.10.3\nCopyright ...\n";
        assert_eq!(version_line(banner), Some("gpg (GnuPG) 2.4.5".to_string()));
        assert_eq!(version_line("\n\n"), None);
    }

    #[test]
    fn render_marks_present_missing_required_and_missing_optional() {
        let reports = [
            report("git", true, Some("git version 2.45.1")),
            report("gh", false, None),
        ];
        let out = render(&reports, false, 4000);
        assert!(out.contains("[ok] git version 2.45.1"), "{out}");
        assert!(out.contains("[--] gh not found"), "{out}");
        assert!(out.contains("port 4000"), "{out}");
        assert!(out.contains("No problems found."), "{out}");
    }

    #[test]
    fn render_names_the_gpg_git_runs_and_warns_of_git_for_windows_own() {
        let mut gpg = report("gpg", false, Some("gpg (GnuPG) 2.4.5"));
        gpg.detail = Some(r"C:\Program Files\Git\usr\bin\gpg.exe (on the PATH)".to_string());
        gpg.advice = Some("git runs Git for Windows' own gpg".to_string());
        let out = render(&[gpg], false, 4000);
        assert!(out.contains("[ok] gpg (GnuPG) 2.4.5"), "{out}");
        assert!(
            out.contains(r"     C:\Program Files\Git\usr\bin\gpg.exe (on the PATH)"),
            "{out}"
        );
        assert!(
            out.contains("[--] git runs Git for Windows' own gpg"),
            "{out}"
        );
        // Advice on an optional tool leaves the verdict alone.
        assert!(out.contains("No problems found."), "{out}");
    }

    #[test]
    fn render_flags_a_missing_required_tool_as_a_problem() {
        let reports = [report("git", true, None)];
        let out = render(&reports, false, 4000);
        assert!(out.contains("[!!] git not found"), "{out}");
        assert!(!out.contains("No problems found."), "{out}");
    }

    #[test]
    fn render_flags_a_git_too_old_for_the_ref_commands() {
        let reports = [checked("git", true, "git version 2.23.0")];
        let out = render(&reports, false, 4000);
        assert!(out.contains("[!!] git version 2.23.0 - "), "{out}");
        assert!(out.contains("need git 2.24 or later"), "{out}");
        assert!(!out.contains("[ok] git"), "{out}");
        assert!(!out.contains("No problems found."), "{out}");
        assert!(!all_required_present(&reports));
    }

    #[test]
    fn a_git_new_enough_or_another_tool_has_no_problem() {
        assert!(checked("git", true, "git version 2.24.0").problem.is_none());
        assert!(checked("git", true, "git version 2.50.1.windows.1")
            .problem
            .is_none());
        assert!(checked("gpg", false, "gpg (GnuPG) 2.4.5").problem.is_none());
        assert!(checked("gh", false, "gh version 2.23.0 (2023-02-08)")
            .problem
            .is_none());
    }

    #[test]
    fn render_reports_a_running_server() {
        let out = render(&[], true, 4599);
        assert!(out.contains("[ok]"), "{out}");
        assert!(out.contains("port 4599"), "{out}");
    }

    #[test]
    fn render_says_so_when_no_server_runs() {
        let out = render(&[], false, 4000);
        assert!(
            out.contains("[--] no gitreant server running on port 4000"),
            "{out}"
        );
        assert!(!out.contains("[ok]"), "{out}");
    }

    #[test]
    fn version_line_drops_the_space_around_the_first_line_with_text() {
        assert_eq!(
            version_line("  \n  gpg 2.4.5  \n"),
            Some("gpg 2.4.5".to_string())
        );
    }

    #[test]
    fn only_required_tools_decide_the_verdict() {
        assert!(all_required_present(&[
            report("git", true, Some("git version 2.45.1")),
            report("gh", false, None),
        ]));
        assert!(!all_required_present(&[report("git", true, None)]));
    }

    #[test]
    fn probing_finds_the_git_this_project_is_developed_with() {
        let reports = run_checks();
        let git = reports.iter().find(|r| r.name == "git").unwrap();
        assert!(git.required);
        assert!(git.version.as_deref().unwrap().contains("git"));
    }
}
