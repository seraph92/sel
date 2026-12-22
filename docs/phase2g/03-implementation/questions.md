# Phase 2g 질문·미확정 사항

## Q1. `remote-win`의 `.`·`/`가 명령줄 첫 글자와 겹침
- 설계(§3)대로 `.`=숨김 전환, `/`=찾기를 명령줄이 빌 때 동작시켰다. 그러면 빈 명령줄에서 `./run.sh`·`/bin/ls`를 바로 칠 수 없다(공백을 먼저 입력하면 앞 공백은 실행 때 무시되므로 우회 가능). 사용자가 불편하면 `[keys_when_cmdline_empty]`의 `"." = "none"`, `"/" = "none"`으로 해제하거나 설계를 바꿔 다른 구두점으로 옮기는 것이 좋다. README에 명시했다. 설계 변경 결정은 사용자 몫이다.

## Q2. `F2`·`F3`·`F4`의 실제 도달
- 설계상 Windows 후보로 두었지만 Chrome(`F3` 다음 찾기)·antigravity 터미널 포커스에서 가로채는지는 이 환경에서 알 수 없다. `--keytest --check remote-win`으로 사용자가 확인해야 하며, 막히면 `Esc 2`/`Esc 3`/`Esc 4`와 `/`가 대체한다(보기·편집은 팔레트 또는 `Esc 3`/`Esc 4`).

## Q3. `remote-mac`의 미확인 키
- 사용자가 도달을 확인한 키: `ctrl+]`, `ctrl+\`, `ctrl+x`, `ctrl+e`, `ctrl+t`, `ctrl+n`. 그 밖의 `ctrl+d/f/v/y/r/q/s/a/u/w/l/b`는 예약 표 추정을 통과했을 뿐 확인되지 않았다.

## Q4. 자동 감지
- 서버의 `sel`은 클라이언트 OS를 알 수 없다(SSH 환경 변수에 없음). antigravity 환경은 계속 `remote`로 감지되고 `remote-win`/`remote-mac`은 사용자가 고른다(README 안내).
