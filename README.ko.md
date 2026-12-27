# locksprout

**개발 의존성 하나를 추가했는데 잠금 파일에 항목 64개가 생겼습니다. 어디서 들어왔을까요?**

locksprout은 두 npm 잠금 파일을 비교해 변경된 각 패키지까지 이어지는 최단 의존성 경로 하나를 보여 줍니다. 로컬에서 파일만 읽고, 설치된 `node_modules`를 조회하거나 패키지 스크립트를 실행하지 않습니다.

[v0.1.0 다운로드](https://github.com/ChangkeunJ/locksprout/releases/tag/v0.1.0) · [인터랙티브 HTML 데모 다운로드](https://github.com/ChangkeunJ/locksprout/releases/download/v0.1.0/locksprout-demo.html) · [English](README.md) · [MIT](LICENSE)

```sh
locksprout --demo --format html > review.html
```

[![Vite가 esbuild를 의존성으로 가져오는 경로와 설치 위치 64개를 보여 주는 화면](docs/preview.png)](https://github.com/ChangkeunJ/locksprout/releases/download/v0.1.0/locksprout-demo.html)

[예제 앱](examples/)에 `vite@7.3.1`을 추가하자 설치 위치가 64개 늘었습니다. **53개는 선택 의존성**, **2개는 설치 스크립트 표시**가 있습니다. 다른 운영체제용 바이너리도 잠금 파일에 들어가므로 실제 기기에 설치되는 수는 더 적을 수 있습니다.

## 설치

압축을 푼 뒤 실행 파일이 있는 폴더에서 `./locksprout --demo`를 실행하세요. Windows PowerShell에서는 `.\locksprout.exe --demo`를 사용합니다. Node.js와 npm을 따로 설치할 필요가 없습니다.

| 운영체제 | x86-64 | ARM64 |
| --- | --- | --- |
| Linux | [정적 빌드](https://github.com/ChangkeunJ/locksprout/releases/download/v0.1.0/locksprout-v0.1.0-linux-x86_64.tar.gz) | [정적 빌드](https://github.com/ChangkeunJ/locksprout/releases/download/v0.1.0/locksprout-v0.1.0-linux-aarch64.tar.gz) |
| macOS 13 이상 | [Intel](https://github.com/ChangkeunJ/locksprout/releases/download/v0.1.0/locksprout-v0.1.0-macos-x86_64.tar.gz) | [Apple Silicon](https://github.com/ChangkeunJ/locksprout/releases/download/v0.1.0/locksprout-v0.1.0-macos-aarch64.tar.gz) |
| Windows 10 이상 | [ZIP](https://github.com/ChangkeunJ/locksprout/releases/download/v0.1.0/locksprout-v0.1.0-windows-x86_64.zip) | — |

[SHA-256 체크섬](https://github.com/ChangkeunJ/locksprout/releases/download/v0.1.0/SHA256SUMS) · Windows와 macOS 파일에는 배포자 인증서가 없습니다. macOS 파일은 교차 컴파일했으며 실제 Mac에서 실행하지 않았습니다.

Rust 1.89 이상과 Cargo가 있다면 소스에서도 설치할 수 있습니다.

```sh
cargo install --locked --git https://github.com/ChangkeunJ/locksprout --tag v0.1.0
```

## 사용법

```sh
# 저장소 루트에서 마지막 커밋과 작업 중인 잠금 파일 비교
git show HEAD:package-lock.json | locksprout - package-lock.json --format html > review.html

# 저장해 둔 두 잠금 파일을 변경 전, 변경 후 순서로 비교
locksprout before.json after.json --format json > changes.json

# 잠금 파일 하나에서 패키지 이름이나 설치 별칭으로 모든 복사본 찾기
locksprout package-lock.json --why esbuild
locksprout --demo --why @esbuild/linux-x64
```

브라우저에서 `review.html`을 열고 패키지를 선택하면 해당 항목까지의 경로가 나옵니다. 추가·변경·삭제, 선택 의존성, 설치 스크립트 표시로 필터링할 수 있습니다. `rollup`처럼 경로에 포함된 상위 패키지 이름으로도 검색할 수 있습니다. JSON 내보내기는 필터와 무관하게 전체 결과를 저장합니다.

## CI에서 변경 범위 제한하기

```sh
locksprout before.json after.json --max-added 20 --fail-on-scripts \
  --format markdown >> "$GITHUB_STEP_SUMMARY"
```

| 옵션 | 종료 코드 1이 되는 조건 |
| --- | --- |
| `--max-added N` | 선택 의존성을 포함해 추가된 설치 위치가 N개를 초과함 |
| `--fail-on-scripts` | 추가·변경된 위치에 새 잠금 파일 기준 `hasInstallScript` 표시가 있음 |
| `--deny NAME` | 추가·변경된 위치의 설치 별칭 또는 선언된 이름이 정확히 일치함. 반복 지정 가능 |

성공하면 **0**, 규칙 위반은 전체 보고서와 함께 **1**, 입력·실행 오류나 조회 대상 없음은 **2**입니다. 규칙은 비교 모드에서만 사용할 수 있습니다. 스크립트 표시는 실행될 명령, 실제 실행 여부, 패키지 안전성을 판단할 근거로는 충분하지 않습니다.

## 집계 기준

- npm 잠금 파일 버전 2·3의 `packages`를 사용합니다. 같은 이름이어도 설치 위치가 두 곳이면 2건입니다. 패키지가 상위 경로로 이동하면 삭제와 추가로 집계합니다. 직접 의존성 범위만 바뀌고 설치 버전은 유지되는 경우도 별도로 표시합니다.
- 이름, 버전, 소스, 무결성, 개발·선택 의존성 표시, 설치 스크립트 표시, 링크, 의존성 선언의 변경을 봅니다. 라이선스나 후원 정보만 달라진 경우는 집계하지 않습니다. 소스 URL·무결성 값·요청 버전 범위 원문은 보고서에서 생략합니다. 공유 전 이름, 버전, 경로를 확인하세요.
- 가까운 설치 위치부터 상위 경로까지 탐색하고, 루트에서 너비 우선으로 추적해 최단 경로 하나를 표시합니다. 다른 경로도 있을 수 있습니다. 추가·변경은 새 그래프, 삭제는 이전 그래프를 사용합니다.
- 같은 잠금 파일 안에서 대상을 찾을 수 있는 로컬 링크만 따라갑니다. 최상위 로컬 링크도 출발점으로 사용합니다. 연결되지 않는 항목은 빈 경로로 남깁니다. 버전 범위를 다시 풀거나 운영체제별 실제 설치를 시뮬레이션하지 않습니다.
- 버전 1 JSON의 `summary`, `direct`, `entries`, `violations`에는 집계, 직접 요구 사항 변경, 위치별 변경과 경로, 규칙 위반이 들어갑니다. Markdown에는 직접 변경 50개와 설치 위치 100개까지 표시합니다. 텍스트·JSON·HTML은 전체 결과를 제공합니다.

입력 파일 하나당 64 MiB, 루트를 제외한 패키지 레코드 10만 개가 한도입니다. 깊은 경로와 참조 수, 경로를 모두 펼쳤을 때의 크기에도 별도 한도가 있습니다.

[MIT 라이선스](LICENSE) © 2026 ChangkeunJ
