# sel — Codex 작업 지침

Rust TUI 듀얼 페인 파일 관리자. 설계는 Claude, 구현은 Codex가 담당한다.

## 먼저 읽을 것

1. `README.md` — 제품 목표
2. `docs/01-analysis/analysis.md` — 요구사항 ID (FR/NFR)
3. `docs/02-design/01-architecture.md` ~ `05-implementation-plan.md` — **구현 계약**
4. `docs/03-implementation/README.md` — 진행 규칙

## 규칙

- `docs/02-design/05-implementation-plan.md`의 마일스톤 M0부터 순서대로 구현한다.
- 설계와 다르게 해야 하면 코드를 바꾸기 전에 `docs/03-implementation/deviations.md`에 기록하고 보고한다. 모호한 점은 `questions.md`에 남긴다.
- 마일스톤 완료 조건: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` 모두 통과.
- **M3, M6, M8 완료 시 멈추고** `docs/03-implementation/progress.md`에 보고한 뒤 사용자 확인을 기다린다.
- 화면 문자열의 폭 계산·자르기·정렬은 반드시 `src/text` 모듈을 통해서만 한다 (`len()`/`chars().count()`로 레이아웃 계산 금지).
- 의존성은 `01-architecture.md` §2 목록 안에서만 추가한다.
- `unsafe`는 `libc`의 프로세스·시그널·터미널(PTY) 호출에 한정하고 `src/pty.rs`와 `src/exec/` 안에서만 쓴다. 이유를 주석(SAFETY)으로 남긴다.
- 문서와 사용자 대면 문자열은 한국어, 코드 식별자는 영어.
