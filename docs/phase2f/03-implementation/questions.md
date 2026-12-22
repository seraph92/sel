# Phase 2f 질문

## Q1. 숫자 `1~3`은 이동만인가, 즉시 적용인가
설계 문구 "이동·선택"이 모호했다. 이동만 하는 쪽으로 구현했다(숫자 → `Enter`/`s`). 즉시 적용으로 바꾸려면 `profile_key`의 숫자 분기만 고치면 된다.

## Q2. `[keys] profile` vs `[general] keys`
deviations.md D1 참고(설계의 키 이름이 실제 설정 스키마와 달라 `[general] keys`로 구현).
