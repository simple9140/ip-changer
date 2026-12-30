<p align="center"><img src="assets/icon_preview.png" alt="IP 변경기 아이콘" width="560"></p>

# IP 변경기 (ip-changer)

Windows용 IP 설정 전환 도구입니다. 자주 쓰는 네트워크 설정(인터페이스, 고정 IP/DHCP, DNS, 임시 라우트)을 **프로필**로 저장해 두고 **더블클릭 한 번**으로 적용합니다.

- Rust + Windows 기본 컨트롤([winsafe](https://github.com/rodrigocfd/winsafe)): **exe 하나**, 설치 불필요, 약 1.2MB
- GPU가 없는 가상 머신이나 원격 데스크톱(RDP)에서도 동작합니다(OpenGL/DirectX를 쓰지 않음).
- 모니터마다 배율이 달라도 선명하게 보입니다(Per-Monitor V2). 예: 노트북 200% + 외부 모니터 100%

<img src="assets/screenshot_editor.png" alt="프로필 편집 화면" width="480">

## 기능

- **프로필**: 이름, 인터페이스, 고정 IP(IP·서브넷 마스크·게이트웨이·DNS 2개) 또는 DHCP
- **원클릭 적용**: 프로필을 더블클릭하거나 [적용]을 누르면 바로 적용(확인 창 없음)
- **임시 라우트**: 프로필마다 라우트 여러 개(대상·마스크·게이트웨이/on-link·메트릭)
  - `netsh ... store=active`로 추가해서 **재부팅하면 사라집니다**.
  - 프로필을 바꾸면 같은 인터페이스에 걸린 다른 프로필의 임시 라우트를 먼저 지웁니다. 적용한 라우트는 따로 기록해서, 프로필을 삭제하거나 라우트를 수정해도 같은 인터페이스에 다음 프로필을 적용할 때 정리됩니다.
- **인터페이스 목록**: 마지막으로 선택한 인터페이스 → 연결된 인터페이스 순으로 보여주고, 나머지(끊김·가상 어댑터)는 [모든 인터페이스 표시]를 켜야 보입니다.
- **자동 갱신**: IP·DNS·연결 상태가 바뀌면 약 2초 안에 어댑터 목록에 반영([새로고침]은 즉시 확인용)
- **입력 검증**: IPv4 형식, 서브넷 마스크, 게이트웨이가 같은 네트워크인지, 라우트 대상이 네트워크 주소인지 등

## 사용법

1. [Releases](../../releases)에서 `ip-changer.exe`를 받거나 아래 방법으로 직접 빌드합니다.
2. 원하는 폴더에 두고 실행합니다. IP를 바꾸려면 관리자 권한이 필요하므로 실행할 때 **UAC 창**이 뜹니다.
3. [추가]로 프로필을 만들고, 더블클릭으로 적용합니다.

프로필은 exe와 같은 폴더의 `profiles.toml`에 저장됩니다. 이 파일을 함께 복사하면 다른 PC에서도 같은 프로필을 쓸 수 있습니다. 파일을 읽지 못하면 처음 저장할 때 원본을 `profiles.toml.bak`으로 보관합니다.

> 서명되지 않은 exe라서 처음 실행할 때 SmartScreen 경고가 뜰 수 있습니다. **추가 정보 → 실행**을 누르세요.

### 지원 환경

- Windows 10 1703 이상, Windows 11 (x64)
- IPv4만 지원합니다.

## 빌드

필요한 것: [Rust](https://rustup.rs/)(MSVC 툴체인), Visual Studio Build Tools의 "C++를 사용한 데스크톱 개발"(Windows SDK 포함)

```powershell
cargo build --release
# 결과: target\release\ip-changer.exe
```

배포용은 `build-release.ps1`로 빌드합니다. exe에 이 PC의 사용자 폴더 경로가 남지 않게 하고, 남아 있으면 실패로 끝납니다.

- 단위 테스트: `cargo test --lib` (exe에는 관리자 매니페스트가 붙어 있어서 테스트는 라이브러리에서만 실행)
- 화면만 확인할 때(UAC 없이 실행): `$env:IPCHANGER_NO_ADMIN=1; cargo build --release --target-dir target-noadmin`
- 아이콘 다시 만들기: `python assets/draw_icon.py` (Pillow 필요)

### 버전 관리

- 버전은 `Cargo.toml`의 `version` 한 곳만 바꾸면 창 오른쪽 아래와 exe 파일 속성에 함께 반영됩니다.
- 변경 내용은 [CHANGELOG.md](CHANGELOG.md)에 적고, `v0.2.0` 같은 태그로 릴리스합니다.

### 구조

| 파일 | 내용 |
|---|---|
| `src/profile.rs` | 프로필·라우트 모델, 입력 검증, netsh 명령 생성 |
| `src/net.rs` | 어댑터 조회, 표시 순서, netsh 실행 |
| `src/main.rs` | 메인 창 |
| `src/editor.rs` | 프로필 편집 창 |
| `src/scale.rs` | 모니터별 배율(DPI) 처리 |
| `src/single.rs` | 중복 실행 방지 |
| `src/popup.rs` | 소유 창 가운데에 뜨는 알림/확인 창 |
| `app.manifest` | 공용 컨트롤 v6, Per-Monitor V2 |
| `assets/` | 아이콘, 버전 정보 리소스 |

## 라이선스

[MIT](LICENSE) © 2026 fox

exe에 들어간 외부 라이브러리의 라이선스는 [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt)에 있습니다. exe를 배포할 때 함께 올립니다.
