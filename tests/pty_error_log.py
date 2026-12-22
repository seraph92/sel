"""실제 접속이나 인증 없이 Connect 오류가 날짜별 파일에 남는지 확인한다."""
import os
from datetime import date
from pathlib import Path
from tempfile import TemporaryDirectory
from pty_subshell import F10, Session


def check():
    with TemporaryDirectory() as tmp:
        ssh = Path(tmp) / "ssh"
        ssh.write_text("#!/bin/sh\necho 'ssh: connect to host localhost port 2222: Connection refused' >&2\nexit 255\n")
        ssh.chmod(0o700)
        s = Session(sel_env={"PATH": tmp + os.pathsep + os.environ["PATH"], "SEL_LANGUAGE": "en"})
        try:
            s.send(b"\x0b")
            s.send(b"seraph@localhost:2222/home/seraph\r")
            s.wait_screen("Cannot connect to server")
            s.pump(3.2)
            assert "Cannot connect to server" not in s.screen.text()
            s.send(F10)
            s.finish()
            path = s.state / "sel" / "logs" / f"error-{date.today()}.log"
            line = path.read_text()
            assert "[sftp.connect] seraph@localhost:2222" in line and "Connection refused" in line, line
            print(line.strip())
        finally:
            s.close()


if __name__ == "__main__":
    check()
