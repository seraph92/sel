# P2c-01 PTY 서브셸 설계

## 1. 모듈과 타입

```
src/pty.rs        // PTY 생성, 셸 기동, winsize, 포그라운드 그룹 조회, 종료 정리 (이 파일에만 새 unsafe)
src/subshell.rs   // 서브셸 상태 기계, 중계 루프, 출력 버퍼, cwd 동기화 로직
```

```rust
// src/pty.rs
pub struct Pty { pub master: OwnedFd, pub child: Child }   // child = std::process::Child
pub fn spawn(shell: &Path, args: &[&str], cwd: &Path, size: (u16,u16), env: &[(&str,&str)]) -> io::Result<Pty>;
impl Pty {
    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()>;     // TIOCSWINSZ
    pub fn foreground_pgrp(&self) -> io::Result<i32>;                 // tcgetpgrp(master)
    pub fn shell_pgrp(&self) -> i32;                                  // 셸 자신의 pid(=세션 리더 pgid)
    pub fn is_idle(&self) -> bool { fg == shell_pgrp }                // 셸이 프롬프트 대기 중
    pub fn signal_foreground(&self, sig: i32);                        // kill(-fg, sig)
    pub fn hangup_and_reap(&mut self);                                // SIGHUP→(200ms)SIGKILL 그룹, wait
    pub fn cwd(&self) -> Option<PathBuf>;                             // /proc/<pid>/cwd (Linux)
}
```

- **생성**: `libc::openpty(&mut master, &mut slave, null, null, &winsize)`. `Command::new(shell)`에 `stdin/stdout/stderr = slave 복제`, `pre_exec`에서 `setsid()`와 `ioctl(0, TIOCSCTTY, 0)`(제어 터미널 지정), `current_dir(cwd)`, `env`(`SEL_SUBSHELL=1` 추가, `TERM` 상속). 부모는 slave를 닫는다. master는 `O_CLOEXEC` + 논블로킹이 아닌 **poll 기반** 읽기.
- **기동 인자**: 셸 이름이 `bash`/`zsh`/`fish`/`sh`/`dash`/`ksh`면 `-i`(대화형). 그 외는 인자 없이. 로그인 셸(`-l`)로 하지 않는다. `[subshell] shell`로 재정의 가능.
- 각 `unsafe` 블록에는 SAFETY 주석(유효 포인터, fd 소유권, async-signal-safe 호출만 pre_exec 안에서 사용). 목록: `openpty`, `pre_exec{setsid, ioctl(TIOCSCTTY)}`, `ioctl(TIOCSWINSZ)`, `tcgetpgrp`, `kill`. 총 5~7블록.

## 2. 상태 기계

```rust
enum SubshellState { None, Running(Pty), Exited(code) }
struct Subshell { state, buffer: RingBuf /*최대 buffer_kib*/, reader: JoinHandle, ... }
```

- **읽기 스레드**: master를 계속 읽어 `Arc<Mutex<Shared>>`에 쌓는다. 화면에 보이는 중(`visible=true`)이면 즉시 stdout에 쓰고, 아니면 링 버퍼에 보관(초과분은 오래된 것부터 버림, 버림 발생 시 재생 앞에 안내 한 줄은 쓰지 않는다). EOF/EIO면 `Exited`로 전이하고 메인 루프에 `AppEvent::SubshellExited{code}`를 보낸다.
- **진입(`Subshell` 액션)**:
  1. 이미 `SEL_SUBSHELL`이 설정된 환경(서브셸 안에서 sel 실행)이면 `이미 서브셸 안에서 실행 중입니다` 안내하고 중단.
  2. 없으면 기동(`cwd` = 활성 패널이 로컬이면 그 경로, 아니면 `last_local`). 시작 실패는 오류 대화상자.
  3. 있으면 `cd_on_enter`가 켜져 있고 셸이 `is_idle()`이며 활성 패널 로컬 경로 ≠ 셸 cwd이면 `\x15`(줄 지우기) + ` cd -- '<경로(작은따옴표 이스케이프)>'\n`을 보낸다(앞 공백: `HISTCONTROL=ignorespace` 사용자는 히스토리 제외). 한가하지 않으면 보내지 않는다.
  4. 터미널 전환: 입력 큐 비우기 → `disable_raw_mode` 하지 **않는다**(raw 유지: 우리가 바이트를 직접 중계) → `LeaveAlternateScreen`, 커서 표시 → 중계 시작.
  5. 재진입 때는 버퍼에 쌓인 출력을 먼저 재생하고 포그라운드가 셸이 아니면 `signal_foreground(SIGWINCH)`로 재그림 유도(셸 프롬프트만 있는 경우는 보내지 않아 불필요한 재그림 방지).
- **중계 루프(메인 스레드, 서브셸 동안 이벤트 루프 대신 실행)**: `poll(stdin, 100ms)`.
  - stdin에서 읽은 청크를 스캔해 `0x1D`(`Ctrl+]`)가 있으면 그 앞 바이트만 master에 쓰고 **전환**(뒤 바이트는 버려 두지 않고 패널 입력 큐 앞쪽에 되돌려 놓는다). 없으면 전부 master에 쓴다. master 쓰기는 부분 쓰기/`EAGAIN`을 처리하는 루프(출력이 막힐 때 입력이 멈추지 않도록 읽기 스레드와 분리되어 있어 교착 없음).
  - 100ms마다 `crossterm::terminal::size()`를 확인해 바뀌면 `Pty::resize`(커널이 셸 그룹에 SIGWINCH 전달).
  - 읽기 스레드가 `Exited`를 알리면 루프 종료.
- **복귀**: raw 유지, `EnterAlternateScreen` + 화면 지우기, 읽기 스레드는 `visible=false`. `sync_cwd`가 켜져 있고 `pty.cwd()`가 활성 패널의 로컬 경로와 다르면 활성 패널을 그 경로로 이동(`Effect::LoadDir`; 디렉터리가 사라졌으면 무시). 전체 재그림.
- **셸 종료(`Exited`)**: 중계 루프를 빠져나와 패널로 복귀하고 상태 줄에 `서브셸이 종료되었습니다(종료 코드 N)`(신호면 `신호 N`). `state = None`.
- **sel 종료**: `Quit` 시 서브셸이 `Running`이면 `is_idle()`일 때는 바로 `hangup_and_reap`, 한가하지 않으면 기존 종료 확인 대화상자 흐름에 `서브셸에서 실행 중인 작업이 있습니다. 종료하면 중단됩니다`를 추가. 모든 경로(정상 종료, 오류 반환, 패닉 훅)에서 `Drop`이 `hangup_and_reap`을 호출한다.
- **터미널 복원(NFR-21)**: 기존 `Return`/종료 가드에 서브셸 전환 상태를 통합. 중계 중 어떤 오류든 `EnterAlternateScreen`+raw 복원 후 오류 전파. 셸이 터미널을 이상한 모드로 남겼을 가능성(예: 비정상 종료한 vim)에 대비해 복귀 시 `tcsetattr`로 sel이 원하는 raw 설정을 **다시 적용**하고 커서 표시, 마우스·붙여넣기 모드 해제 시퀀스(`\x1b[?1000l\x1b[?1002l\x1b[?1006l\x1b[?2004l`)와 화면 속성 리셋(`\x1b[0m`)을 보낸다.

## 3. 키·액션·설정

- 액션 `Subshell`(팔레트 이름 `서브셸`), `Action::ALL` 39→40(사전 승인). 기본 키: classic·mac·remote 모두 `ctrl+]`.
- chord 처리: `KeyChord` 파서에 `ctrl+]`(별칭 `ctrl+5`)를 추가. 정규 표기는 `ctrl+]`, `--keytest`에 `ctrl+] (ctrl+5)`로 표시. 사용자 키 덮어쓰기에서 `ctrl+]` 문자열 허용, 고정 키/금지 chord 목록은 불변.
- 서브셸 안에서 sel을 중첩 실행하면 `SEL_SUBSHELL`로 감지해 거절하지만, 서브셸 **밖**에서 실행한 sel은 정상.
- 힌트 바/README 키 표(`tests/readme.rs`)에 `Subshell` 행 추가(세 프로파일 모두 `Ctrl+]`).
- 설정 `[subshell]`:

```toml
[subshell]
shell = ""            # 비우면 $SHELL, 없으면 /bin/sh
cd_on_enter = true    # 진입 시 셸이 한가하면 활성 패널 경로로 cd
sync_cwd = true       # 복귀 시 셸의 현재 디렉터리로 패널 이동
buffer_kib = 1024     # 패널 화면 동안 셸 출력 보관량(64~16384)
```

잘못된 값은 항목 경고 + 기본값(Phase 2a 규칙), `--check-config`/`ReloadConfig` 반영(실행 중인 셸에는 다음 기동부터).

## 4. 비로컬/비Linux/보안
- 활성 패널이 비로컬이면 진입은 되지만 `cd_on_enter`는 건너뛴다. 복귀 시 `sync_cwd`는 **비로컬 패널은 건드리지 않는다**(로컬 패널로 판단되는 경우만 이동; 활성이 비로컬이면 반대 패널이 로컬일 때 그 패널을 이동하지 않고 `last_local`만 갱신).
- `/proc`이 없으면 `cwd()`는 `None`이라 셸→패널 동기화는 조용히 생략(문서화).
- 셸 경로는 설정/`$SHELL`에서만 오고 사용자 명령줄 입력은 쓰지 않는다. `cd` 주입 경로는 작은따옴표 이스케이프(`'` → `'\''`)로 인용하며 개행/NUL이 있는 경로는 주입하지 않는다.
- 셸은 sel과 같은 사용자 권한이다(권한 상승 없음).

## 5. 테스트 계획
**단위(`src/pty.rs`, `src/subshell.rs`)**: openpty+spawn 후 `echo` 출력 읽기, winsize 반영(`stty size`), `is_idle`/`foreground_pgrp`(sleep 실행 중 false), `hangup_and_reap`이 그룹 전체를 정리, 링 버퍼 한도/버림, `0x1D` 스캔(청크 중간/처음/끝/연속), `cd` 인용 함수(작은따옴표·공백·한글·개행 거절), 셸 인자 선택.
**통합(PTY 하네스 `tests/pty_subshell.py`, 실제 sel 바이너리)**:
1. `Ctrl+]` → `echo hi` 출력 확인 → `Ctrl+]` → 패널 화면 복귀(화면 문자열).
2. 환경변수 `export FOO=1` 후 복귀·재진입해도 유지, 셸 히스토리 유지.
3. 셸에서 `cd /tmp` → 복귀 → 활성 패널 경로 `/tmp`(제목). 패널에서 다른 디렉터리 이동 → 진입 → `pwd` 출력이 그 경로.
4. `sleep 30` 실행 중 `Ctrl+C` → 프롬프트 복귀, sel 생존. `Ctrl+Z`/`fg`.
5. 창 크기 변경(TIOCSWINSZ on pty) → `stty size` 갱신.
6. `exit` → 패널 복귀 + 안내 문구, 다시 `Ctrl+]` → 새 셸(환경변수 초기화 확인).
7. 서브셸에서 `sleep 100 &` 후 sel 종료 → 확인 흐름(셸이 한가하면 종료) 및 종료 후 프로세스 잔재 0.
8. 셸을 외부에서 SIGKILL → 패널 복귀와 안내, 터미널 모드 복원(`termios` 비교).
9. `less`/`vim` 실행 → `Ctrl+]` → 패널 → `Ctrl+]` → 재그림(`SIGWINCH`) 후 `q`로 정상 종료.
10. `SEL_SUBSHELL` 설정 환경에서 진입 거절 안내.
**회귀**: 기존 247개 무수정, 일반/vim `pty.py`, 로컬 성능(`large_dir.py` ±20%).

## 6. 한계(문서화)
- 패널 화면 동안 셸이 낸 출력은 재진입 때 **한 번에 재생**된다(전체 화면 앱은 재그림에 의존).
- 비Linux에서는 셸→패널 cwd 동기화 없음.
- 서브셸 화면 위에 패널 오버레이는 없다(항상 전체 화면 전환).
- 셸이 한가한 상태 판정은 포그라운드 프로세스 그룹 기준이라, 셸 내장 `read` 같은 대기 중에는 한가하다고 판단해 `cd`를 주입할 수 있다(줄 지우기 포함, 문서화).
