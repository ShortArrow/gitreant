//! Integration test for the HTTP server: ping, add-repo, dedupe, error handling,
//! and SPA fallback, driven through the real loopback socket.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::Command;

use gitreant::app::Session;
use gitreant::server::{
    bind, ping, post_repo, post_shutdown, proves_secret, serve, AppState, Secret,
};

/// The secret every test server holds and every test request carries
/// (ADR 0063).
const SECRET: &str = "test-secret";

fn init_repo_with_commit(dir: &Path) {
    let run = |args: &[&str]| {
        let status = Command::new("git")
            .current_dir(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "T")
            .env("GIT_AUTHOR_EMAIL", "t@e.com")
            .env("GIT_COMMITTER_NAME", "T")
            .env("GIT_COMMITTER_EMAIL", "t@e.com")
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    };
    run(&["init", "-q", "-b", "main"]);
    run(&["config", "commit.gpgsign", "false"]);
    run(&["config", "tag.gpgsign", "false"]);
    // Repo-local identity: server-side merges create commits and CI runners
    // have no global git config.
    run(&["config", "user.name", "T"]);
    run(&["config", "user.email", "t@e.com"]);
    run(&["commit", "--allow-empty", "-m", "root"]);
}

/// Write a whole request in one piece. Written in several, its body can
/// reach the server after a refusal that never read it has closed the
/// connection, and the reset then takes the answer with it.
fn send(stream: &mut TcpStream, request: &str) {
    stream.write_all(request.as_bytes()).unwrap();
}

fn http_get(port: u16, path: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    send(&mut stream, &format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Gitreant-Token: {SECRET}\r\nConnection: close\r\n\r\n"));
    let mut resp = String::new();
    stream.read_to_string(&mut resp).unwrap();
    resp
}

fn http_post_json(port: u16, path: &str, body: &str) -> String {
    http_request_json(port, "POST", path, body)
}

/// The view of the first listed repository, via /api/list + /api/view.
fn http_first_view(port: u16) -> String {
    let list = http_get(port, "/api/list");
    let entries: serde_json::Value = serde_json::from_str(
        list.lines()
            .find(|line| line.starts_with('['))
            .expect("list body"),
    )
    .expect("list JSON");
    let id = entries[0]["id"].as_str().expect("repo id");
    http_post_json(
        port,
        "/api/view",
        &serde_json::json!({ "repo": id }).to_string(),
    )
}

fn http_request_json(port: u16, method: &str, path: &str, body: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    send(&mut stream, &format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Gitreant-Token: {SECRET}\r\nConnection: close\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()));
    let mut resp = String::new();
    stream.read_to_string(&mut resp).unwrap();
    resp
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ping_add_dedupe_and_serve_spa() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    let repo_path = tmp.path().to_string_lossy().into_owned();

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(Session::new()).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });

    // Wait until the server answers.
    let up = tokio::task::spawn_blocking(move || {
        for _ in 0..50 {
            if ping(port) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    })
    .await
    .unwrap();
    assert!(up, "server did not come up");

    // Adding a valid repo succeeds; adding it again is a no-op (dedupe).
    let p = repo_path.clone();
    tokio::task::spawn_blocking(move || post_repo(port, Some(SECRET), &p))
        .await
        .unwrap()
        .expect("first add");
    let p = repo_path.clone();
    tokio::task::spawn_blocking(move || post_repo(port, Some(SECRET), &p))
        .await
        .unwrap()
        .expect("second add (dedupe)");

    // The repo now shows up in the API, exactly once.
    let repos_body = tokio::task::spawn_blocking(move || http_first_view(port))
        .await
        .unwrap();
    assert!(
        repos_body.contains("\"root\""),
        "commit summary missing: {repos_body}"
    );
    assert_eq!(
        repos_body.matches("\"lane_count\"").count(),
        1,
        "expected exactly one repo (dedupe)"
    );

    // Adding a non-repository path is rejected with 400.
    let bad = tempfile::tempdir().unwrap();
    let bad_path = bad.path().to_string_lossy().into_owned();
    let err = tokio::task::spawn_blocking(move || post_repo(port, Some(SECRET), &bad_path))
        .await
        .unwrap();
    assert!(err.is_err(), "expected error for non-repo path");

    // Unknown routes fall back to the SPA index.
    let spa = tokio::task::spawn_blocking(move || http_get(port, "/some/client/route"))
        .await
        .unwrap();
    assert!(
        spa.contains("<!doctype html"),
        "SPA fallback missing: {spa}"
    );
}

/// The SSE contract the SPA's analyzing indicator relies on: each
/// repository read streams `analyzing` events whose JSON payload names
/// the repo and its running commit counter, then an `analyzed` event
/// carrying the repository id (ADR 0023).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn analyzing_progress_streams_over_sse() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    let mut session = Session::new();
    session.add(tmp.path()).unwrap();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(session).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let up = tokio::task::spawn_blocking(move || {
        for _ in 0..50 {
            if ping(port) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    })
    .await
    .unwrap();
    assert!(up, "server did not come up");

    let stream_text = tokio::task::spawn_blocking(move || {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_millis(200)))
            .unwrap();
        send(&mut stream, &format!("GET /api/events HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Gitreant-Token: {SECRET}\r\nAccept: text/event-stream\r\n\r\n"));
        // Give the subscription a moment to register before triggering
        // the reads whose progress it must observe.
        std::thread::sleep(std::time::Duration::from_millis(300));
        http_first_view(port);
        http_first_view(port);

        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(10) {
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(_) => {}
            }
            if String::from_utf8_lossy(&buf)
                .matches("event: analyzed")
                .count()
                >= 2
            {
                break;
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    })
    .await
    .unwrap();

    let payload = |segment: &str| -> serde_json::Value {
        let start = segment
            .find("event: analyzing")
            .unwrap_or_else(|| panic!("no analyzing event in {segment:?}"));
        let data = segment[start..]
            .lines()
            .find_map(|line| line.strip_prefix("data: "))
            .expect("analyzing data line");
        serde_json::from_str(data).expect("analyzing payload is JSON")
    };

    let reads: Vec<&str> = stream_text.split("event: analyzed").collect();
    assert!(reads.len() >= 3, "expected two reads in {stream_text:?}");
    let first = payload(reads[0]);
    let id = first["id"].as_str().unwrap_or_default().to_string();
    assert!(!id.is_empty());
    // The counter reflects the commits actually read — never a leading
    // zero that could stick on screen while a later phase runs.
    let last_analyzing = reads[0].rsplit("event: analyzing").next().unwrap();
    let last = payload(&format!("event: analyzing{last_analyzing}"));
    assert_eq!(last["commits"], 1, "expected the read's one commit counted");

    // The analyzed terminator names the repository whose read finished.
    let after = &stream_text[stream_text.find("event: analyzed").unwrap()..];
    let done = after
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .expect("analyzed data line");
    assert_eq!(done, id);
}

/// POST /api/refresh drops cached verdicts and tells clients to reload, so
/// re-verification happens after the local gpg keyring changes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refresh_notifies_clients_to_reload() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    let mut session = Session::new();
    session.add(tmp.path()).unwrap();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(session).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let up = tokio::task::spawn_blocking(move || {
        for _ in 0..50 {
            if ping(port) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    })
    .await
    .unwrap();
    assert!(up, "server did not come up");

    let stream_text = tokio::task::spawn_blocking(move || {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_millis(200)))
            .unwrap();
        send(&mut stream, &format!("GET /api/events HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Gitreant-Token: {SECRET}\r\nAccept: text/event-stream\r\n\r\n"));
        std::thread::sleep(std::time::Duration::from_millis(300));

        let response = http_post_json(port, "/api/refresh", "");
        assert!(
            response.starts_with("HTTP/1.1 200"),
            "refresh should return 200: {response}"
        );

        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(5) {
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(_) => {}
            }
            if String::from_utf8_lossy(&buf).contains("event: update") {
                break;
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    })
    .await
    .unwrap();

    assert!(
        stream_text.contains("event: update"),
        "refresh must broadcast an update: {stream_text:?}"
    );
}

/// Pushed tags light up without a manual fetch: listing a repository kicks
/// off a background `ls-remote`, and the view soon annotates the tag with
/// its remote.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn listing_auto_learns_pushed_tags() {
    let tmp = tempfile::tempdir().unwrap();
    let origin = tmp.path().join("origin");
    std::fs::create_dir(&origin).unwrap();
    init_repo_with_commit(&origin);
    let run = |dir: &Path, args: &[&str]| {
        let status = Command::new("git")
            .current_dir(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "T")
            .env("GIT_AUTHOR_EMAIL", "t@e.com")
            .env("GIT_COMMITTER_NAME", "T")
            .env("GIT_COMMITTER_EMAIL", "t@e.com")
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    };
    run(&origin, &["tag", "vremote"]);
    run(tmp.path(), &["clone", "-q", "origin", "clone"]);
    let clone = tmp.path().join("clone");

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    let mut session = Session::new();
    session.add(&clone).unwrap();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(session).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let up = tokio::task::spawn_blocking(move || {
        for _ in 0..50 {
            if ping(port) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    })
    .await
    .unwrap();
    assert!(up, "server did not come up");

    let annotated = tokio::task::spawn_blocking(move || {
        // Listing triggers the background ls-remote; poll the view until the
        // tag is marked as on origin (never having called /api/fetch).
        let list = http_get(port, "/api/list");
        let entries: serde_json::Value = serde_json::from_str(
            list.lines()
                .find(|l| l.starts_with('['))
                .expect("list body"),
        )
        .unwrap();
        let id = entries[0]["id"].as_str().unwrap().to_string();
        let body = serde_json::json!({ "repo": id }).to_string();
        for _ in 0..100 {
            // Re-list so the auto-refresh has a chance to have started.
            http_get(port, "/api/list");
            let view = http_post_json(port, "/api/view", &body);
            if view.contains("\"remote\":\"origin\"") {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        false
    })
    .await
    .unwrap();
    assert!(
        annotated,
        "the pushed tag was never auto-marked as on origin"
    );
}

/// The instant repository list answers without reading any graph, and a
/// single repository's view comes from POST /api/view (ADR 0023).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn list_and_per_repo_view_endpoints() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    let mut session = Session::new();
    session.add(tmp.path()).unwrap();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(session).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let up = tokio::task::spawn_blocking(move || {
        for _ in 0..50 {
            if ping(port) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    })
    .await
    .unwrap();
    assert!(up, "server did not come up");

    tokio::task::spawn_blocking(move || {
        // The list carries ids/names/paths only — no commits.
        let list = http_get(port, "/api/list");
        let entries: serde_json::Value = serde_json::from_str(
            list.lines()
                .find(|line| line.starts_with('['))
                .expect("list body"),
        )
        .expect("list JSON");
        let id = entries[0]["id"].as_str().expect("repo id").to_string();
        assert!(!entries[0]["name"].as_str().unwrap_or_default().is_empty());
        assert!(
            !list.contains("\"commits\""),
            "list must stay light: {list}"
        );

        // The per-repository view has the graph.
        let body = serde_json::json!({ "repo": id }).to_string();
        let view = http_post_json(port, "/api/view", &body);
        assert!(view.contains("\"root\""), "commit summary missing: {view}");
        assert!(view.contains("\"lane_count\""), "layout missing: {view}");

        // An unknown repository is a 404.
        let missing = serde_json::json!({ "repo": "/nowhere" }).to_string();
        let response = http_post_json(port, "/api/view", &missing);
        assert!(
            response.starts_with("HTTP/1.1 404"),
            "expected 404: {response}"
        );
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn commit_endpoint_returns_detail() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    init_repo_with_commit(dir);
    std::fs::write(dir.join("notes.txt"), "hello\n").unwrap();
    let run = |args: &[&str]| {
        let status = Command::new("git")
            .current_dir(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "T")
            .env("GIT_AUTHOR_EMAIL", "t@e.com")
            .env("GIT_COMMITTER_NAME", "T")
            .env("GIT_COMMITTER_EMAIL", "t@e.com")
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    };
    run(&["add", "notes.txt"]);
    run(&["commit", "-q", "-m", "add notes\n\nWhy the notes exist."]);

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(Session::new()).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let up = tokio::task::spawn_blocking(move || {
        for _ in 0..50 {
            if ping(port) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    })
    .await
    .unwrap();
    assert!(up, "server did not come up");

    let repo_path = dir.to_string_lossy().into_owned();
    let p = repo_path.clone();
    tokio::task::spawn_blocking(move || post_repo(port, Some(SECRET), &p))
        .await
        .unwrap()
        .expect("add repo");

    // The id the server assigned is the same canonical path Session computes.
    let repo_id = Session::new().add(dir).unwrap().0;
    let head = gitreant::git::read_repo(dir).unwrap().commits[0].id.clone();

    // `{:?}` escapes backslashes/quotes the same way JSON does for ASCII paths.
    let request = format!("{{\"repo\": {repo_id:?}, \"id\": {head:?}}}");
    let resp = tokio::task::spawn_blocking(move || http_post_json(port, "/api/commit", &request))
        .await
        .unwrap();
    assert!(resp.contains("200 OK"), "response: {resp}");
    assert!(
        resp.contains("Why the notes exist."),
        "body missing: {resp}"
    );
    assert!(resp.contains("notes.txt"), "files missing: {resp}");
    assert!(
        resp.contains("\"additions\":1"),
        "line counts missing: {resp}"
    );

    let request = format!("{{\"repo\": {repo_id:?}, \"id\": {head:?}}}");
    let resp =
        tokio::task::spawn_blocking(move || http_post_json(port, "/api/commit-body", &request))
            .await
            .unwrap();
    assert!(resp.contains("200 OK"), "response: {resp}");
    assert!(
        resp.ends_with("{\"body\":\"Why the notes exist.\"}"),
        "the body alone: {resp}"
    );
    let unknown =
        format!("{{\"repo\": {repo_id:?}, \"id\": \"0000000000000000000000000000000000000000\"}}");
    let resp =
        tokio::task::spawn_blocking(move || http_post_json(port, "/api/commit-body", &unknown))
            .await
            .unwrap();
    assert!(
        resp.contains("404"),
        "expected 404 for unknown commit: {resp}"
    );

    // Unknown repository or commit -> 404.
    let bad_repo = format!("{{\"repo\": \"/nowhere\", \"id\": {head:?}}}");
    let resp = tokio::task::spawn_blocking(move || http_post_json(port, "/api/commit", &bad_repo))
        .await
        .unwrap();
    assert!(
        resp.contains("404"),
        "expected 404 for unknown repo: {resp}"
    );

    let bad_commit =
        format!("{{\"repo\": {repo_id:?}, \"id\": \"0000000000000000000000000000000000000000\"}}");
    let resp =
        tokio::task::spawn_blocking(move || http_post_json(port, "/api/commit", &bad_commit))
            .await
            .unwrap();
    assert!(
        resp.contains("404"),
        "expected 404 for unknown commit: {resp}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn diff_endpoint_returns_unified_hunks() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    init_repo_with_commit(dir);
    std::fs::write(dir.join("notes.txt"), "hello\n").unwrap();
    let run = |args: &[&str]| {
        let status = Command::new("git")
            .current_dir(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "T")
            .env("GIT_AUTHOR_EMAIL", "t@e.com")
            .env("GIT_COMMITTER_NAME", "T")
            .env("GIT_COMMITTER_EMAIL", "t@e.com")
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    };
    run(&["add", "notes.txt"]);
    run(&["commit", "-q", "-m", "add notes"]);

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(Session::new()).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let up = tokio::task::spawn_blocking(move || {
        for _ in 0..50 {
            if ping(port) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    })
    .await
    .unwrap();
    assert!(up, "server did not come up");

    let repo_path = dir.to_string_lossy().into_owned();
    tokio::task::spawn_blocking(move || post_repo(port, Some(SECRET), &repo_path))
        .await
        .unwrap()
        .expect("add repo");

    let repo_id = Session::new().add(dir).unwrap().0;
    let head = gitreant::git::read_repo(dir).unwrap().commits[0].id.clone();

    let request = format!("{{\"repo\": {repo_id:?}, \"id\": {head:?}, \"path\": \"notes.txt\"}}");
    let resp = tokio::task::spawn_blocking(move || http_post_json(port, "/api/diff", &request))
        .await
        .unwrap();
    assert!(resp.contains("200 OK"), "response: {resp}");
    assert!(resp.contains("+hello"), "added line missing: {resp}");
    assert!(resp.contains("\"status\":\"A\""), "status missing: {resp}");

    // A path the commit does not touch -> 404.
    let bad = format!("{{\"repo\": {repo_id:?}, \"id\": {head:?}, \"path\": \"nope.txt\"}}");
    let resp = tokio::task::spawn_blocking(move || http_post_json(port, "/api/diff", &bad))
        .await
        .unwrap();
    assert!(
        resp.contains("404"),
        "expected 404 for unknown path: {resp}"
    );

    // The whole-commit diff returns every changed file with its hunks.
    let request = format!("{{\"repo\": {repo_id:?}, \"id\": {head:?}}}");
    let resp =
        tokio::task::spawn_blocking(move || http_post_json(port, "/api/commit-diff", &request))
            .await
            .unwrap();
    assert!(resp.contains("200 OK"), "response: {resp}");
    assert!(resp.contains("notes.txt"), "file missing: {resp}");
    assert!(resp.contains("+hello"), "hunk missing: {resp}");

    // Two commits compare as the changes from the base to the target.
    let root = gitreant::git::read_repo(dir).unwrap().commits[1].id.clone();
    let request = format!("{{\"repo\": {repo_id:?}, \"base\": {root:?}, \"target\": {head:?}}}");
    let resp =
        tokio::task::spawn_blocking(move || http_post_json(port, "/api/range-diff", &request))
            .await
            .unwrap();
    assert!(resp.contains("200 OK"), "response: {resp}");
    assert!(resp.contains("notes.txt"), "file missing: {resp}");
    assert!(resp.contains("+hello"), "hunk missing: {resp}");

    // An id that names no commit -> 404.
    let bad = format!(
        "{{\"repo\": {repo_id:?}, \"base\": {root:?}, \"target\": \"{}\"}}",
        "0".repeat(40)
    );
    let resp = tokio::task::spawn_blocking(move || http_post_json(port, "/api/range-diff", &bad))
        .await
        .unwrap();
    assert!(
        resp.contains("404"),
        "expected 404 for unknown commit: {resp}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fetch_endpoint_updates_remote_refs() {
    // A local "origin" and a clone of it: fetch works offline via the file
    // transport, exactly like a network remote would.
    let tmp = tempfile::tempdir().unwrap();
    let origin = tmp.path().join("origin");
    std::fs::create_dir(&origin).unwrap();
    init_repo_with_commit(&origin);
    let run = |dir: &Path, args: &[&str]| {
        let status = Command::new("git")
            .current_dir(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "T")
            .env("GIT_AUTHOR_EMAIL", "t@e.com")
            .env("GIT_COMMITTER_NAME", "T")
            .env("GIT_COMMITTER_EMAIL", "t@e.com")
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    };
    // A tag that exists on the origin, and one created only in the clone:
    // after a fetch the views must tell them apart.
    run(&origin, &["tag", "vremote"]);
    run(tmp.path(), &["clone", "-q", "origin", "clone"]);
    let clone = tmp.path().join("clone");
    run(&clone, &["config", "tag.gpgsign", "false"]);
    run(&clone, &["tag", "vlocal"]);

    // A tag on a second, non-origin remote must be named by that remote,
    // not left as local-only (the user pushed to `source`, not `origin`).
    let backup = tmp.path().join("backup");
    std::fs::create_dir(&backup).unwrap();
    init_repo_with_commit(&backup);
    run(&backup, &["tag", "vshared"]);
    run(&clone, &["tag", "vshared"]);
    let backup_str = backup.to_string_lossy().into_owned();
    run(&clone, &["remote", "add", "backup", &backup_str]);

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(Session::new()).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let up = tokio::task::spawn_blocking(move || {
        for _ in 0..50 {
            if ping(port) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    })
    .await
    .unwrap();
    assert!(up, "server did not come up");

    let clone_path = clone.to_string_lossy().into_owned();
    tokio::task::spawn_blocking(move || post_repo(port, Some(SECRET), &clone_path))
        .await
        .unwrap()
        .expect("add clone");

    // A commit lands on the origin after the clone.
    run(
        &origin,
        &["commit", "--allow-empty", "-q", "-m", "after-clone"],
    );
    let before = tokio::task::spawn_blocking(move || http_first_view(port))
        .await
        .unwrap();
    assert!(
        !before.contains("after-clone"),
        "must not appear before fetch"
    );

    let resp = tokio::task::spawn_blocking(move || http_post_json(port, "/api/fetch", "{}"))
        .await
        .unwrap();
    assert!(resp.contains("200 OK"), "response: {resp}");
    assert!(resp.contains("\"errors\":[]"), "expected no errors: {resp}");

    // The new commit is now reachable via the updated remote-tracking ref.
    let after = tokio::task::spawn_blocking(move || http_first_view(port))
        .await
        .unwrap();
    assert!(
        after.contains("after-clone"),
        "fetched commit missing: {after}"
    );

    // Tags known on the origin carry the remote marker; local-only ones
    // not. Inspect each ref object up to its closing brace.
    let ref_entry = |name: &str| {
        after
            .split(&format!("\"name\":\"{name}\""))
            .nth(1)
            .and_then(|rest| rest.split('}').next())
            .unwrap_or_default()
            .to_string()
    };
    assert!(
        ref_entry("vremote").contains("\"remote\":\"origin\""),
        "vremote not marked as on origin: {after}"
    );
    assert!(
        !ref_entry("vlocal").contains("\"remote\""),
        "vlocal must stay local-only: {after}"
    );
    assert!(
        ref_entry("vshared").contains("\"remote\":\"backup\""),
        "vshared not named by its non-origin remote: {after}"
    );

    // The executed git commands show up in the command log.
    let log = tokio::task::spawn_blocking(move || http_get(port, "/api/log"))
        .await
        .unwrap();
    assert!(
        log.contains("fetch --all --prune"),
        "command missing: {log}"
    );
    assert!(log.contains("ls-remote --tags"), "ls-remote missing: {log}");
    assert!(log.contains("\"ok\":true"), "success flag missing: {log}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fetch_endpoint_reports_per_repo_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    init_repo_with_commit(dir);
    // A remote that cannot be reached makes this repository's fetch fail.
    let run = |args: &[&str]| {
        let status = Command::new("git")
            .current_dir(dir)
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    };
    run(&[
        "remote",
        "add",
        "origin",
        "definitely/missing/gitreant-remote",
    ]);

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(Session::new()).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let up = tokio::task::spawn_blocking(move || {
        for _ in 0..50 {
            if ping(port) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    })
    .await
    .unwrap();
    assert!(up, "server did not come up");

    let repo_path = dir.to_string_lossy().into_owned();
    tokio::task::spawn_blocking(move || post_repo(port, Some(SECRET), &repo_path))
        .await
        .unwrap()
        .expect("add repo");

    let resp = tokio::task::spawn_blocking(move || http_post_json(port, "/api/fetch", "{}"))
        .await
        .unwrap();
    assert!(resp.contains("200 OK"), "response: {resp}");
    assert!(
        !resp.contains("\"errors\":[]"),
        "expected a per-repo error: {resp}"
    );
    assert!(resp.contains("\"message\""), "error detail missing: {resp}");

    // The failed command is logged with its error.
    let log = tokio::task::spawn_blocking(move || http_get(port, "/api/log"))
        .await
        .unwrap();
    assert!(log.contains("\"ok\":false"), "failure flag missing: {log}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn checkout_and_merge_endpoints_mutate_the_repository() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    init_repo_with_commit(dir);
    let run = |args: &[&str]| {
        let status = Command::new("git")
            .current_dir(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "T")
            .env("GIT_AUTHOR_EMAIL", "t@e.com")
            .env("GIT_COMMITTER_NAME", "T")
            .env("GIT_COMMITTER_EMAIL", "t@e.com")
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    };
    // Diverging branches: main gets m-2, topic branches off the root.
    run(&["switch", "-c", "topic", "-q"]);
    run(&["commit", "--allow-empty", "-q", "-m", "t-1"]);
    run(&["switch", "main", "-q"]);
    run(&["commit", "--allow-empty", "-q", "-m", "m-2"]);

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(Session::new()).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let up = tokio::task::spawn_blocking(move || {
        for _ in 0..50 {
            if ping(port) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    })
    .await
    .unwrap();
    assert!(up, "server did not come up");

    let repo_path = dir.to_string_lossy().into_owned();
    tokio::task::spawn_blocking(move || post_repo(port, Some(SECRET), &repo_path))
        .await
        .unwrap()
        .expect("add repo");
    let id = gitreant::app::canonical(dir).to_string_lossy().into_owned();

    // The view names the checked-out branch.
    let repos = tokio::task::spawn_blocking(move || http_first_view(port))
        .await
        .unwrap();
    assert!(
        repos.contains("\"head_branch\":\"main\""),
        "head branch missing: {repos}"
    );

    // Checkout switches branches and notifies via the log.
    let body = format!("{{\"repo\":{id:?},\"reference\":\"topic\"}}");
    let resp = tokio::task::spawn_blocking(move || http_post_json(port, "/api/checkout", &body))
        .await
        .unwrap();
    assert!(resp.contains("200 OK"), "response: {resp}");
    let repos = tokio::task::spawn_blocking(move || http_first_view(port))
        .await
        .unwrap();
    assert!(
        repos.contains("\"head_branch\":\"topic\""),
        "checkout did not switch: {repos}"
    );

    // Merging main into topic adds a merge commit (3 commits -> 4).
    assert_eq!(
        repos.matches("\"summary\"").count(),
        3,
        "precondition: {repos}"
    );
    let body = format!("{{\"repo\":{id:?},\"reference\":\"main\"}}");
    let resp = tokio::task::spawn_blocking(move || http_post_json(port, "/api/merge", &body))
        .await
        .unwrap();
    assert!(resp.contains("200 OK"), "response: {resp}");
    let repos = tokio::task::spawn_blocking(move || http_first_view(port))
        .await
        .unwrap();
    assert_eq!(
        repos.matches("\"summary\"").count(),
        4,
        "expected a merge commit on top of 3: {repos}"
    );

    // Both executed commands are in the log; unknown repos are 404.
    let log = tokio::task::spawn_blocking(move || http_get(port, "/api/log"))
        .await
        .unwrap();
    assert!(
        log.contains("switch --end-of-options topic"),
        "checkout not logged: {log}"
    );
    assert!(
        log.contains("merge --no-edit --end-of-options main"),
        "merge not logged: {log}"
    );

    // A commit id checks out detached, and is logged like the others.
    let head_of = |rev: &str| {
        let out = Command::new("git")
            .current_dir(dir)
            .args(["rev-parse", rev])
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    let m2 = head_of("main");
    let body = format!("{{\"repo\":{id:?},\"reference\":{m2:?}}}");
    let resp =
        tokio::task::spawn_blocking(move || http_post_json(port, "/api/checkout-detached", &body))
            .await
            .unwrap();
    assert!(resp.contains("\"ok\":true"), "response: {resp}");
    assert_eq!(head_of("HEAD"), m2);
    let log = tokio::task::spawn_blocking(move || http_get(port, "/api/log"))
        .await
        .unwrap();
    assert!(
        log.contains(&format!("switch --detach {m2}")),
        "detached checkout not logged: {log}"
    );
    let resp = tokio::task::spawn_blocking(move || {
        http_post_json(
            port,
            "/api/checkout",
            "{\"repo\":\"nope\",\"reference\":\"x\"}",
        )
    })
    .await
    .unwrap();
    assert!(resp.contains("404"), "response: {resp}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn branch_create_endpoint_adds_a_branch_without_checkout() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(Session::new()).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let up = tokio::task::spawn_blocking(move || {
        for _ in 0..50 {
            if ping(port) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    })
    .await
    .unwrap();
    assert!(up, "server did not come up");

    let repo_path = tmp.path().to_string_lossy().into_owned();
    tokio::task::spawn_blocking(move || post_repo(port, Some(SECRET), &repo_path))
        .await
        .unwrap()
        .expect("add repo");
    let id = gitreant::app::canonical(tmp.path())
        .to_string_lossy()
        .into_owned();

    let repos = tokio::task::spawn_blocking(move || http_first_view(port))
        .await
        .unwrap();
    let head = repos
        .split("\"head\":\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("head id in view")
        .to_string();

    let body = format!("{{\"repo\":{id:?},\"name\":\"topic\",\"commit\":{head:?}}}");
    let resp = tokio::task::spawn_blocking(move || http_post_json(port, "/api/branch", &body))
        .await
        .unwrap();
    assert!(resp.contains("200 OK"), "response: {resp}");

    // The branch exists, and HEAD did not move (no checkout).
    let repos = tokio::task::spawn_blocking(move || http_first_view(port))
        .await
        .unwrap();
    assert!(repos.contains("\"topic\""), "branch missing: {repos}");
    assert!(
        repos.contains("\"head_branch\":\"main\""),
        "checkout happened: {repos}"
    );
    let log = tokio::task::spawn_blocking(move || http_get(port, "/api/log"))
        .await
        .unwrap();
    assert!(
        log.contains("branch --end-of-options topic"),
        "not logged: {log}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tag_endpoints_create_and_delete_tags() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(Session::new()).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let up = tokio::task::spawn_blocking(move || {
        for _ in 0..50 {
            if ping(port) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    })
    .await
    .unwrap();
    assert!(up, "server did not come up");

    let repo_path = tmp.path().to_string_lossy().into_owned();
    tokio::task::spawn_blocking(move || post_repo(port, Some(SECRET), &repo_path))
        .await
        .unwrap()
        .expect("add repo");
    let id = gitreant::app::canonical(tmp.path())
        .to_string_lossy()
        .into_owned();

    // Tag the head commit; the ref shows up with kind "tag".
    let repos = tokio::task::spawn_blocking(move || http_first_view(port))
        .await
        .unwrap();
    let head = repos
        .split("\"head\":\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("head id in view")
        .to_string();
    let body = format!("{{\"repo\":{id:?},\"name\":\"v9.9\",\"commit\":{head:?}}}");
    let resp = tokio::task::spawn_blocking(move || http_post_json(port, "/api/tag", &body))
        .await
        .unwrap();
    assert!(resp.contains("200 OK"), "response: {resp}");
    let repos = tokio::task::spawn_blocking(move || http_first_view(port))
        .await
        .unwrap();
    assert!(repos.contains("\"v9.9\""), "tag missing: {repos}");
    assert!(
        repos.contains("\"kind\":\"tag\""),
        "tag kind missing: {repos}"
    );

    // Delete it again.
    let body = format!("{{\"repo\":{id:?},\"name\":\"v9.9\"}}");
    let resp =
        tokio::task::spawn_blocking(move || http_request_json(port, "DELETE", "/api/tag", &body))
            .await
            .unwrap();
    assert!(resp.contains("200 OK"), "response: {resp}");
    let repos = tokio::task::spawn_blocking(move || http_first_view(port))
        .await
        .unwrap();
    assert!(!repos.contains("\"v9.9\""), "tag not deleted: {repos}");

    // Both commands are logged; unknown repos are 404.
    let log = tokio::task::spawn_blocking(move || http_get(port, "/api/log"))
        .await
        .unwrap();
    assert!(
        log.contains("tag --end-of-options v9.9"),
        "create not logged: {log}"
    );
    assert!(
        log.contains("tag -d --end-of-options v9.9"),
        "delete not logged: {log}"
    );
    let resp = tokio::task::spawn_blocking(move || {
        http_post_json(
            port,
            "/api/tag",
            "{\"repo\":\"nope\",\"name\":\"x\",\"commit\":\"y\"}",
        )
    })
    .await
    .unwrap();
    assert!(resp.contains("404"), "response: {resp}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn prs_endpoint_answers_empty_without_github_and_404_for_unknown_repos() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(Session::new()).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let up = tokio::task::spawn_blocking(move || {
        for _ in 0..50 {
            if ping(port) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    })
    .await
    .unwrap();
    assert!(up, "server did not come up");

    let repo_path = tmp.path().to_string_lossy().into_owned();
    tokio::task::spawn_blocking(move || post_repo(port, Some(SECRET), &repo_path))
        .await
        .unwrap()
        .expect("add repo");

    // No GitHub remote (and possibly no gh at all): the lookup degrades to an
    // empty PR list either way.
    let id = gitreant::app::canonical(tmp.path())
        .to_string_lossy()
        .into_owned();
    let body = format!("{{\"repo\":{id:?}}}");
    let resp = tokio::task::spawn_blocking(move || http_post_json(port, "/api/prs", &body))
        .await
        .unwrap();
    assert!(resp.contains("200 OK"), "response: {resp}");
    assert!(resp.contains("\"prs\":[]"), "expected no PRs: {resp}");

    let resp = tokio::task::spawn_blocking(move || {
        http_post_json(port, "/api/prs", "{\"repo\":\"nope\"}")
    })
    .await
    .unwrap();
    assert!(resp.contains("404"), "response: {resp}");
}

/// A server that shows the repository at `dir`: the port it answers on and
/// the repository's id.
async fn serving(dir: &Path) -> (u16, String) {
    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    let mut session = Session::new();
    let (id, _) = session.add(dir).unwrap();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(session).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let up = tokio::task::spawn_blocking(move || {
        (0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            ping(port)
        })
    })
    .await
    .unwrap();
    assert!(up, "server did not come up");
    (port, id)
}

/// The JSON a response carries after its headers.
fn json_of(response: &str) -> serde_json::Value {
    let body = response.split("\r\n\r\n").nth(1).expect("a body");
    serde_json::from_str(body).unwrap_or_else(|e| panic!("{e}: {response}"))
}

fn git_in(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?} failed");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_file_endpoint_reads_a_committed_file_or_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    std::fs::write(tmp.path().join("a.txt"), "hello\n").unwrap();
    git_in(tmp.path(), &["add", "a.txt"]);
    git_in(tmp.path(), &["commit", "-q", "-m", "add a"]);
    let head = git_in(tmp.path(), &["rev-parse", "HEAD"]);
    let (port, id) = serving(tmp.path()).await;

    let (present, absent, unknown_commit, unknown_repo) = tokio::task::spawn_blocking(move || {
        let ask = |repo: &str, commit: &str, path: &str| {
            let body = serde_json::json!({ "repo": repo, "id": commit, "path": path });
            http_post_json(port, "/api/file", &body.to_string())
        };
        (
            ask(&id, &head, "a.txt"),
            ask(&id, &head, "missing.txt"),
            ask(&id, &"0".repeat(40), "a.txt"),
            ask("nope", &head, "a.txt"),
        )
    })
    .await
    .unwrap();

    assert!(present.contains("200 OK"), "{present}");
    assert_eq!(json_of(&present)["text"], "hello\n");
    assert!(absent.contains("200 OK"), "{absent}");
    assert!(json_of(&absent)["text"].is_null(), "{absent}");
    assert!(
        unknown_commit.starts_with("HTTP/1.1 404"),
        "{unknown_commit}"
    );
    assert!(unknown_repo.starts_with("HTTP/1.1 404"), "{unknown_repo}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_status_endpoint_counts_what_a_repository_has_not_pushed() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    for name in ["one.txt", "two.txt", "three.txt"] {
        std::fs::write(tmp.path().join(name), "hi\n").unwrap();
    }
    git_in(tmp.path(), &["branch", "feature"]);
    let (port, id) = serving(tmp.path()).await;

    let (known, unknown) = tokio::task::spawn_blocking(move || {
        let ask = |repo: &str| {
            let body = serde_json::json!({ "repo": repo });
            http_post_json(port, "/api/status", &body.to_string())
        };
        (ask(&id), ask("nope"))
    })
    .await
    .unwrap();

    assert!(known.contains("200 OK"), "{known}");
    let status = json_of(&known);
    assert_eq!(status["dirty"], 3, "three untracked files");
    assert_eq!(
        status["local_branches"], 2,
        "main and feature track nothing"
    );
    assert_eq!(status["unpushed"], 1, "the root commit");
    assert!(unknown.starts_with("HTTP/1.1 404"), "{unknown}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_removed_repository_leaves_the_list_and_answers_no_more() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    let (port, id) = serving(tmp.path()).await;

    let (removed, list, status) = tokio::task::spawn_blocking(move || {
        let named = serde_json::json!({ "path": id }).to_string();
        let removed = http_request_json(port, "DELETE", "/api/repos", &named);
        let asked = serde_json::json!({ "repo": id }).to_string();
        (
            removed,
            http_get(port, "/api/list"),
            http_post_json(port, "/api/status", &asked),
        )
    })
    .await
    .unwrap();

    assert!(removed.contains("200 OK"), "{removed}");
    assert_eq!(json_of(&removed), serde_json::json!([]));
    assert_eq!(json_of(&list), serde_json::json!([]));
    assert!(status.starts_with("HTTP/1.1 404"), "{status}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tag_that_exists_is_refused_with_what_git_said() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    let head = git_in(tmp.path(), &["rev-parse", "HEAD"]);
    let (port, id) = serving(tmp.path()).await;

    let (first, second, log) = tokio::task::spawn_blocking(move || {
        let body = serde_json::json!({ "repo": id, "name": "v1", "commit": head }).to_string();
        (
            http_post_json(port, "/api/tag", &body),
            http_post_json(port, "/api/tag", &body),
            http_get(port, "/api/log"),
        )
    })
    .await
    .unwrap();

    assert_eq!(json_of(&first)["ok"], true, "{first}");
    assert!(second.contains("200 OK"), "{second}");
    assert_eq!(json_of(&second)["ok"], false, "{second}");
    let message = json_of(&second)["message"].as_str().unwrap().to_string();
    assert!(message.contains("already exists"), "{message}");
    let entries = json_of(&log);
    let failed = entries
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["ok"] == false)
        .expect("the failed command in the log");
    assert_eq!(failed["message"], message.as_str());
}

/// A merge the server refuses before git runs answers as a failed
/// operation does, with the reason, and the log holds the same reason.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn merging_a_ref_named_only_a_dash_answers_with_the_reason() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    let head = git_in(tmp.path(), &["rev-parse", "HEAD"]);
    git_in(tmp.path(), &["update-ref", "refs/tags/-", "HEAD"]);
    let (port, id) = serving(tmp.path()).await;

    let (answer, log) = tokio::task::spawn_blocking(move || {
        let body = serde_json::json!({ "repo": id, "reference": "-" }).to_string();
        (
            http_post_json(port, "/api/merge", &body),
            http_get(port, "/api/log"),
        )
    })
    .await
    .unwrap();

    assert!(answer.contains("200 OK"), "{answer}");
    assert_eq!(json_of(&answer)["ok"], false, "{answer}");
    let message = json_of(&answer)["message"].as_str().unwrap().to_string();
    assert!(message.contains("a ref named \"-\""), "{message}");
    let entries = json_of(&log);
    let failed = entries
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["ok"] == false)
        .expect("the refused merge in the log");
    assert_eq!(failed["message"], message.as_str());
    assert_eq!(git_in(tmp.path(), &["rev-parse", "HEAD"]), head);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_completes_while_an_sse_connection_is_open() {
    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    let server = tokio::spawn(serve(
        listener,
        AppState::new(Session::new()).with_secret(Secret::from_text(SECRET)),
    ));

    let up = tokio::task::spawn_blocking(move || {
        for _ in 0..50 {
            if ping(port) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    })
    .await
    .unwrap();
    assert!(up, "server did not come up");

    // Open the SSE stream and keep the socket alive: a graceful shutdown
    // would wait on it forever, so the 1-second grace deadline must kick in.
    let sse = tokio::task::spawn_blocking(move || {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        send(&mut stream, &format!("GET /api/events HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Gitreant-Token: {SECRET}\r\nAccept: text/event-stream\r\n\r\n"));
        let mut first = [0u8; 256];
        let n = stream.read(&mut first).unwrap();
        assert!(
            String::from_utf8_lossy(&first[..n]).contains("200 OK"),
            "SSE stream did not open"
        );
        stream
    })
    .await
    .unwrap();

    tokio::task::spawn_blocking(move || post_shutdown(port, Some(SECRET)))
        .await
        .unwrap()
        .expect("shutdown request");

    let result = tokio::time::timeout(std::time::Duration::from_secs(5), server)
        .await
        .expect("server hung on the open SSE connection")
        .unwrap();
    assert!(result.is_ok(), "serve returned an error: {result:?}");
    drop(sse);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_endpoint_stops_the_server() {
    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    let server = tokio::spawn(serve(
        listener,
        AppState::new(Session::new()).with_secret(Secret::from_text(SECRET)),
    ));

    let up = tokio::task::spawn_blocking(move || {
        for _ in 0..50 {
            if ping(port) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    })
    .await
    .unwrap();
    assert!(up, "server did not come up");

    tokio::task::spawn_blocking(move || post_shutdown(port, Some(SECRET)))
        .await
        .unwrap()
        .expect("shutdown request");

    let result = tokio::time::timeout(std::time::Duration::from_secs(5), server)
        .await
        .expect("server did not stop after shutdown request")
        .unwrap();
    assert!(result.is_ok(), "serve returned an error: {result:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn listing_carries_linked_worktrees_with_their_branches() {
    let tmp = tempfile::tempdir().unwrap();
    let main = tmp.path().join("main");
    std::fs::create_dir(&main).unwrap();
    init_repo_with_commit(&main);
    let linked = tmp.path().join("topic-wt");
    let status = Command::new("git")
        .current_dir(&main)
        .args([
            "worktree",
            "add",
            "-q",
            linked.to_str().unwrap(),
            "-b",
            "topic",
        ])
        .status()
        .unwrap();
    assert!(status.success(), "git worktree add failed");

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(Session::new()).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let up = tokio::task::spawn_blocking(move || {
        for _ in 0..50 {
            if ping(port) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    })
    .await
    .unwrap();
    assert!(up, "server did not come up");

    let p = main.to_string_lossy().into_owned();
    tokio::task::spawn_blocking(move || post_repo(port, Some(SECRET), &p))
        .await
        .unwrap()
        .expect("add the main worktree");

    let list = tokio::task::spawn_blocking(move || http_get(port, "/api/list"))
        .await
        .unwrap();
    let entries: serde_json::Value = serde_json::from_str(
        list.lines()
            .find(|l| l.starts_with('['))
            .expect("list body"),
    )
    .unwrap();
    let worktrees = entries[0]["worktrees"]
        .as_array()
        .expect("the listing names the linked worktree");
    assert_eq!(worktrees.len(), 1);
    assert_eq!(worktrees[0]["name"], "topic-wt");
    assert_eq!(worktrees[0]["branch"], "topic");
    assert_eq!(worktrees[0]["main"], false);
    // Canonical, like repository ids, so the drawer can match an attached one.
    let expected = gitreant::app::canonical(&linked)
        .to_string_lossy()
        .into_owned();
    assert_eq!(worktrees[0]["path"], expected);

    // The view of the main worktree carries the same relation.
    let view = tokio::task::spawn_blocking(move || http_first_view(port))
        .await
        .unwrap();
    assert!(
        view.contains("\"worktrees\":[{\"name\":\"topic-wt\""),
        "view lacks the worktree: {view}"
    );
    let escaped = serde_json::to_string(&expected).unwrap();
    assert!(
        view.contains(&format!("\"path\":{escaped}")),
        "view path must be canonical like the list's: {view}"
    );

    let _ = tokio::task::spawn_blocking(move || post_shutdown(port, Some(SECRET)))
        .await
        .unwrap();
}

#[tokio::test]
async fn a_submodule_graph_names_its_submodule_by_its_id() {
    // A submodule two levels down: `.gitmodules` names it with a `/`.
    let tmp = tempfile::tempdir().unwrap();
    let (main, upstream) = (tmp.path().join("main"), tmp.path().join("upstream"));
    for dir in [&main, &upstream] {
        std::fs::create_dir(dir).unwrap();
        init_repo_with_commit(dir);
    }
    let git = |args: &[&str]| {
        let status = Command::new("git")
            .current_dir(&main)
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    };
    let source = upstream.to_string_lossy().into_owned();
    git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        &source,
        "libs/sub",
    ]);
    git(&["commit", "-q", "-m", "add sub"]);

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    let mut session = Session::new();
    session.add(&main).unwrap();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(session).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let id = gitreant::app::canonical(&main)
        .to_string_lossy()
        .into_owned();
    let graphs = tokio::task::spawn_blocking(move || {
        assert!((0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            ping(port)
        }));
        http_post_json(
            port,
            "/api/submodules",
            &serde_json::json!({ "repo": id }).to_string(),
        )
    })
    .await
    .unwrap();

    let body = graphs
        .lines()
        .find(|l| l.starts_with('['))
        .expect("graphs body");
    let graphs: serde_json::Value = serde_json::from_str(body).unwrap();
    // The id the submodule gets once added, so the page can open its tab.
    let expected = gitreant::app::canonical(&main.join("libs").join("sub"))
        .to_string_lossy()
        .into_owned();
    assert_eq!(graphs[0]["path"], expected);

    let _ = tokio::task::spawn_blocking(move || post_shutdown(port, Some(SECRET)))
        .await
        .unwrap();
}

/// Give the tip of the repository at `dir` a gpgsig header nothing can
/// verify, so a read finds one signed commit with no verdict yet.
fn sign_tip_with_a_fake_signature(dir: &Path) {
    let out = |args: &[&str], input: Option<&str>| -> String {
        let mut child = Command::new("git")
            .current_dir(dir)
            .args(args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        if let Some(input) = input {
            child
                .stdin
                .take()
                .unwrap()
                .write_all(input.as_bytes())
                .unwrap();
        }
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "git {args:?} failed");
        String::from_utf8(output.stdout).unwrap().trim().to_string()
    };
    let tree = out(&["rev-parse", "HEAD^{tree}"], None);
    let parent = out(&["rev-parse", "HEAD"], None);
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
    let tip = out(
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
    out(&["update-ref", "refs/heads/main", &tip], None);
}

/// A view answers before its signatures are checked (ADR 0037): the signed
/// commit comes back `verifying`, a `verified` event naming the repository
/// follows once the check ran, and the next read carries the verdict.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn signatures_are_checked_after_the_view_answers() {
    if !gitreant::git::gpg_available() {
        eprintln!("skipping: gpg is not on the PATH");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    sign_tip_with_a_fake_signature(tmp.path());

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    let mut session = Session::new();
    session.add(tmp.path()).unwrap();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(session).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let (first, stream_text, second) = tokio::task::spawn_blocking(move || {
        assert!((0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            ping(port)
        }));
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_millis(200)))
            .unwrap();
        send(&mut stream, &format!("GET /api/events HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Gitreant-Token: {SECRET}\r\nAccept: text/event-stream\r\n\r\n"));
        std::thread::sleep(std::time::Duration::from_millis(300));
        let first = http_first_view(port);

        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(20) {
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(_) => {}
            }
            if String::from_utf8_lossy(&buf).contains("event: verified") {
                break;
            }
        }
        let second = http_first_view(port);
        (first, String::from_utf8_lossy(&buf).into_owned(), second)
    })
    .await
    .unwrap();

    assert!(first.contains("\"verifying\":true"), "{first}");
    let after = stream_text
        .split("event: verified")
        .nth(1)
        .unwrap_or_else(|| panic!("no verified event in {stream_text:?}"));
    let data = after
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .expect("verified data line");
    let batch: serde_json::Value = serde_json::from_str(data).expect("verified payload is JSON");
    let id = batch["repo"].as_str().expect("the batch's repository");
    assert!(first.contains(&serde_json::to_string(id).unwrap()), "{id}");
    let checked = batch["commits"].as_array().expect("the batch's commits");
    assert!(!checked.is_empty(), "{batch}");
    for commit in checked {
        let commit_id = commit["id"].as_str().expect("a commit id");
        assert!(first.contains(commit_id), "{commit_id}");
    }
    assert!(!second.contains("\"verifying\""), "{second}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn line_counts_arrive_after_the_view_answers() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    std::fs::write(tmp.path().join("a.txt"), "one\ntwo\n").unwrap();
    let git = |args: &[&str]| {
        let status = Command::new("git")
            .current_dir(tmp.path())
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    };
    git(&["add", "a.txt"]);
    git(&["commit", "-q", "-m", "add a"]);

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    let mut session = Session::new();
    session.add(tmp.path()).unwrap();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(session).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let (first, stream_text, second, log) = tokio::task::spawn_blocking(move || {
        assert!((0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            ping(port)
        }));
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_millis(200)))
            .unwrap();
        send(&mut stream, &format!("GET /api/events HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Gitreant-Token: {SECRET}\r\nAccept: text/event-stream\r\n\r\n"));
        std::thread::sleep(std::time::Duration::from_millis(300));
        let first = http_first_view(port);

        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(20) {
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(_) => {}
            }
            if String::from_utf8_lossy(&buf).contains("event: counted") {
                break;
            }
        }
        let second = http_first_view(port);
        let log = http_get(port, "/api/log");
        (
            first,
            String::from_utf8_lossy(&buf).into_owned(),
            second,
            log,
        )
    })
    .await
    .unwrap();

    assert!(!first.contains("\"stat\""), "{first}");
    assert!(stream_text.contains("event: counted"), "{stream_text:?}");
    assert!(
        second.contains("\"stat\":{\"added\":2,\"deleted\":0}"),
        "{second}"
    );
    assert!(log.contains("diff-tree --stdin"), "{log}");
}

/// The status line of the answer to `head`, read without waiting for the
/// answer to end, which an event stream's never does.
fn http_first_line(port: u16, head: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    send(
        &mut stream,
        &format!("{head}\r\nHost: 127.0.0.1:{port}\r\n\r\n"),
    );
    let mut buf = [0u8; 256];
    let read = stream.read(&mut buf).unwrap();
    let text = String::from_utf8_lossy(&buf[..read]);
    text.lines().next().unwrap_or_default().to_string()
}

/// Send `head` (request line and headers, no blank line) with an empty
/// body and return the raw response.
fn http_raw(port: u16, head: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    send(
        &mut stream,
        &format!("{head}\r\nConnection: close\r\ncontent-length: 0\r\n\r\n"),
    );
    let mut resp = String::new();
    stream.read_to_string(&mut resp).unwrap();
    resp
}

/// The info dialog's answer names the version of each tool gitreant runs,
/// and none of the paths it found them at.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn about_names_the_version_of_each_tool_gitreant_runs() {
    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(Session::new()).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let body = tokio::task::spawn_blocking(move || {
        assert!((0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            ping(port)
        }));
        http_get(port, "/api/about")
    })
    .await
    .unwrap();

    let json = body.split("\r\n\r\n").nth(1).unwrap_or_default();
    let about: serde_json::Value = serde_json::from_str(json).unwrap();
    let tools = about["tools"].as_array().expect("tools");
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert_eq!(names, ["git", "gh", "gpg"]);
    assert!(
        tools[0]["version"]
            .as_str()
            .is_some_and(|version| version.starts_with("git version")),
        "{about}"
    );
    for tool in tools {
        assert_eq!(tool.as_object().unwrap().len(), 2, "{tool}");
    }
}

/// The page opens at `/` with the secret a launcher file posts, from any
/// origin, and never with another secret; a plain `GET` of `/` carries none.
/// Both clear what the browser cached for the origin (ADR 0076).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_page_opens_with_the_secret_posted_to_it() {
    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(Session::new()).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    tokio::task::spawn_blocking(move || {
        assert!((0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            ping(port)
        }));
        let header = |resp: &str, name: &str| {
            resp.lines()
                .take_while(|line| !line.is_empty())
                .find_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    key.eq_ignore_ascii_case(name)
                        .then(|| value.trim().to_string())
                })
        };
        let post = |host: &str, origin: &str, token: &str| {
            let body = format!("token={token}");
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            send(
                &mut stream,
                &format!(
                    "POST / HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\n\
                 Content-Type: application/x-www-form-urlencoded\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                ),
            );
            let mut resp = String::new();
            stream.read_to_string(&mut resp).unwrap();
            resp
        };
        let meta = format!("<meta name=\"gitreant-secret\" content=\"{SECRET}\">");
        let local = format!("127.0.0.1:{port}");

        let opened = post(&local, "null", SECRET);
        assert!(opened.starts_with("HTTP/1.1 200"), "{opened}");
        assert!(opened.contains(&meta), "{opened}");
        assert!(!opened.contains("<base"), "{opened}");
        assert_eq!(
            header(&opened, "cache-control").as_deref(),
            Some("no-store")
        );
        assert_eq!(header(&opened, "clear-site-data"), None);

        let other_site = post(&local, "http://attacker.example", SECRET);
        assert!(other_site.starts_with("HTTP/1.1 200"), "{other_site}");

        let wrong = post(&local, "null", "not-the-secret");
        assert!(wrong.starts_with("HTTP/1.1 403"), "{wrong}");
        assert!(!wrong.contains(SECRET), "{wrong}");

        let rebound = post(&format!("attacker.example:{port}"), "null", SECRET);
        assert!(rebound.starts_with("HTTP/1.1 403"), "{rebound}");
        assert!(!rebound.contains(SECRET), "{rebound}");

        let plain = http_raw(port, &format!("GET / HTTP/1.1\r\nHost: {local}"));
        assert!(plain.starts_with("HTTP/1.1 200"), "{plain}");
        assert!(!plain.contains("gitreant-secret"), "{plain}");
        assert!(!plain.contains("<base"), "{plain}");
        assert_eq!(header(&plain, "cache-control").as_deref(), Some("no-store"));
        assert_eq!(header(&plain, "clear-site-data"), None);
    })
    .await
    .unwrap();
}

/// Only requests addressed to a loopback name, and state changes from the
/// server's own page or from a client without a page, get through
/// (ADR 0038).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requests_from_other_sites_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    let mut session = Session::new();
    session.add(tmp.path()).unwrap();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(session).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    tokio::task::spawn_blocking(move || {
        assert!((0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            ping(port)
        }));
        let status = |resp: &str| resp.lines().next().unwrap_or_default().to_string();

        // A rebound name reaches nothing, not even a read.
        let rebound = http_raw(
            port,
            &format!("GET /api/list HTTP/1.1\r\nHost: attacker.example:{port}"),
        );
        assert!(status(&rebound).contains("403"), "{rebound}");
        assert!(!rebound.contains(&tmp.path().file_name().unwrap().to_string_lossy().to_string()));
        for host in ["localhost", "[::1]", "127.0.0.1"] {
            let resp = http_raw(
                port,
                &format!("GET /api/ping HTTP/1.1\r\nHost: {host}:{port}"),
            );
            assert!(status(&resp).contains("200"), "{host}: {resp}");
        }

        // Another site's page cannot change anything.
        for origin in [
            "http://attacker.example".to_string(),
            format!("http://127.0.0.1:{}", port.wrapping_add(1)),
            format!("https://127.0.0.1:{port}"),
        ] {
            let resp = http_raw(
                port,
                &format!("POST /api/shutdown HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {origin}"),
            );
            assert!(status(&resp).contains("403"), "{origin}: {resp}");
        }
        assert!(ping(port), "a refused shutdown must leave the server up");

        // Its own page and a client without a page can.
        let own = http_raw(
            port,
            &format!(
                "POST /api/refresh HTTP/1.1\r\nHost: localhost:{port}\r\nOrigin: http://localhost:{port}\r\nX-Gitreant-Token: {SECRET}"
            ),
        );
        assert!(status(&own).contains("200"), "{own}");
        let cli = http_raw(
            port,
            &format!("POST /api/refresh HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Gitreant-Token: {SECRET}"),
        );
        assert!(status(&cli).contains("200"), "{cli}");
    })
    .await
    .unwrap();
}

/// Each listed repository says how it came (ADR 0039): given at startup,
/// handed over by a client without a page, or added from the server's own
/// page, with the page's reason when it is one the server knows.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_list_says_how_each_repository_came() {
    let dirs: Vec<tempfile::TempDir> = (0..4).map(|_| tempfile::tempdir().unwrap()).collect();
    for dir in &dirs {
        init_repo_with_commit(dir.path());
    }
    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    let mut session = Session::new();
    session.add(dirs[0].path()).unwrap();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(session).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let paths: Vec<String> = dirs
        .iter()
        .map(|d| d.path().to_string_lossy().into_owned())
        .collect();
    let list = tokio::task::spawn_blocking(move || {
        assert!((0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            ping(port)
        }));
        post_repo(port, Some(SECRET), &paths[1]).unwrap();
        let from_page = |path: &str, reason: &str| {
            let body = serde_json::json!({ "path": path, "reason": reason }).to_string();
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            send(&mut stream, &format!("POST /api/repos HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1:{port}\r\nX-Gitreant-Token: {SECRET}\r\nConnection: close\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()));
            let mut resp = String::new();
            stream.read_to_string(&mut resp).unwrap();
            assert!(resp.starts_with("HTTP/1.1 200"), "{resp}");
        };
        from_page(&paths[2], "submodule");
        from_page(&paths[3], "anything else");
        http_get(port, "/api/list")
    })
    .await
    .unwrap();

    let body = list
        .lines()
        .find(|line| line.starts_with('['))
        .expect("list body");
    let entries: Vec<serde_json::Value> = serde_json::from_str(body).unwrap();
    let added = |dir: &tempfile::TempDir| {
        let name = dir
            .path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        entries
            .iter()
            .find(|e| e["name"] == name.as_str())
            .unwrap_or_else(|| panic!("{name} missing from {body}"))["added"]
            .clone()
    };
    assert_eq!(added(&dirs[0])["via"], "startup");
    assert_eq!(added(&dirs[1])["via"], "cli");
    assert_eq!(added(&dirs[2])["via"], "browser");
    assert_eq!(added(&dirs[2])["reason"], "submodule");
    assert_eq!(added(&dirs[3])["via"], "browser");
    assert!(
        added(&dirs[3]).get("reason").is_none(),
        "an unknown reason is dropped"
    );
    assert!(added(&dirs[0])["at"].as_i64().unwrap() > 1_700_000_000);
}

/// Every API request but the ping carries the server's secret; the page
/// and its files need none (ADR 0063).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn api_requests_need_the_servers_secret() {
    const SECRET: &str = "5ec2e7";
    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    tokio::spawn(async move {
        let state = AppState::new(Session::new()).with_secret(Secret::from_text(SECRET));
        serve(listener, state).await.unwrap();
    });
    tokio::task::spawn_blocking(move || {
        assert!((0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            ping(port)
        }));
        let status = |head: &str| {
            let resp = http_raw(port, &format!("{head}\r\nHost: 127.0.0.1:{port}"));
            resp.lines().next().unwrap_or_default().to_string()
        };
        assert!(status("GET /api/list HTTP/1.1").contains("401"));
        assert!(status("GET /api/list HTTP/1.1\r\nX-Gitreant-Token: 5ec2e8").contains("401"));
        assert!(status(&format!(
            "GET /api/list HTTP/1.1\r\nX-Gitreant-Token: {SECRET}"
        ))
        .contains("200"));
        assert!(status("POST /api/shutdown HTTP/1.1").contains("401"));
        let in_query = format!("GET /api/events?token={SECRET} HTTP/1.1");
        assert!(http_first_line(port, &in_query).contains("401"));
        assert!(status("GET /api/ping HTTP/1.1").contains("200"));
        assert!(status("GET / HTTP/1.1").contains("200"));
    })
    .await
    .unwrap();
}

/// A server proves it holds its secret without telling it (ADR 0064).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_server_proves_it_holds_its_secret() {
    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    tokio::spawn(async move {
        let state = AppState::new(Session::new()).with_secret(Secret::from_text(SECRET));
        serve(listener, state).await.unwrap();
    });
    tokio::task::spawn_blocking(move || {
        assert!((0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            ping(port)
        }));
        assert!(proves_secret(port, SECRET));
        assert!(!proves_secret(port, "another-secret"));
    })
    .await
    .unwrap();
}

/// Opening refuses a path into `.git` before any editor is looked up, and
/// takes a file in the working tree; an editor the list lacks runs nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn opening_refuses_a_path_into_git() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    std::fs::write(tmp.path().join("a.txt"), "a\n").unwrap();

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    let mut session = Session::new();
    session.add(tmp.path()).unwrap();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(session).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    tokio::task::spawn_blocking(move || {
        assert!((0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            ping(port)
        }));
        let list = http_get(port, "/api/list");
        let entries: serde_json::Value =
            serde_json::from_str(list.lines().find(|line| line.starts_with('[')).unwrap()).unwrap();
        let id = entries[0]["id"].as_str().unwrap().to_string();
        let open = |path: &str| {
            let body = serde_json::json!({ "repo": id, "path": path, "editor": 9999 });
            let resp = http_post_json(port, "/api/open-with", &body.to_string());
            resp.lines().next().unwrap_or_default().to_string()
        };
        assert!(
            open(".git/config").contains("400"),
            "{}",
            open(".git/config")
        );
        assert!(open("a.txt").contains("404"), "{}", open("a.txt"));
    })
    .await
    .unwrap();
}

/// A batch of counts tells listeners what it found for each commit, so a
/// page fills them in without reading the whole history again (ADR 0083).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_counted_batch_carries_its_counts() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    let head = String::from_utf8(
        Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(tmp.path())
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_string();

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    let mut session = Session::new();
    session.add(tmp.path()).unwrap();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(session).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let stream_text = tokio::task::spawn_blocking(move || {
        assert!((0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            ping(port)
        }));
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_millis(200)))
            .unwrap();
        send(&mut stream, &format!("GET /api/events HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Gitreant-Token: {SECRET}\r\nAccept: text/event-stream\r\n\r\n"));
        std::thread::sleep(std::time::Duration::from_millis(300));
        http_first_view(port);
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(10) {
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(_) => {}
            }
            let text = String::from_utf8_lossy(&buf);
            if let Some(at) = text.find("event: counted") {
                if text[at..].contains("\n\n") {
                    break;
                }
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    })
    .await
    .unwrap();

    let at = stream_text
        .find("event: counted")
        .unwrap_or_else(|| panic!("no counted event in {stream_text:?}"));
    let data = stream_text[at..]
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .expect("counted data line");
    let batch: serde_json::Value = serde_json::from_str(data).expect("counted payload is JSON");
    assert!(
        batch["repo"].as_str().is_some_and(|repo| !repo.is_empty()),
        "{batch}"
    );
    let commits = batch["commits"].as_array().expect("the batch's commits");
    assert_eq!(commits.len(), 1, "{batch}");
    assert_eq!(commits[0]["id"], head.as_str(), "{batch}");
    assert!(commits[0]["stat"]["added"].is_u64(), "{batch}");
}

/// The page asks where a commit parts from a branch, to diff it as
/// `base...commit` the way a pull request does.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_server_tells_where_a_commit_parts_from_a_branch() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(tmp.path())
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?} failed");
        String::from_utf8(output.stdout).unwrap().trim().to_string()
    };
    let root = git(&["rev-parse", "HEAD"]);
    git(&["switch", "-q", "-c", "topic"]);
    git(&["commit", "-q", "--allow-empty", "-m", "topic-1"]);
    let topic = git(&["rev-parse", "HEAD"]);
    git(&["switch", "-q", "main"]);
    git(&["commit", "-q", "--allow-empty", "-m", "main-1"]);

    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    let mut session = Session::new();
    session.add(tmp.path()).unwrap();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(session).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    tokio::task::spawn_blocking(move || {
        assert!((0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            ping(port)
        }));
        let list = http_get(port, "/api/list");
        let entries: serde_json::Value =
            serde_json::from_str(list.lines().find(|line| line.starts_with('[')).unwrap()).unwrap();
        let repo = entries[0]["id"].as_str().unwrap().to_string();
        let ask = |base: &str| {
            let body = serde_json::json!({ "repo": repo, "base": base, "target": topic });
            http_post_json(port, "/api/merge-base", &body.to_string())
        };
        let found = ask("main");
        assert!(found.starts_with("HTTP/1.1 200"), "{found}");
        let point: serde_json::Value =
            serde_json::from_str(found.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(point["id"], root.as_str());
        assert_eq!(point["summary"], "root");

        let missing = ask("no-such-branch");
        assert!(missing.starts_with("HTTP/1.1 400"), "{missing}");
    })
    .await
    .unwrap();
}

/// No spelling of an API path reaches an API handler without the secret:
/// the check and the router read the same path, so a spelling the check
/// does not take for an API path is not one the router takes for one
/// either (ADR 0063).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_spelling_of_an_api_path_answers_without_the_secret() {
    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(Session::new()).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    tokio::task::spawn_blocking(move || {
        assert!((0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            ping(port)
        }));
        let get = |path: &str, token: &str| {
            http_raw(
                port,
                &format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}{token}"),
            )
        };
        let answers_as_the_api = |resp: &str| {
            resp.starts_with("HTTP/1.1 200")
                && resp
                    .to_ascii_lowercase()
                    .contains("content-type: application/json")
        };
        let with_secret = get("/api/list", &format!("\r\nX-Gitreant-Token: {SECRET}"));
        assert!(answers_as_the_api(&with_secret), "{with_secret}");

        for path in [
            "/api/list",
            "/api/list/",
            "/api/list?token=x",
            "//api/list",
            "/./api/list",
            "/api/./list",
            "/api/ping/../list",
            "/api/ping/..%2Flist",
            "/%61pi/list",
            "/api%2Flist",
            "/API/list",
            "/api;x/list",
            "/api/about",
        ] {
            let resp = get(path, "");
            assert!(!answers_as_the_api(&resp), "{path}: {resp}");
        }
    })
    .await
    .unwrap();
}

/// A client without a page says how it came and nothing more: a reason in
/// its request is the page's to give, and is dropped (ADR 0039).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_client_without_a_page_gives_no_reason() {
    let shown = tempfile::tempdir().unwrap();
    init_repo_with_commit(shown.path());
    let handed = tempfile::tempdir().unwrap();
    init_repo_with_commit(handed.path());
    let (port, shown_id) = serving(shown.path()).await;
    let path = handed.path().to_string_lossy().into_owned();

    tokio::task::spawn_blocking(move || {
        let body = serde_json::json!({ "path": path, "reason": "submodule" }).to_string();
        let answer = http_post_json(port, "/api/repos", &body);
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");

        let list = json_of(&http_get(port, "/api/list"));
        let entries = list.as_array().expect("a list");
        let added = &entries
            .iter()
            .find(|entry| entry["id"] != shown_id.as_str())
            .unwrap_or_else(|| panic!("the handed repository is missing: {list}"))["added"];
        assert_eq!(added["via"], "cli", "{list}");
        assert!(added.get("reason").is_none(), "{list}");
    })
    .await
    .unwrap();
}

/// Revealing a file and choosing an application for it refuse a path into
/// `.git` or out of the repository before anything is started (ADR 0070).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn revealing_and_choosing_refuse_a_path_into_git_or_out_of_the_tree() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    let (port, id) = serving(tmp.path()).await;

    tokio::task::spawn_blocking(move || {
        for endpoint in ["/api/reveal", "/api/open-with-chooser"] {
            for path in [".git/config", "../outside.txt"] {
                let body = serde_json::json!({ "repo": id, "path": path }).to_string();
                let answer = http_post_json(port, endpoint, &body);
                assert!(
                    answer.starts_with("HTTP/1.1 400"),
                    "{endpoint} {path}: {answer}"
                );
            }
        }
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_view_asked_for_a_page_holds_only_that_many_commits() {
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_commit(tmp.path());
    let status = Command::new("git")
        .current_dir(tmp.path())
        .args(["commit", "--allow-empty", "-q", "-m", "second"])
        .env("GIT_AUTHOR_NAME", "T")
        .env("GIT_AUTHOR_EMAIL", "t@e.com")
        .env("GIT_COMMITTER_NAME", "T")
        .env("GIT_COMMITTER_EMAIL", "t@e.com")
        .status()
        .unwrap();
    assert!(status.success());
    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    let mut session = Session::new();
    session.add(tmp.path()).unwrap();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(session).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    tokio::task::spawn_blocking(move || {
        for _ in 0..50 {
            if ping(port) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let list = http_get(port, "/api/list");
        let entries: serde_json::Value =
            serde_json::from_str(list.lines().find(|l| l.starts_with('[')).unwrap()).unwrap();
        let id = entries[0]["id"].clone();
        let whole = serde_json::json!({ "repo": id }).to_string();
        let full = http_post_json(port, "/api/view", &whole);
        assert!(full.contains("\"root\""), "{full}");
        let one = serde_json::json!({ "repo": id, "limit": 1 }).to_string();
        let page = http_post_json(port, "/api/view", &one);
        assert!(page.contains("\"second\""), "{page}");
        assert!(!page.contains("\"root\""), "{page}");
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fetch_names_origin_for_a_tag_on_several_remotes() {
    let tmp = tempfile::tempdir().unwrap();
    let clone = tmp.path().join("clone");
    std::fs::create_dir(&clone).unwrap();
    init_repo_with_commit(&clone);
    let run = |dir: &Path, args: &[&str]| {
        let status = Command::new("git")
            .current_dir(dir)
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    };
    run(&clone, &["config", "push.gpgsign", "false"]);
    run(&clone, &["tag", "v1"]);
    run(&clone, &["tag", "v2"]);
    for remote in ["backup", "origin"] {
        let bare = tmp.path().join(remote).to_string_lossy().into_owned();
        run(tmp.path(), &["init", "-q", "--bare", &bare]);
        run(&clone, &["remote", "add", remote, &bare]);
        run(&clone, &["push", "-q", remote, "refs/tags/v1"]);
    }
    run(&clone, &["push", "-q", "backup", "refs/tags/v2"]);
    run(&clone, &["branch", "v2"]);

    let mut session = Session::new();
    let (id, _) = session.add(&clone).unwrap();
    let (listener, addr) = bind(0).await.unwrap();
    let port = addr.port();
    tokio::spawn(async move {
        serve(
            listener,
            AppState::new(session).with_secret(Secret::from_text(SECRET)),
        )
        .await
        .unwrap();
    });
    let view = tokio::task::spawn_blocking(move || {
        assert!(
            (0..50).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(50));
                ping(port)
            }),
            "server did not come up"
        );
        let fetched = http_post_json(port, "/api/fetch", "{}");
        assert!(fetched.contains("200 OK"), "{fetched}");
        let body = serde_json::json!({ "repo": id }).to_string();
        http_post_json(port, "/api/view", &body)
    })
    .await
    .unwrap();
    let body = view
        .lines()
        .find(|l| l.starts_with('{'))
        .expect("view body");
    let json: serde_json::Value = serde_json::from_str(body).unwrap();
    let refs = json["refs"].as_array().unwrap();
    let find = |name: &str, kind: &str| {
        refs.iter()
            .find(|r| r["name"] == name && r["kind"] == kind)
            .cloned()
            .unwrap_or_else(|| panic!("no {kind} {name}: {body}"))
    };
    assert_eq!(find("v1", "tag")["remote"], "origin");
    assert_eq!(find("v2", "tag")["remote"], "backup");
    assert!(find("v2", "branch").get("remote").is_none(), "{body}");
}

#[tokio::test]
async fn binds_only_the_loopback_interface() {
    let (_listener, addr) = bind(0).await.unwrap();
    assert!(addr.ip().is_loopback(), "bound {addr}");
}
