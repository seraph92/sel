# P2b-01 VFS 계층 설계

- 상태: **승인됨 (2026-12-22)**
- 근거: 분석 FR-18a~d, NFR-12~16. 현재 코드 사실(패널 위치 `cwd: PathBuf` 사용 29곳, `fs::` 계열 약 60곳/15개 파일)은 분석 §3 참조.
- 원칙: **로컬 동작·화면·성능은 변하지 않는다.** 리팩터링(B0)과 기능 추가(B2~)를 분리한다.

## 0. 기존 테스트와의 호환 계약 (동결 시그니처)

기존 테스트 92개는 아래 내부 API를 **그대로** 쓴다(`tests/exec.rs`, `input.rs`, `layout.rs`, `ops.rs`, `panel.rs`, `search.rs`). 기대값뿐 아니라 **컴파일되는 형태**도 바꾸지 않는다. 설계는 이를 지키도록 "필드 추가·함수 추가"만 하고 기존 것의 타입·모양을 바꾸지 않는다.

| 동결 항목 | 현재 사용처(테스트) | 설계 처리 |
|-----------|---------------------|-----------|
| `PanelState.cwd: PathBuf`, `pending: PathBuf`, `previous: Option<PathBuf>` (대입·비교) | `cwd = "/현재".into()`, `assert_eq!(p.cwd, …)` | **타입 유지.** 의미는 "그 VFS 안의 경로". VFS는 별도 필드 `vfs`, `pending_vfs`, `previous_vfs`(기본값=로컬)로 추가 |
| `Effect::LoadDir { panel, path, r#gen }` 패턴(필드 3개, `..` 없이 구조 분해) | `exec.rs`, `input.rs` | **모양 유지.** 실행기(`main.rs`)가 `state.panels[panel].pending_vfs`로 VFS를 얻는다 |
| `fs::listing::list(&Path, SortSpec, bool) -> io::Result<Vec<Entry>>`, `listing::spawn(tx, panel, path, gen, sort, resolve)` | 다수 | **유지**(로컬 전용 얇은 함수). 일반 경로는 `vfs::load`가 따로 제공, 실행기가 로컬이면 기존 `spawn`을 그대로 호출 |
| `Entry { … mode: u32, uid: u32, gid: u32 … }` 구조체 리터럴 | `search.rs:164` | **필드·타입 불변.** "알 수 없음"은 값으로 표현: `uid`/`gid` = `Entry::UNKNOWN_ID`(`u32::MAX`), `mode` = `0`(정보 줄에 `----------`) |
| `JobSpec { kind, sources, dest }` 리터럴, `ops::spawn`, `ops::spawn_with(spec, tx, renamer)`, `Effect::StartJob(JobSpec)` | `ops.rs` | **유지**(로컬↔로컬). 로컬 외가 낀 작업은 새 `Effect::StartJobVfs { spec, src, dst }`와 `ops::spawn_vfs`가 담당 |
| `Action::ALL` 길이 | `input.rs` | 36→39 (**사전 승인**, §6) |

테스트 파일 수정이 필요해지면 그것은 설계 위반이므로 `deviations.md`에 먼저 기록하고 멈춘다.

## 1. 핵심 타입

Unix 전용 앱이므로 모든 경로는 `PathBuf`(바이트열)를 그대로 쓴다. 압축 내부 경로·원격 경로도 `PathBuf`로 표현한다(정규화된 `/` 구분 경로).

```rust
// src/vfs/mod.rs
pub enum VfsKind { Local, Archive, Remote }

/// 같은 위치인지 비교하는 식별자. 로컬은 고정값, 압축은 (경로, mtime, 크기)의 해시,
/// 원격은 연결 번호.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct VfsId(pub u64);

#[derive(Clone, Copy, Default)]
pub struct Caps {
    pub write: bool,    // 새 파일 만들기(복사 대상이 될 수 있음)
    pub remove: bool,   // 삭제
    pub rename: bool,   // 이름 변경·같은 VFS 안 이동
    pub mkdir: bool,
    pub exec: bool,     // 셸 명령 실행·재귀 검색·편집기 실행(로컬만)
}

pub struct Cancel(Arc<AtomicBool>);          // 기존 ops 워커의 취소 플래그를 공용화
impl Cancel { pub fn check(&self) -> io::Result<()>; }   // 취소 시 ErrorKind::Interrupted

pub struct ListOut {
    pub entries: Vec<Entry>,    // `..` 없음, 정렬·숨김 필터 없음
    pub note: Option<String>,   // "항목이 많아 일부만 표시", "안전하지 않은 항목 N개 숨김" 등
}

pub trait Vfs: Send + Sync + 'static {
    fn id(&self) -> VfsId;
    fn kind(&self) -> VfsKind;
    fn caps(&self) -> Caps;
    /// 패널 제목·명령줄 앞부분에 쓰는 표시 문자열.
    fn label(&self, path: &Path) -> String;
    fn list(&self, dir: &Path, cancel: &Cancel) -> io::Result<ListOut>;
    /// 링크를 따르지 않는 조회(lstat).
    fn stat(&self, path: &Path) -> io::Result<Entry>;
    /// 링크를 따라간 결과가 디렉터리인지 등 대상 종류만 필요할 때.
    fn stat_follow(&self, path: &Path) -> io::Result<Entry>;
    /// 절대 경로 정규화. 로컬은 canonicalize, 원격은 REALPATH, 압축은 `..`/`.` 정리.
    fn canonical(&self, path: &Path) -> io::Result<PathBuf>;
    fn open_read(&self, path: &Path) -> io::Result<Box<dyn Read + Send>>;
    /// 여러 파일을 읽는다. 기본 구현은 `open_read` 반복.
    /// tar.gz처럼 항목별 임의 접근이 비싼 형식은 **한 번의 순차 스캔**으로 재정의한다.
    /// `f(i, reader)`는 `items[i]`의 내용을 받는다. 호출 순서는 구현이 정하며 순서는 보장하지 않는다.
    fn read_batch(&self, items: &[PathBuf], cancel: &Cancel,
                  f: &mut dyn FnMut(usize, &mut dyn Read) -> io::Result<()>) -> io::Result<()>;
    fn create(&self, path: &Path, opts: CreateOpts) -> io::Result<Box<dyn Writer>>;   // caps.write
    fn mkdir(&self, path: &Path, mode: u32) -> io::Result<()>;                        // caps.mkdir
    fn remove_file(&self, path: &Path) -> io::Result<()>;                              // caps.remove
    fn remove_dir(&self, path: &Path) -> io::Result<()>;                               // caps.remove
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;                        // caps.rename
    fn readlink(&self, path: &Path) -> io::Result<PathBuf>;
    /// 로컬 전용: 심볼릭 링크 만들기(로컬→로컬 복사에서만 사용). 기본 구현은 Unsupported.
    fn symlink(&self, target: &Path, link: &Path) -> io::Result<()>;
}

pub struct CreateOpts { pub mode: u32, pub mtime: Option<SystemTime> }

/// 임시 이름으로 쓰고 `commit`에서 최종 이름으로 확정한다. `Drop`은 중단(abort)으로 취급해 임시 파일을 지운다.
pub trait Writer: Write + Send {
    fn commit(self: Box<Self>) -> io::Result<()>;
}
```

`caps()`가 `false`인 연산은 호출하지 않는다. UI와 작업 엔진이 호출 전에 확인하고, 호출되면 `ErrorKind::Unsupported`를 돌려준다.

### 1.1 위치

```rust
#[derive(Clone)]
pub struct VfsRef { pub id: VfsId, pub vfs: Arc<dyn Vfs> }   // 비교는 id로
impl Default for VfsRef { /* 로컬 싱글턴 */ }
#[derive(Clone)]
pub struct Location { pub vfs: VfsRef, pub path: PathBuf }   // 이벤트·작업에 위치를 값으로 넘길 때
```

- `PanelState`는 §0에 따라 `cwd/pending/previous`(경로)와 `vfs/pending_vfs/previous_vfs`(VFS)를 **나란히** 가진다. 둘은 항상 함께 갱신한다(`PanelState::location()`/`set_location()` 헬퍼를 통해서만 바꾸는 것을 원칙으로 하고, 테스트의 직접 대입은 로컬 기본값 상태에서 일어난다).
- 압축 안의 압축, 원격 안의 압축은 지원하지 않는다(압축 파일은 **로컬 파일**만).
- `PanelState::local_path(&self) -> Option<&Path>`: `vfs.kind() == Local`일 때만 `Some(&self.cwd)`. 셸 실행·검색·`--cwd-file`·편집기·실행 파일 실행처럼 **로컬 전용인 곳은 이 접근자만** 쓴다(`None`이면 §4의 안내 메시지). 타입이 아니라 **접근자 + 코드 검토(grep)**로 실수를 막는다.

### 1.2 `Entry`

필드와 타입은 **그대로**다(§0). 로컬 메타가 없는 VFS는 다음 값으로 채운다.

| 필드 | 알 수 없을 때 |
|------|---------------|
| `mode` | `0` (정보 줄 `----------`). 압축 tar/zip과 원격은 가능하면 실제 값 |
| `uid`, `gid` | `Entry::UNKNOWN_ID = u32::MAX` (정보 줄 `?:?`) |
| `is_exec` | `mode`에서 파생 |
| `modified` | `None` |

## 2. 패널·이벤트

- `Effect::LoadDir { panel, path, r#gen }`은 **모양 유지**(§0). 실행기는 `state.panels[panel].pending_vfs`가 로컬이면 기존 `fs::listing::spawn`을 그대로 호출하고(경로·성능 동일), 아니면 `vfs::load::spawn`이 `Vfs::list`를 호출해 같은 `AppEvent::DirLoaded`로 결과를 돌려준다. `DirLoaded`의 `result`는 `Result<Vec<Entry>, String>`을 유지하고, 안내 문구(`ListOut.note`)는 **새 이벤트 `AppEvent::ListNote { panel, gen, note }`**로 따로 보낸다.
- 정렬·`..` 삽입·디렉터리 우선은 **VFS 공통 함수** `vfs::finish_listing(entries, sort, loc)`로 한 번만 구현한다. 현재 `fs::listing::list`의 정렬 로직을 옮긴다. `..` 항목: 로컬은 현재처럼 부모의 실제 메타, 그 외는 이름만 `..`인 합성 디렉터리.
- `Resolved` 이벤트: 로컬은 `canonicalize`, 원격은 `REALPATH`, 압축은 경로 정리. 모두 `vfs.canonical`.
- `PanelState.resolve`, `focus`, `marked`(이름 기준) 같은 기존 규칙은 그대로.
- 압축/원격을 **여는** 단계(색인, 접속)는 시간이 걸리므로 별도 Effect/Event:
  - `Effect::OpenArchive { panel, path, gen }` → `AppEvent::Opened { panel, gen, result: Result<(VfsRef, PathBuf), String>, note }` (성공 시 `(VfsRef, 시작 경로)`)
  - `Effect::Connect { panel, target, gen }` → 같은 `Opened` 이벤트(P2b-03 참조)
  - `Opened`가 성공이면 패널의 `pending_vfs`/`pending`을 설정하고 즉시 `LoadDir`를 이어서 요청한다. 실패면 패널 `error`에 메시지, 위치는 그대로.
  - 열기 중에는 패널 `loading=true`와 진행 문구(`압축 색인 중… N개` 등)를 표시하고 **`Esc`로 취소**한다(`PanelState.open_cancel: Option<Cancel>`).
- `PanelState`에 `last_local: PathBuf`를 추가한다(`Default` 빈 값)(마지막 로컬 위치). `--cwd-file`은 활성 패널이 비로컬이면 이 값을 기록한다.

## 3. 작업 엔진(`ops`) 일반화

`JobSpec`의 모양은 **유지**한다(§0). VFS 정보는 별도 값으로 전달한다.

```rust
pub struct JobSpec { pub kind: JobKind, pub sources: Vec<PathBuf>, pub dest: Option<PathBuf> }  // 불변
pub struct JobVfs { pub src: VfsRef, pub dst: VfsRef }   // 삭제·이름 변경·새 폴더는 src만 사용

// 로컬↔로컬 작업: 기존 그대로 Effect::StartJob(spec) → ops::spawn / spawn_with(spec, tx, renamer)
// 그 외(압축·원격이 하나라도 낌): Effect::StartJobVfs { spec, vfs } → ops::spawn_vfs(spec, vfs, tx)
```

- `begin_job`은 두 패널의 `vfs`가 모두 로컬이면 `StartJob`, 아니면 `StartJobVfs`를 낸다. 내부 구현은 **하나의 일반 엔진**(`JobVfs`를 받는 함수)이고 `spawn`/`spawn_with`는 로컬 `JobVfs`로 그것을 호출하는 얇은 래퍼다.
- 모든 `fs::*` 직접 호출을 `VfsRef`를 통한 호출로 바꾼다. 로컬→로컬은 같은 호출이 `LocalVfs`로 가며 결과·메시지는 동일해야 한다.
- 계획(plan) 단계: `list`/`stat`로 트리를 걷는다. `plan::same`(dev/ino 비교)은 **로컬↔로컬일 때만** 쓴다. 다른 VFS 사이에서는 같은 파일일 수 없다.
- 복사(copy): 원본 `open_read` → 대상 `create` → `commit`. 기존 `.sel-part` 임시 파일 + rename 규칙은 `Writer`의 책임이다(로컬 구현이 현재 동작을 그대로 옮김).
- `read_batch`: **원본이 압축이면** 계획 단계에서 파일 목록(아카이브 순서)을 만들고, 복사 단계는 `read_batch` 한 번으로 모든 파일을 받아 콜백 안에서 대상 파일을 쓴다. 충돌 확인 대화상자는 콜백 안에서 동기적으로 응답을 기다린다(스트림은 열린 채 유지). 로컬/원격 원본은 파일마다 `open_read`(기본 구현).
- 이동(move): 로컬 같은 VFS면 기존 `Renamer`(rename, 교차 장치면 복사+삭제). 원격 같은 연결이면 `rename`. 서로 다른 VFS면 **복사 후 원본 삭제**(원본 VFS가 `remove` 불가이면 시작 전에 거절: `압축 파일 안의 항목은 이동할 수 없습니다. 복사를 사용하세요`).
- 심볼릭 링크: **로컬→로컬은 현재 동작 유지**(링크 재생성). 그 외 조합은 링크를 **건너뛰고** 완료 요약에 `링크 N개 건너뜀`을 포함한다.
- 권한/시각: 대상에 `mode & 0o777`(setuid/setgid/sticky 제거)과 mtime을 적용한다(실패는 무시, 파일 내용 성공이 우선).
- 허용 조합(시작 전에 검사, 불가 시 이유 안내):

| 원본 \ 대상 | 로컬 | 압축 | 원격 |
|-------------|------|------|------|
| 로컬 | 복사/이동 | ✗ 읽기 전용 | 복사/이동 |
| 압축 | 복사 (이동 ✗) | ✗ | 복사 (이동 ✗) |
| 원격 | 복사/이동 | ✗ | 복사/이동(**P2d부터 허용**): 같은 연결 안의 이동은 서버 rename, 그 외는 로컬을 거치지 않는 스트리밍 중계(읽기 → 쓰기)이며 이동은 복사가 성공한 항목만 원본 삭제. 이전에는 시작 전 거절이었다 |

- 삭제/이름 변경/새 폴더: 해당 VFS의 `caps`가 허용할 때만. 압축은 모두 거절.
- 진행률·취소·충돌/오류 질문(`JobEvent`)은 구조 변경 없음. `JobEvent`의 경로 필드는 표시용 `PathBuf`(원본 VFS 내부 경로)로 유지한다.
- 완료 후 두 패널 새로고침 규칙은 기존과 같다(각 패널의 `Location`으로).

## 4. 로컬 전용 기능의 가드

`PanelState::local_path()`가 `None`이면 아래를 한다. 안내는 상태 줄 메시지(2초 표시)이며 무반응 금지.

| 기능 | 비로컬에서의 동작 | 메시지 |
|------|------------------|--------|
| 셸 명령 실행(Enter, `!`) | 실행 안 함, 명령줄 유지 | `압축/원격 위치에서는 명령을 실행할 수 없습니다. 로컬 패널로 이동하세요` |
| 재귀 이름/내용 검색(`Find`) | 대화상자 열지 않음 | `이 위치에서는 검색할 수 없습니다(로컬 디렉터리 전용)` |
| 빠른 필터, 정렬, 마크, 숨김 토글, 히스토리, 팔레트 | **동작** | — |
| F3 보기 | 임시 파일로 꺼내(Stage) 외부 뷰어 실행(§5) | 진행 대화상자 |
| F4 편집 | 거절 | `압축/원격 파일은 편집할 수 없습니다. 복사한 뒤 편집하세요` |
| Enter(파일) | 실행하지 않고 안내(압축 파일이 아닌 한) | `복사하거나 F3으로 보세요` |
| `MirrorPanel`/`SwapPanels` | 동작(위치 통째로 교환/복제) | — |
| `--cwd-file` | `last_local` 기록 | — |

내부 `cd` 확장(명령줄): 활성 패널이 비로컬이면 `cd <상대/절대 경로>`는 **그 VFS 안에서** 해석한다. `cd`만 입력하면 그 VFS의 시작 위치(압축: 루트, 원격: 접속 시 홈). `cd sftp://...`는 새 연결(P2b-03), `cd /경로/파일.zip`처럼 압축 파일을 가리키면 그 압축을 연다. 로컬에서도 `cd`가 압축 파일을 가리키면 연다. 기존 "cd 인자 1개, 셸 메타문자 없음" 규칙은 유지한다.

## 5. 임시 스테이징(Stage)

압축·원격의 파일을 외부 프로그램(뷰어)에 넘기려면 로컬 파일이 필요하다.

- `JobKind::Stage`(작업 엔진 재사용): 선택 파일 **하나**를 `$XDG_RUNTIME_DIR/sel-<pid>-<n>/`(없으면 `$TMPDIR`)의 0700 디렉터리에 해제/다운로드. 크기가 `view_max_bytes`(기본 64 MiB)를 넘으면 시작 전에 거절(`파일이 너무 커서 볼 수 없습니다. 복사한 뒤 여세요`). 진행·취소는 복사 작업과 같은 대화상자.
- 완료되면 `Effect::OpenPager(temp_path)`. 뷰어가 끝나면(또는 앱 종료/패닉 정리 시) 임시 디렉터리를 삭제한다. 시작 시 `sel-*` 중 **자신의 소유가 아닌 것이나 살아 있는 PID의 것**은 건드리지 않고, 죽은 PID의 잔재만 정리한다.
- F3 뷰어가 내장이라면(현재는 외부 pager) 내장 전환 시 Stage 없이 스트림을 쓸 수 있도록 `open_read` 기반으로 유지한다.

## 6. 호환성·성능 계약

- 로컬 5만 항목 목록: 첫 목록 ≤ MVP 기준 ±20%(현재 약 129ms), PageUp 중앙값 ±20%. `dyn Vfs` 호출은 디렉터리당 1회라 영향이 작다. `Entry` 생성 경로는 현 `fs::listing::entry`를 그대로 `LocalVfs::stat`에서 재사용한다.
- 기존 테스트 92개는 **파일 수정 없이** 통과해야 한다(§0의 동결 시그니처).
- `Action::ALL` 길이 기대값은 새 액션(`Connect`, `Disconnect`, `OpenAsArchive`) 추가로 **36 → 39**가 된다. 이는 이 설계가 사전 승인 대상으로 명시한 변경이며 `deviations.md`에 기록한다(Phase 2a와 같은 처리). 이 외의 기대값 변경은 사전 보고 대상이다.

## 7. 테스트 전략

- **MemVfs**(테스트 전용 인메모리 VFS, `tests/common/memvfs.rs`)로 VFS 일반 경로를 압축·원격 구현 전에 검증한다: 목록/정렬/`..`, 복사 조합 허용·거절 메시지, 읽기 전용 거절, `Writer` 중단 시 임시 파일 정리, `read_batch` 호출 횟수(압축 순차 스캔 전제), 취소.
- 로컬 회귀: 기존 92개 + 신규 `vfs_local` 테스트(LocalVfs가 이전 `fs::listing`/`ops`와 같은 결과).
- 로컬 전용 가드: 비로컬 `Location`에서 실행·검색·편집이 **막히고 안내가 나오는지** MemVfs로 검증.

## 8. 수용 기준

1. 기존 92개 테스트가 **테스트 파일 수정 없이** 통과(`Action::ALL` 길이 기대값 36→39만 예외), clippy/fmt 통과, 새 `unsafe` 없음.
2. 5만 항목 로컬 목록 성능 ±20%, 입력 반응 지연 불변(`tests/large_dir.py`).
3. `grep`으로 확인: 셸 실행·검색·`--cwd-file`·편집기·실행 파일 실행 호출부는 모두 `PanelState::local_path()`를 거친다.
4. MemVfs 기반 테스트로 허용 조합 표의 모든 칸(허용/거절)과 안내 메시지가 검증됨.
5. Stage 임시 파일이 정상/취소/오류/종료 모든 경우에 삭제됨(테스트).
