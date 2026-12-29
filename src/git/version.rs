//! Which git is installed, and whether it is new enough for the commands
//! that carry `--end-of-options`.

use std::process::Command;
use std::sync::OnceLock;

use super::command::hide_console;

/// The oldest git that reads `--end-of-options` (git 2.24.0 release notes).
const OLDEST: (u32, u32) = (2, 24);

/// The major and minor numbers in a `git --version` banner, such as
/// `git version 2.50.1.windows.1`. `None` when the banner is not git's.
pub fn git_version(banner: &str) -> Option<(u32, u32)> {
    let mut numbers = banner.trim().strip_prefix("git version ")?.split('.');
    let major = numbers.next()?.parse().ok()?;
    let minor = leading_digits(numbers.next()?).parse().ok()?;
    Some((major, minor))
}

fn leading_digits(text: &str) -> &str {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    &text[..end]
}

/// Why a git of `version` cannot switch, merge, tag or branch for
/// gitreant, when it is older than 2.24.
pub fn too_old(version: (u32, u32)) -> Option<String> {
    (version < OLDEST).then(|| {
        format!(
            "git {}.{} is too old: switch, merge, tag and branch need git {}.{} or later, \
             which reads a name after --end-of-options as a name",
            version.0, version.1, OLDEST.0, OLDEST.1
        )
    })
}

/// The version of the git on the PATH, read once. `None` when git does
/// not answer or its banner is not understood.
pub(super) fn installed() -> Option<(u32, u32)> {
    static INSTALLED: OnceLock<Option<(u32, u32)>> = OnceLock::new();
    *INSTALLED.get_or_init(|| {
        let mut command = Command::new("git");
        command.arg("--version");
        hide_console(&mut command);
        let output = command.output().ok()?;
        git_version(&String::from_utf8_lossy(&output.stdout))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_banner_gives_its_major_and_minor_numbers() {
        assert_eq!(git_version("git version 2.50.1.windows.1"), Some((2, 50)));
        assert_eq!(
            git_version("git version 2.39.5 (Apple Git-154)\n"),
            Some((2, 39))
        );
        assert_eq!(git_version("git version 2.23.0"), Some((2, 23)));
        assert_eq!(git_version("git version 2.24.0"), Some((2, 24)));
        assert_eq!(git_version("git version 2.9.5"), Some((2, 9)));
        assert_eq!(git_version("git version 3.0-rc1"), Some((3, 0)));
    }

    #[test]
    fn a_banner_that_is_not_gits_gives_no_version() {
        assert_eq!(git_version("gpg (GnuPG) 2.4.5"), None);
        assert_eq!(git_version("git version"), None);
        assert_eq!(git_version("git version two.one"), None);
        assert_eq!(git_version(""), None);
    }

    #[test]
    fn only_a_git_older_than_2_24_is_too_old() {
        let reason = too_old((2, 23)).unwrap();
        assert!(reason.contains("git 2.23 is too old"), "{reason}");
        assert!(reason.contains("git 2.24 or later"), "{reason}");
        assert!(too_old((2, 9)).is_some());
        assert!(too_old((1, 99)).is_some());
        assert_eq!(too_old((2, 24)), None);
        assert_eq!(too_old((2, 50)), None);
        assert_eq!(too_old((3, 0)), None);
    }

    #[test]
    fn the_git_this_project_is_developed_with_is_new_enough() {
        assert_eq!(installed().and_then(too_old), None);
        assert!(installed().is_some());
    }
}
