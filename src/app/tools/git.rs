use super::*;
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
};

pub(super) fn report(dir: &Path, action: Action, c: &Cancel) -> Lines {
    let mut command = Command::new("git");
    command
        .current_dir(dir)
        .args([
            "--no-pager",
            "--no-optional-locks",
            "-c",
            "core.quotePath=false",
            "-c",
            "core.fsmonitor=false",
        ])
        .env("GIT_TERMINAL_PROMPT", "0");
    match action {
        GitStatus => command.args(["status", "--short", "--branch"]),
        GitLog => command.args(["log", "-100", "--oneline", "--decorate"]),
        _ => {
            command.args(["diff", "--no-ext-diff", "--no-textconv", "--no-color"]);
            if action == GitStaged {
                command.arg("--cached");
            }
            &mut command
        }
    };
    let mut child = command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("git · {}", crate::error::describe(&e)))?;
    let mut stdout = child.stdout.take().unwrap();
    const MAX: u64 = 4 * 1024 * 1024;
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::Builder::new()
        .name("git-output".into())
        .spawn(move || {
            let mut data = vec![];
            let result = stdout
                .by_ref()
                .take(MAX)
                .read_to_end(&mut data)
                .map(|_| data);
            let _ = tx.send(result);
        });
    if let Err(e) = reader {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e.to_string());
    }
    let result = loop {
        if c.is_cancelled() {
            break Err(std::io::ErrorKind::Interrupted.into());
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(r) => break r,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => break Err(std::io::ErrorKind::BrokenPipe.into()),
        }
    };
    let limited = result.as_ref().is_ok_and(|data| data.len() as u64 == MAX);
    if limited || result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let data = result.map_err(|e| e.to_string())?;
    if !status.success() && !limited {
        return Err(pick(
            "Git 조회 실패 · 저장소와 커밋을 확인하세요",
            "Git query failed · check repository and commits",
        )
        .into());
    }
    let mut lines = vec![];
    for line in String::from_utf8_lossy(&data).lines() {
        c.check().map_err(|e| e.to_string())?;
        lines.push(line.to_owned());
        if lines.len() == 50000 {
            break;
        }
    }
    if limited || lines.len() == 50000 {
        lines.push(pick("표시 한도 도달", "Display limit reached").into())
    }
    Ok(lines.into())
}

#[test]
fn git_status_and_staged_diff() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    assert!(report(dir, GitStatus, &Cancel::new()).is_err());
    assert!(
        Command::new("git")
            .args(["init", "-q"])
            .current_dir(dir)
            .status()
            .unwrap()
            .success()
    );
    std::fs::write(dir.join("a.txt"), "inside").unwrap();
    assert!(
        report(dir, GitStatus, &Cancel::new())
            .unwrap()
            .lines
            .iter()
            .any(|l| l.contains("?? a.txt"))
    );
    assert!(
        Command::new("git")
            .args(["add", "a.txt"])
            .current_dir(dir)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        report(dir, GitStaged, &Cancel::new())
            .unwrap()
            .lines
            .iter()
            .any(|l| l.contains("+inside"))
    );
}
