# sel — Phase 2g 문서 (클라이언트 OS별 remote 키 세트)

- 배경: 사용자 요청(2026-12-22) — antigravity remote를 쓸 때 클라이언트가 Windows인지 macOS인지에 따라 호스트(OS·Chrome 계열 브라우저·antigravity)가 가로채는 키가 다르다. 각각 그 단축키를 피한 키 세트를 만든다.
- 산출: 프로파일 `remote-win`, `remote-mac`(`--keys`, `SEL_KEYS`, 프로파일 변경 대화상자에서 선택), 키 도달 점검 모드 `sel --keytest --check <프로파일>`.
- 기존 `remote`는 이름·키를 바꾸지 않는다(하위 호환).
- 한계 고지: 호스트가 어떤 키를 가로채는지는 이 개발 환경(Linux)에서 검증할 수 없다. 아래 예약 키 표는 일반적인 OS·브라우저·VS Code 계열 IDE의 기본값에 대한 **설계자의 지식 기반 추정**이며, 확정은 사용자의 각 PC에서 `--keytest --check`로 한다.

**상태: 종료 (2026-12-22 사용자 승인).** `remote-win`·`remote-mac` 프로파일과 `--keytest --check`. 요구사항별 상태와 점검 수치는 `03-implementation/summary.md`, 검토 기록은 `03-implementation/review-*.md`.
