# sel — Phase 2f 문서 (화면에서 키 프로파일 변경)

- 배경: 사용자 요청(2026-12-22) — antigravity remote에서 `Ctrl+K` 등 일부 키가 호스트 앱에 가로채이므로, 프로파일(classic/mac/remote)을 실행 중에 화면에서 바꾸고 싶다.
- 범위: 액션 `SwitchProfile`(팔레트 `키 프로파일 변경`) → 선택 대화상자 → 즉시 적용, 선택적으로 설정 파일에 저장.
- 계약: 기존 테스트 무수정(예외: `Action::ALL` 길이 단언 41→42와, 새 라벨이 포함돼 결과가 달라지는 팔레트 검색 단언은 deviations 에 정확히 기록하고 해당 단언만 갱신), 새 의존성·새 `unsafe` 금지, 문자열 폭은 `src/text`만.

**상태: 종료 (2026-12-22 사용자 승인).** 실행 중 키 프로파일 변경. 요구사항별 상태와 점검 수치는 `03-implementation/summary.md`, 검토 기록은 `03-implementation/review-*.md`.
