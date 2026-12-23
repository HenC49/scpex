//! End-to-end transfer through the real `ssh`/`scp` binaries against a
//! throwaway sshd on 127.0.0.1:2233. Opt-in: these tests are `#[ignore]`d and
//! only run against the fixture described in the README.

use crate::connections::Connection;
use crate::remote::{binary, list_remote, shell_quote};
use crate::transfer::{run_items, Direction, TransferProgress, TransferRequest};
use std::{path::Path, process::Command, sync::Mutex};

const FIXTURE: &str = "/tmp/scpex-e2e";

fn conn() -> Connection {
    Connection {
        id: "e2e".into(),
        name: "e2e".into(),
        // An alias from the fixture's ssh config, which also pins the identity
        // and known_hosts so the user's real ~/.ssh is never touched.
        host: "testhost".into(),
        port: 2233,
        user: std::env::var("USER").unwrap_or_default(),
    }
}

/// Run a shell command on the "remote" (the fixture wrappers add `-F <config>`).
fn ssh(command: &str) {
    let status = Command::new(binary("ssh"))
        .args(["-o", "BatchMode=yes", "-p", "2233", "testhost", command])
        .status()
        .expect("ssh wrapper runs");
    assert!(status.success(), "remote setup failed: {command}");
}

fn request(direction: Direction, items: &[&str], target_dir: &str) -> TransferRequest {
    TransferRequest {
        id: None,
        connection: conn(),
        items: items.iter().map(|item| item.to_string()).collect(),
        direction,
        target_dir: target_dir.to_string(),
    }
}

async fn transfer(req: TransferRequest) -> (Result<(), String>, Vec<TransferProgress>) {
    let events = Mutex::new(Vec::new());
    let result = run_items(&|p| events.lock().unwrap().push(p), "e2e", &req).await;
    let events = events.into_inner().unwrap();
    // Progress is reported relative to the item: every item is announced at 0,
    // and an item that succeeded ends at 100.
    for (index, _) in req.items.iter().enumerate() {
        let mine: Vec<&TransferProgress> = events.iter().filter(|p| p.index == index).collect();
        assert_eq!(mine.first().map(|p| p.percent), Some(0), "item {index} not announced");
        if result.is_ok() {
            assert_eq!(mine.last().map(|p| p.percent), Some(100), "item {index} not completed");
        }
    }
    (result, events)
}

#[tokio::test]
#[ignore = "needs the local test sshd"]
async fn uploads_and_downloads_through_real_ssh() {
    assert!(
        Path::new(&format!("{FIXTURE}/bin/ssh")).exists(),
        "fixture missing; see README"
    );
    // The wrappers must shadow the real binaries for `binary()`'s PATH lookup.
    // SAFETY: single-threaded test body, nothing else reads the environment.
    unsafe {
        std::env::set_var(
            "PATH",
            format!("{FIXTURE}/bin:{}", std::env::var("PATH").unwrap_or_default()),
        );
    }

    let remote = format!("{FIXTURE}/remote/e2e dst");
    let local = format!("{FIXTURE}/local/e2e src");
    let down = format!("{FIXTURE}/local/e2e down");
    let _ = std::fs::remove_dir_all(format!("{FIXTURE}/local/e2e src"));
    let _ = std::fs::remove_dir_all(&down);
    std::fs::create_dir_all(format!("{local}/星 dir")).unwrap();
    std::fs::create_dir_all(&down).unwrap();
    std::fs::write(format!("{local}/my file.txt"), "local data").unwrap();
    std::fs::write(format!("{local}/星 dir/inner file.txt"), "inner").unwrap();
    std::fs::write(format!("{local}/b[x]*.txt"), "glob").unwrap();
    ssh(&format!(
        "rm -rf {r} && mkdir -p {r}/dl\\ dir && printf hello > {r}/dl\\ dir/a\\ b.txt",
        r = shell_quote(&remote)
    ));

    // Upload a file with spaces, a directory tree with non-ASCII, and a name
    // made of glob metacharacters.
    let (result, events) = transfer(request(
        Direction::Upload,
        &[&format!("{local}/my file.txt"), &format!("{local}/星 dir"), &format!("{local}/b[x]*.txt")],
        &remote,
    ))
    .await;
    result.unwrap();
    assert!(
        events.iter().any(|p| !p.speed.is_empty()),
        "no meter line captured from the pseudo-terminal: {events:?}"
    );
    let mut names: Vec<&str> = events.iter().map(|p| p.name.as_str()).collect();
    names.dedup();
    assert_eq!(names, ["my file.txt", "星 dir", "b[x]*.txt"]);

    let listing = list_remote(&conn(), &remote).await.unwrap();
    let names: Vec<&str> = listing.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["dl dir", "星 dir", "b[x]*.txt", "my file.txt"]);

    // Download the lot back, including a name whose unescaped form would have
    // matched a different file.
    let (result, _) = transfer(request(
        Direction::Download,
        &[&format!("{remote}/my file.txt"), &format!("{remote}/b[x]*.txt"), &format!("{remote}/星 dir")],
        &down,
    ))
    .await;
    result.unwrap();
    assert_eq!(std::fs::read(format!("{down}/my file.txt")).unwrap(), b"local data");
    assert_eq!(std::fs::read(format!("{down}/b[x]*.txt")).unwrap(), b"glob");
    assert_eq!(std::fs::read(format!("{down}/星 dir/inner file.txt")).unwrap(), b"inner");
}

#[tokio::test]
#[ignore = "needs the local test sshd"]
async fn failures_carry_the_scp_diagnostics() {
    // SAFETY: single-threaded test body, nothing else reads the environment.
    unsafe {
        std::env::set_var(
            "PATH",
            format!("{FIXTURE}/bin:{}", std::env::var("PATH").unwrap_or_default()),
        );
    }
    let remote = format!("{FIXTURE}/remote/e2e dst");
    ssh(&format!("rm -rf {r}", r = shell_quote(&remote)));

    let (result, _) = transfer(request(
        Direction::Download,
        &[&format!("{remote}/no such file")],
        "/tmp/scpex-e2e/local",
    ))
    .await;
    let err = result.unwrap_err();
    assert!(err.contains("路径不存在"), "{err}");
    assert!(err.contains("No such file"), "{err}");

    // scp must refuse rather than create a directory named like the file.
    let (result, _) = transfer(request(
        Direction::Upload,
        &["/etc/hosts"],
        &format!("{remote}/missing dir"),
    ))
    .await;
    assert!(result.unwrap_err().contains("hosts"));
    let parent = list_remote(&conn(), &format!("{FIXTURE}/remote")).await.unwrap();
    assert!(!parent.entries.iter().any(|e| e.name == "hosts"));
}
