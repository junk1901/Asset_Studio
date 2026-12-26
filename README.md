<p align="center">
  <img src="docs/design/banner.webp" alt="ATLAS STUDIO" width="100%">
</p>

<p align="center">
  <b>그림, 3D 모델, 소리를 게임에 바로 쓸 수 있는 파일로 만들어 주는 Windows 앱</b><br>
  에셋을 잘 몰라도 순서대로 따라가면 됩니다. 모든 파일은 내 컴퓨터에만 저장합니다.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Windows-11-14171C?style=flat-square" alt="Windows 11">
  <img src="https://img.shields.io/badge/Rust-2024-14171C?style=flat-square" alt="Rust 2024">
  <img src="https://img.shields.io/badge/Tauri-2-14171C?style=flat-square" alt="Tauri 2">
  <img src="https://img.shields.io/badge/React-19-14171C?style=flat-square" alt="React 19">
</p>

## 네 단계로 끝납니다

| 1 가져오기 | 2 만들기 | 3 확인하기 | 4 내보내기 |
|---|---|---|---|
| 파일이나 폴더를 창에 끌어다 놓습니다. | 도트 그림, 시트, OGG로 바꿉니다. 원본은 그대로 둡니다. | 원본과 나란히 보고 쓸 것을 고릅니다. | 고른 것만 게임 폴더로 보냅니다. |

## 할 수 있는 일

<img src="docs/design/app-icon.webp" alt="" width="150" align="right">

- **도트 그림**: 큰 그림을 정한 크기와 색에 맞춰 도트로 바꿉니다. 바꾸기 전에 미리 봅니다.
- **스프라이트 시트**: 여러 장을 한 장으로 묶고 움직임을 재생해 봅니다. PSD, Aseprite, SVG도 읽습니다.
- **3D에서 2D로**: 3D 모델을 여러 방향과 동작으로 그려 도트 시트로 만듭니다.
- **3D 준비**: 앞, 옆, 뒤 그림을 묶어 크기를 맞추고 어긋난 곳을 찾습니다. 빙 돌려 찍은 영상에서 방향별 그림을 꺼냅니다.
- **소리**: WAV, MP3, M4A를 OGG로 바꿉니다.
- **검사**: 크기, 색, 투명도, 3D 모델의 결함을 살펴 문제가 있으면 알려 줍니다.
- **출처 기록**: 누가 만들었고 어떻게 써도 되는지 남깁니다. 파는 게임에는 확인된 것만 내보냅니다.
- **AI로 만들기**: PixelLab과 Retro Diffusion에 연결합니다. 만들기 전에 비용을 보여 주고 묻습니다.

## 함께 쓰는 프로그램

없어도 앱은 켜집니다. 설치되어 있으면 앱이 자동으로 찾습니다.

| 프로그램 | 필요한 때 |
|---|---|
| [Blender 5.2 LTS](https://www.blender.org/) | 3D 모델을 그림으로 그릴 때, FBX·OBJ를 GLB로 바꿀 때 |
| [FFmpeg](https://ffmpeg.org/) | 소리를 OGG로 바꿀 때, 영상에서 그림을 꺼낼 때 |
| [Aseprite](https://www.aseprite.org/) | 앱이 직접 읽지 못하는 ASE 파일을 펼칠 때 |

## 지금 상태

개인용으로 만들고 있으며 아직 설치 파일을 배포하지 않습니다.

| 단계 | 내용 | 상태 | 검증 결과 |
|---|---|---|---|
| 1 | 가져오기부터 내보내기까지 | 완료 | [phase1.md](docs/verification/phase1.md) |
| 2 | 대량 처리와 도트 품질 | 코드 완료. 유료 생성 서비스는 실물 확인 전 | [phase2.md](docs/verification/phase2.md) |
| 3A | 3D 모델을 2D로, 화면 전체 정리 | 완료 | [phase3.md](docs/verification/phase3.md) |
| 5 | 소리 변환 | 이 기능만 먼저 완료 | [phase5.md](docs/verification/phase5.md) |

## 문서

- [구현 계획](docs/implementation-plan.md), [기능 명세](docs/feature-specification.md), [수용 기준](docs/acceptance.md)
- [아키텍처](docs/architecture.md), [설계 결정 기록](docs/adr/README.md), [디자인 자료](docs/design/atlas-studio.md)
- [PixelLab과 Retro Diffusion을 MCP로 쓰기](docs/mcp-pixel-services.md)
- [함께 들어 있는 오픈소스](THIRD_PARTY_NOTICES.md)

## 개발

필요한 것: Rust(버전은 `rust-toolchain.toml`), Node 24, VS Build Tools 2022, `cargo install cargo-deny --locked`

```powershell
./scripts/check.ps1
```
