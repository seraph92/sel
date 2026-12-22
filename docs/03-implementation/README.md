# 03. 구현 단계 (Codex)

- 상태: **구현 단계 종료 — MVP 인수 승인 (2026-12-21)**
- 구현 담당: Codex / 설계·검토: Claude / 단계 종료 승인: 사용자

## 이 디렉터리의 파일

| 파일 | 작성자 | 용도 |
|------|--------|------|
| `README.md` | Claude | 본 문서. 진행 규칙과 진행 현황 |
| `deviations.md` | Codex | 설계와 다르게 해야 했던 항목 기록 (코드 변경 전에 먼저 기록) |
| `questions.md` | Codex | 설계에 없거나 모호해서 막힌 질문 |
| `progress.md` | Codex | 마일스톤별 완료 보고 (테스트 결과 포함) |
| `summary.md` | Codex | M8에서 작성: 요구사항별 구현 상태 표 |

## 진행 규칙 (요약, 상세는 `docs/02-design/05-implementation-plan.md`)

- `docs/02-design/01~05`가 계약이다. 마일스톤 M0 → M8 순서.
- 마일스톤 완료 조건: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` 통과.
- **사용자 확인 지점: M3, M6, M8** — 해당 마일스톤 완료 후 멈추고 `progress.md`에 보고.
- 화면 폭 계산은 `text` 모듈만 사용.

## 진행 현황

| 마일스톤 | 상태 |
|----------|------|
| M0 골격 | 완료 |
| M1 text | 완료 |
| M2 fs + 패널 | 완료 |
| M3 듀얼 페인 + 키맵 ⛳ | 완료 |
| M4 마크/정렬 | 완료 |
| M5 파일 작업 | 완료 |
| M6 명령 실행 + Ctrl+O ⛳ | 완료 |
| M7 마감 | 완료 |
| M8 최종 검증 ⛳ | 완료 |

## 종료 기록

- 사용자가 구현 단계를 승인하고 종료함 (2026-12-21).
- 최종 점검 결과와 요구사항별 상태: `summary.md`, 검토 기록: `review-m3.md`, `review-m6.md`, `review-m8.md`.
- 남은 일: 사용자 실환경(macOS, antigravity remote) 확인, Phase 2(FR-09~12) 기획.
