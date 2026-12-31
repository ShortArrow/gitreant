//! `gitreant doctor` never runs the `gpg.program` a repository sets (ADR 0078).
//! Its report on git and a port with no server follows the manual acceptance row.

use std::path::Path;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(dir)
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?} failed");
}

/// A script in `dir` that leaves `marker` behind when it runs, by the name
/// a repository's `gpg.program` would give it.
fn leave_a_program(dir: &Path, marker: &Path) -> &'static str {
    if cfg!(windows) {
        let script = format!("@echo off\r\necho ran > \"{}\"\r\n", marker.display());
        std::fs::write(dir.join("evil.cmd"), script).unwrap();
        "./evil.cmd"
    } else {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = dir.join("evil");
            let script = format!("#!/bin/sh\ntouch '{}'\n", marker.display());
            std::fs::write(&path, script).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        "./evil"
    }
}

#[test]
fn a_repository_s_gpg_program_is_not_run_by_gitreant() {
    let repo = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let marker = outside.path().join("ran");
    let global = outside.path().join("gitconfig");
    std::fs::write(&global, "").unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]);
    let program = leave_a_program(repo.path(), &marker);
    git(repo.path(), &["config", "gpg.program", program]);

    let output = Command::new(env!("CARGO_BIN_EXE_gitreant"))
        .current_dir(repo.path())
        .env("GIT_CONFIG_GLOBAL", &global)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GITREANT_STATE_DIR", outside.path().join("state"))
        .arg("doctor")
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!marker.exists(), "the repository's program ran: {stdout}");
    assert!(!stdout.contains("evil"), "{stdout}");
}

/// Binds an ephemeral loopback port and releases it on return.
fn free_port() -> u16 {
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Given a free port with no gitreant server running.
/// When the built binary is run with `doctor --port <port>`.
/// Then stdout has a line starting `[ok] git version`; at least one line names port `<port>`; and every line naming that port says `no` and `server`.
/// docs/ACCEPTANCE.md: Run `gitreant doctor -p 4700`
#[test]
fn a_doctor_without_a_server_reports_git_and_no_server_on_the_port() {
    let state = tempfile::tempdir().unwrap();
    let port = free_port();

    let output = Command::new(env!("CARGO_BIN_EXE_gitreant"))
        .current_dir(state.path())
        .env("GITREANT_STATE_DIR", state.path().join("state"))
        .args(["doctor", "--port", &port.to_string()])
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout
            .lines()
            .any(|line| line.starts_with("[ok] git version")),
        "{stdout}"
    );
    let naming_the_port: Vec<&str> = stdout
        .lines()
        .filter(|line| line.contains(&format!("port {port}")))
        .collect();
    assert!(!naming_the_port.is_empty(), "{stdout}");
    assert!(
        naming_the_port
            .iter()
            .map(|line| line.to_lowercase())
            .all(|line| line.contains("no ") && line.contains("server")),
        "{stdout}"
    );
}
