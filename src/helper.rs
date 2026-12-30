//! 선택 기능의 외부 처리기는 고정 스크립트만 실행한다. 입력은 표준 입력으로 전달한다.
use crate::{i18n::pick, vfs::Cancel};
use std::{
    io::{self, Read, Write},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
pub fn python(script: &str, data: Vec<u8>, cancel: &Cancel) -> io::Result<Vec<u8>> {
    let mut child = ["python3", "python"]
        .into_iter()
        .find_map(|exe| {
            Command::new(exe)
                .args(["-I", "-c", script])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()
        })
        .ok_or_else(|| io::Error::other(pick("Python 3이 필요합니다", "Python 3 is required")))?;
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        stdout.take(16 * 1024 * 1024).read_to_end(&mut out)?;
        Ok::<_, io::Error>(out)
    });
    let writer = std::thread::spawn(move || stdin.write_all(&data));
    let start = Instant::now();
    let status = loop {
        if cancel.is_cancelled() || start.elapsed() > Duration::from_secs(6) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::ErrorKind::TimedOut.into());
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        std::thread::sleep(Duration::from_millis(20))
    };
    let out = reader.join().map_err(|_| io::ErrorKind::BrokenPipe)??;
    if !status.success() || out.len() >= 16 * 1024 * 1024 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    writer.join().map_err(|_| io::ErrorKind::BrokenPipe)??;
    Ok(out)
}
