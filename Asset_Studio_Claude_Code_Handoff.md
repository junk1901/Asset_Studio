# Asset Studio — GitHub 조사 기반 Claude Code 개발 인수인계서

- 문서 버전: v0.2
- 조사 기준일: 2026-12-25
- 대상: Claude Code (주력 구현 담당)
- 상태: 요구사항·후보 기술·구현 방향 제안. Rust 및 Tauri 2는 확정. 개별 의존성 버전과 세부 라이선스 정책은 검증·승인 전.
- 가칭: Asset Studio

## 0. Claude Code에게 전달할 실행 지시

너는 개인용 Windows 게임 에셋 제작·변환·관리 프로그램의 주력 구현 엔지니어다. 이 문서를 요구사항과 기술 조사 출발점으로 삼아라. 기존의 잘 검증된 라이브러리와 툴을 최대한 재사용하고, 복잡한 편집기나 렌더러를 불필요하게 재구현하지 마라.

**첫 작업은 코드 대량 생성이 아니라 저장소 조사와 구현 계획 작성이다.** 기존 프로젝트가 있다면 AGENTS.md, CLAUDE.md, README, Cargo.toml, lockfile, 설계 문서를 먼저 읽고 프로젝트 구조를 파악한다. Serena MCP와 Rulesync가 이미 구성되어 있다면 기존 설정을 존중해 활용한다. 없다면 임의 설치·설정 변경 없이 사용 가능 여부를 기록한다. 아래 1~15장의 요구와 GitHub 후보를 검토하고, 실제 릴리스/라이선스/API/Windows 호환성/의존성 상태를 확인한 후 작업자에게 초기 기술 결정과 구현 계획을 제출한다. 영향이 큰 신규 의존성, 유료 API 사용, 대형 모델 다운로드, 라이선스가 강한 코드 통합, 기존 저장소 파괴적 변경은 사용자 승인 전 실행하지 않는다.

승인 후에는 작은 수직 단면부터 구현하고, 각 단계마다 테스트 및 변경 사항을 기록하여 Codex의 독립 리뷰가 가능하도록 한다. 설명이나 목업을 완성 기능으로 보고하지 않는다. 사용자가 제공한 원화 또는 권리가 확인된 테스트 에셋만 사용한다. 기존 상용 프로그램의 UI를 그대로 복제하지 않는다.

## 1. 프로젝트 목표 및 확정 요구사항

### 1.1 확정된 핵심 방향

- Rust + Tauri 2 기반 개인용 Windows 설치형 애플리케이션. Tauri 2는 사용자 확정 사항이다.
- 원화는 외부에서 생성하거나 직접 제작하여 가져온다. 원화 생성 서비스가 내부의 필수 기능이 아니다.
- 외부 스토어·다른 편집기·직접 제작·AI 생성 등의 출처와 관계없이 권리가 확인된 에셋을 등록하고, 가능한 한 일관된 방식으로 변환·검수·관리한다.
- 특정 게임, AI 서비스, 게임 엔진에 종속되지 않는다.
- GitHub의 기존 라이브러리·알고리즘·공개 포맷·자동화 인터페이스를 적극 활용한다.
- Claude Code가 구현 담당, Codex가 독립 코드·테스트 검증 담당. ChatGPT는 요구사항·아키텍처·작업 지시, Figma는 구현 전 UI 설계에 활용한다.
- 원본을 보존하며 결과물은 파생 리비전으로 관리한다.

### 1.2 적용 사례

| 프로젝트 | 제작 예시 |
|---|---|
| Star Player | 야구 선수·유니폼·투구/타격 애니메이션·현대 도시·가구·자동차·반려동물·생활 및 기록 UI |
| 무협 샌드박스 | 무인·무기·문파 건물·전투 모션·지형·이펙트 |
| 조선 인생 RPG | 한복·역사적 건축·가구·인물 초상화 |
| The Victoria | 역사적 의상·건축·교통수단·생활용품 |
| 신규 프로젝트 | 프리셋, 워크플로, 승인 에셋의 재사용 |

### 1.3 비목표

- Blender, Aseprite, Audacity, Tiled 전체를 복제하는 범용 편집기 개발.
- 모든 독점 포맷의 완전한 무손실 편집/왕복 변환 보장.
- 기본 설치에 대규모 AI 모델, GPU 런타임, 외부 도구 실행 파일을 무조건 동봉.
- 자동 리깅, 타격 동작, 픽셀 아트의 예술적 품질을 AI가 항상 보장한다는 주장.
- 웹 서비스, 계정 관리, 멀티테넌트, 클라우드 인프라, Redis/Celery/Kubernetes 등을 MVP에 포함.

'전부 호환'은 모든 파일을 보관할 수 있는 범용 등록과 지원 형태별 명확한 기능 범위를 의미한다. 실제 파일을 파싱·편집·변환할 수 없는 경우 등록 전용 또는 외부 편집기 필요로 명시한다. 조용히 데이터나 기능을 손실시키지 않는다.

## 2. 아키텍처 (Rust + Tauri 2 확정)

확정 기반: Tauri 2 + Rust Core. 프론트엔드는 React/TypeScript/Vite를 권장하며 SQLite와 로컬 파일시스템을 사용한다. egui/Slint/Iced로 GUI 프레임워크를 교체하는 검토는 필요하지 않다. 프론트엔드 세부 기술과 의존성 버전은 Phase 0에서 검증한다.

```mermaid
flowchart TD
    A[외부 파일 및 폴더] --> B[Import & Probe]
    B --> C[Original Asset Store]
    B --> D[SQLite Catalog]
    E[Desktop UI] --> F[Rust Application Service]
    F --> D
    F --> G[Workflow DAG & Job Scheduler]
    G --> H[Native Rust Processors]
    G --> I[External Tool Adapters]
    H --> J[Derived Artifact Store]
    I --> J
    C --> G
    J --> K[Validation / Review]
    K --> L[Approved Export]
    D --> K
```

- Rust가 데이터/상태/권한/스케줄링/파일 저장/확정 결과의 소유자.
- 사용자 인터페이스는 Tauri IPC를 통해 타입이 지정된 명령 사용. 프론트엔드가 임의 shell 명령이나 DB 경로를 직접 제어하지 않도록 한다.
- 외부 도구는 독립 프로세스로 연동한다. Blender Python은 Blender 내에서만 실행하며 Python 웹 백엔드를 운영하지 않는다.
- 로컬 CPU 우선. Radeon 780M/32GB RAM 개발 장비에서 동시 메모리 및 GPU 자원 사용량을 제한한다. wgpu 가속은 실측 후 선택 도입. NVIDIA CUDA 전용 작업은 기본 실행 경로에서 제외.
- 선택적 AI API는 사용자 수동 승인, 공급자 어댑터, 비용 추적을 제공한다. 자동 결제·자동 대체 공급자 호출 금지.
- Rust Cargo Workspace: 초기에 core, storage, processing, adapters, workflow, desktop 정도로 시작하고 실제 경계가 드러날 때 세분화. 과도한 crate 분리 금지.

### 2.1 후보 기본 스택

| 영역 | 후보 | 적용 방침 |
|---|---|---|
| Desktop | Tauri 2 (확정) / React / TypeScript / Vite (권장) | Tauri 2 고정, UI 세부 스택 검증 후 적용 |
| UI | shadcn/ui, React Flow | 독자적 디자인, 노드 편집은 후속 단계 |
| 데이터 | SQLite + SQLx 또는 rusqlite | 하나만 선택, 마이그레이션/트랜잭션 |
| 비동기 | Tokio | 파일/외부 프로세스/네트워크 |
| CPU 병렬 | Rayon | CPU-bound transform, 제한된 thread pool |
| 이미지 | image, imageproc, fast_image_resize | Native |
| 파이프라인 | petgraph + 자체 typed 실행 계층 | DAG 검증, 작업 상태 관리 |
| 미리보기 | Canvas 2D / Three.js | 가벼운 2D부터, 3D는 후속 |
| 시스템 | serde, tracing, uuid, blake3, notify | 수명주기와 로그 관리 |
| 보안 | keyring 또는 OS 자격증명 저장 | 키 평문 DB/로그 저장 금지 |
| GPU | wgpu | 기준 CPU 구현 정립 후 |
| 배포 | Windows NSIS/MSI | 외부 툴은 선택 설치, 경로 설정 |

### 2.2 Tauri 2 구현 지침 (필수)

- 공식 저장소: https://github.com/tauri-apps/tauri
- 공식 문서: https://v2.tauri.app/
- Tauri 1 API/설정과 혼용하지 않는다. Phase 0에서 Tauri 2 stable, Rust toolchain, Node 및 WebView2/MSVC 빌드 요구사항을 공식 문서로 검증하고 lockfile에 고정한다.
- Tauri 앱은 UI shell 및 IPC 진입점이며 도메인 로직은 독립 Rust crate에 둔다. UI는 타입화된 DTO와 Tauri commands/events 또는 필요한 채널로 작업 등록·상태·취소를 요청한다.
- 작업 진행 이벤트는 throttling하고, 대용량 원본 또는 프레임 데이터를 IPC JSON으로 반복 전송하지 않는다. 검증된 로컬 파일 미리보기 경로와 최소 권한을 사용한다.
- Tauri 2 capabilities/permissions를 최소 권한으로 구성하고, 파일 선택은 권한 범위가 제한된 dialog 연동으로 처리한다. 임의 shell/전체 파일시스템 권한을 UI에 노출하지 않는다.
- 외부 도구 실행 및 프로세스 종료는 Rust adapter가 담당한다. 앱 내 임의 명령 전달, 비밀정보 노출, 자동 다운로드를 금지한다.
- Windows 배포는 NSIS/MSI 중 적합한 방식을 검증한다. WebView2 요구사항, 한글/공백 경로, 앱 데이터 저장 경로, 외부 도구 미설치 시 동작, 제거/재설치 시 사용자 에셋 보존 정책을 수용 테스트에 포함한다.
- Tauri 2 관련 코드/의존성은 공식 안정 API를 기준으로 검증한다. 실제 Windows 테스트가 없는 경우 미검증으로 기록한다.

## 3. 핵심 GitHub 후보 및 재사용 전략

다음은 공개 GitHub README/LICENSE 등을 조사한 후보이다. 실제 소스 빌드, 최신 릴리스 적용, Windows 실측을 완료한 목록은 아니다. 구현 직전 공식 저장소의 사용할 **정확한 버전/커밋**과 LICENSE, NOTICE, 모델 가중치 조건, 전이 의존성까지 확인하고 기록한다.

구분: N=Rust/JS 라이브러리 직접 사용, P=알고리즘 이식 검토, E=외부 프로세스 연동, F=포맷 호환, R=설계 참고, O=선택적 API 연동, X=보류/제외.

### 3.1 2D 이미지, 도트 변환, 패킹

| 후보 및 원본 | 방식 | 활용 대상 / 검증사항 |
|---|---|---|
| [image](https://github.com/image-rs/image) | N | 이미지 디코딩/인코딩. 기능 플래그로 필요한 포맷만 활성화 |
| [imageproc](https://github.com/image-rs/imageproc) | N | 색상·이미지 필터, 경계 분석. sRGB/선형색 공간 처리 확인 |
| [fast_image_resize](https://github.com/Cykooz/fast_image_resize) | N | 고속 리사이즈. nearest/alpha/색공간 및 결과 일관성 테스트 |
| [PixelOE](https://github.com/KohakuBlueleaf/PixelOE) | E → P | Apache-2.0. 대비를 인식한 외곽선 확장과 디테일 보존 다운스케일. 기존 CPU/Slang 경로 확인 및 비교 후 Rust 이식 여부 결정 |
| [OxiPNG](https://github.com/oxipng/oxipng) | N | MIT. PNG 무손실 최적화 |
| [libimagequant](https://github.com/ImageOptim/libimagequant) | X | 팔레트 양자화 후보이나 GPL/상용 라이선스 조건 존재. 허용 정책 확정 전 직접 링크·동봉 금지 |
| [resvg](https://github.com/linebender/resvg) | N | MIT/Apache-2.0. SVG 래스터화, 외부 참조 격리 |
| [tiny-skia](https://github.com/linebender/tiny-skia) | N | CPU 기반 벡터/2D 렌더링, 필요할 때만 도입 |
| [asefile](https://github.com/alpine-alpaca/asefile) | F/N | ASE/ASEPRITE 바이너리 읽기. 프레임·레이어·태그 및 미지원 청크 보존 정책 확인 |
| [psd](https://github.com/chinedufn/psd) | F/N | PSD 파싱 후보. 모든 PSD 기능을 지원하지 않으므로 합성 이미지와 레이어 기능을 구분 |
| [Texture-Atlas](https://github.com/TheSpiritXIII/Texture-Atlas) | N 후보 | 사각형 bin-packing, deterministic packing과 padding 검증 |
| [Free Texture Packer](https://github.com/odrick/free-tex-packer) | R/E | MIT. packing/trim/rotation/JSON export 참고. 유지보수 제한이 있어 신규 핵심 의존성으로 채택 전 비교 |
| [rembg](https://github.com/danielgatis/rembg) | E | 배경 제거. 코드 MIT와 사용하려는 모델 라이선스는 별도 확인 |
| [ort](https://github.com/pykeio/ort) | N 후보 | ONNX Runtime Rust 연동. CPU/Windows/가중치 및 재배포 조건 확인 후 배경 제거 대안 평가 |

팔레트 방식은 MVP에서 자체 명시적 팔레트 매핑 또는 허용 라이선스 Rust 구현을 채택한다. 원본과 동일한 알파 기반 마스크를 유지하고 투명 픽셀의 RGB 처리 규칙을 정의한다.

### 3.2 스프라이트 편집·캐릭터·맵

| 후보 및 원본 | 방식 | 활용 대상 |
|---|---|---|
| [Aseprite](https://github.com/aseprite/aseprite) | E/F | 사용자 설치본에서 CLI 및 파일 교환. 소스/공식 바이너리는 EULA 적용, 자유로운 복제·동봉으로 간주 금지 |
| [Pixelorama](https://github.com/Orama-Interactive/Pixelorama) | R/E | 무료 공개 픽셀 편집기, 레이어/타일/애니메이션 참고 및 외부 편집 연결 |
| [LibreSprite](https://github.com/LibreSprite/LibreSprite) | E/R | GPL-2.0. 외부 편집기 옵션. 소스 복사/링크 금지(정책 승인 전) |
| [Universal LPC Generator](https://github.com/LiberatedPixelCup/Universal-LPC-Spritesheet-Character-Generator) | R | 모듈형 신체·의상·스프라이트 파츠 규격 참고. 그림 파일별 저작자 및 GPL/CC BY-SA 등 별도 조건 확인 |
| [Tiled](https://github.com/mapeditor/tiled) | E/F | TMX/TSX, 타일 배치, 오토타일. 전체 편집 UI 복제 금지; 구성요소 GPL/BSD 혼재 |
| [rs-tiled](https://github.com/mapeditor/rs-tiled) | N/F | MIT. TMX/TSX 파서, 저장 기능·확장 속성 보존은 별도 확인 |
| [LDtk](https://github.com/deepnight/ldtk) | F/E | MIT. JSON 레벨, 레이어, 엔티티 규격 활용 |

### 3.3 3D 모델·렌더링·애니메이션

| 후보 및 원본 | 방식 | 활용 대상 |
|---|---|---|
| [Blender](https://github.com/blender/blender) | E | 독립 CLI와 bpy 스크립트. 3D 모델 import, 카메라/조명, 애니메이션 및 PNG sequence 렌더링. 사용자가 설치한 Blender 우선 |
| [gltf](https://github.com/gltf-rs/gltf) | N/F | glTF 2.0/GLB 메타데이터·씬·메시·텍스처·애니메이션 확인. 확장 기능 및 외부 참조 경로 안전성 점검 |
| [tobj](https://github.com/Twinklebear/tobj) | N/F | OBJ 정적 메시 파싱 |
| [wgpu](https://github.com/gfx-rs/wgpu) | N 후보 | 장기 GPU 렌더링/compute. MVP 필수 아님 |
| [Blockbench](https://github.com/JannisX11/blockbench) | E/R | 로우폴리 작업 외부 편집. 소스/플러그인 라이선스 점검 |
| [pseudo-pixel](https://github.com/craigrusselltiu/pseudo-pixel) | R | 이미지→3D→리깅→애니메이션→8방향 픽셀 스프라이트. 성숙도와 GPU 요구사항 확인. 파이프라인 사례만 참고 |
| [Pixel Art Renderer Pro](https://github.com/AlvaroCortesTellez/Pixel-Art-Renderer-Pro) | R/E | Blender 스프라이트 렌더링 구현 후보. 지원 버전과 라이선스 확인 전 복사 금지 |
| [TripoSR](https://github.com/VAST-AI-Research/TripoSR) | O/E 후보 | MIT(공식 코드 및 공개 모델). NVIDIA GPU 중심 환경, 로컬 기본 설치 제외 |
| [TripoSG](https://github.com/VAST-AI-Research/TripoSG) | O/E 후보 | 이미지→3D 후보. 모델별 라이선스·VRAM 조건 재확인 |
| [TRELLIS.2](https://github.com/microsoft/TRELLIS.2) | O/E 후보 | MIT 저장소. 가중치·추가 모델 라이선스/런타임 확인. 로컬 기본 설치 제외 |
| [Hunyuan3D 2.1](https://github.com/Tencent-Hunyuan/Hunyuan3D-2.1/blob/main/LICENSE) | X | 공식 커뮤니티 라이선스가 대한민국을 적용 대상에서 제외. 별도 권한 없이는 사용 후보에서 제외 |

3D 생성은 필수가 아니며 Tripo/Meshy 등 외부에서 만든 GLB/FBX를 가져오는 것만으로 기본 기능이 동작해야 한다. Blender CLI와 glTF 표준을 중심으로 하고 독자적인 FBX 구현을 우선 개발하지 않는다.

### 3.4 작업 흐름·오디오·시스템

| 후보 및 원본 | 방식 | 활용 대상 |
|---|---|---|
| [Tauri](https://github.com/tauri-apps/tauri) | N (확정) | Tauri 2 안정 릴리스 사용. MIT/Apache-2.0 계열, Windows desktop, IPC 접근 권한 |
| [React Flow / xyflow](https://github.com/xyflow/xyflow) | N 후보 | MIT. 노드 UI. 그래프 실행은 Rust core 담당 |
| [petgraph](https://github.com/petgraph/petgraph) | N | 그래프 검증·위상 정렬. 안정 릴리스 고정; 실행기 자체 구현 |
| [ComfyUI](https://github.com/Comfy-Org/ComfyUI) | E/R | GPL-3.0. 노드·워크플로 모델 설계 참고, 선택적 별도 서비스 |
| [Symphonia](https://github.com/pdeljanov/Symphonia) | N 후보 | 오디오 디코딩. 인코딩은 별개. MPL 등 현재 버전 조건 확인 |
| [Rodio](https://github.com/RustAudio/rodio) | N | 오디오 재생 |
| [Hound](https://github.com/ruuda/hound) | N | WAV 처리 |
| [Rubato](https://github.com/HEnquist/rubato) | N | 리샘플링 |
| [FFmpeg](https://github.com/FFmpeg/FFmpeg) | E | 미디어 변환. 바이너리 빌드별 LGPL/GPL·코덱 조건 확인, 사용자 설치본 우선 |
| [Audacity](https://github.com/audacity/audacity) | E | 외부 정밀 오디오 편집 |
| [Effekseer](https://github.com/effekseer/Effekseer) | E/R | 파티클·이펙트. 런타임 및 대상 엔진 호환성은 별도 검증 |
| [Git LFS](https://github.com/git-lfs/git-lfs) | E | 선택적 버전 관리. 모든 내부 캐시를 Git에 저장하지 않음 |
| [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) | N (개발 도구) | 라이선스 및 의존성 정책 검사 |
| [Lucide](https://github.com/lucide-icons/lucide) | N | 일관된 UI 아이콘, 저작권 고지 유지 |

추가 라이브러리 후보는 Tokio/Rayon/serde/SQLx/rusqlite/tracing/uuid/blake3/notify/reqwest/zip/keyring. 공식 crates.io 링크와 리포지토리, 라이선스, 취약점, MSRV 및 Windows 빌드 확인 후 채택한다.

## 4. 라이선스와 보안 게이트

1. 공개 GitHub는 자유로운 재사용 허가와 동일하지 않다.
2. MIT/BSD/Apache-2.0 우선. 원문 저작권·LICENSE·NOTICE 등 필요한 고지 보존.
3. GPL/AGPL/MPL/상용 EULA/모델 및 데이터 라이선스는 정확한 사용·통합·배포 맥락에서 별도 심사. 외부 프로세스 사용이 모든 의무를 자동으로 없애는 것은 아니다.
4. 프로그램 의존성, 외부 실행 파일, 모델 가중치, 에셋 자체, 폰트, 테스트 fixture를 각각 검토한다.
5. `docs/third-party-inventory.md`에 URL, 버전/커밋, SPDX, 통합 방식, 배포 여부, 검증일, 담당자, 미해결 사항을 기록.
6. 라이선스 불명 파일은 'unknown/review required'로 표시한다. 사용자 권리 등록 전 상업용 export 승인을 금지할 수 있도록 설계한다.
7. 사용자 설치본의 경로만 등록하는 기본 방식. 자동 다운로드/설치/네트워크 전송에는 사전 동의가 필요하다.
8. 외부 파일·ZIP·SVG·glTF 외부 리소스는 신뢰하지 않는다. 경로 탈출, zip bomb, 심볼릭 링크/정션, UNC/원격 URI, 파일 크기/픽셀 수/엔트리 수 제한. 알 수 없는 파일 타입은 실행 금지.
9. 외부 프로세스 실행은 shell 문자열 조합 대신 고정 executable + 검증된 arguments, 전용 작업 디렉터리, 시간 제한, 취소 및 자식 프로세스 종료. 출력부터 검증 후 저장.
10. 원본 덮어쓰기 금지, 작업 디렉터리 경계 검증, export 덮어쓰기 명시 확인, 로그 비밀정보 제거.

## 5. 범용 Import 및 포맷 호환성

지원 등급: S=원본 보관, P=분석/미리보기, T=변환, E=외부 편집, W=자체 내보내기. 동일 파일 타입이라도 버전과 기능별 등급이 달라질 수 있다. 목록은 지원 목표이며 현재 구현 완료가 아니다.

| 포맷 | MVP 목표 | 후속/제약 |
|---|---|---|
| PNG/JPEG/WebP/BMP | S/P/T/W (지원 출력별) | TIFF는 codec 확인 후 |
| GIF/APNG/PNG sequence | S/P, 정적 프레임 분석 | 프레임 시간, disposal, 루프 보존 검증 후 T/W |
| SVG | S/P/T → PNG | 외부 리소스 차단, 벡터 왕복 편집 보장 안 함 |
| ASE/ASEPRITE | S/P (후속 P) | 레이어/태그/프레임 파서·CLI E |
| PSD/ORA/KRA/XCF | S | 미리보기/레이어 부분 지원, 외부 편집 |
| GLB/glTF | S, 후속 P/T | 확장 및 리소스 확인, 애니메이션 포함 |
| FBX/OBJ/BLEND/PLY/STL | S | Blender E/T 또는 OBJ parser, 포맷별 데이터 손실 보고 |
| EXR/HDR/TGA/DDS | S | 디코더/렌더러별 호환 |
| TMX/TSX/LDtk | S | 후속 P/F, 속성 및 참조 파일 보존 |
| PNG+JSON/XML atlas | S | 포맷 감지 후 P/T/W |
| WAV/OGG/MP3/FLAC/AAC | S | 후속 파형·loop·변환, 포맷별 인코더 |
| TTF/OTF/WOFF2 | S | 폰트 미리보기, 배포 조건 확인 |
| ZIP/7Z | ZIP 안전 추출 후 S | 7Z 후속, 압축 해제 제한 |
| MP4/WebM/MOV | S | 후속 FFmpeg adapter, 프레임 추출 등 |

Import 시 파일 시그니처와 확장자의 불일치를 검사. 원본 내용 해시(BLAKE3) 기반 중복 감지와 프로젝트 참조 분리를 적용한다. 복사 완료와 검증 전 카탈로그 등록 완료로 표시하지 않는다. 폴더 구조 및 동반 리소스 파일을 연결된 에셋 묶음으로 등록. 미지원 요소는 이유 표시.

## 6. 내부 표준 데이터 모델

| 엔티티 | 필수 데이터 |
|---|---|
| Project | id, 이름, 경로, preset revision, export profile |
| Asset | id, 분류, 원본 blob/묶음, display name, 출처, 권리 상태 |
| Blob | content hash, 크기, MIME/format, 안전 저장 위치 |
| AssetRevision | id, asset_id, parent, input refs, output refs, 작업 recipe, 생성 시각 |
| AssetMetadata | width/height, color space, alpha, frame count 또는 type-specific metadata |
| StylePreset | grid, pixel size, palette, camera, directions, anchor, animation naming |
| Workflow / WorkflowRevision | typed nodes/edges, parameters, schema version |
| Job / JobAttempt | 상태, progress, 입력/출력, 오류, 실행 기록, 취소 |
| ValidationResult | rule id, severity, detail, evidence, approved exceptions |
| LicenseRecord | source URL, creator, license, proof ref, terms snapshot, approval |
| ExportManifest | project/revisions, format, output path, license notices, checksums |

모델/애니메이션/텍스처/맵/오디오 등 유형별 메타데이터는 discriminated union 또는 명시적 스키마로 관리한다. 모든 ID는 stable UUID로 한다. 파일 내용과 프로젝트 메타데이터 분리. 파일 배치와 DB 트랜잭션 사이의 장애 복구를 위해 staging 및 recovery journal을 구현한다. 고아 파일 정리는 참조 검증 및 사용자 승인 후 실행.

## 7. 24개 기능 모듈 및 재사용 계획

| ID | 모듈 | 구현 방향 |
|---|---|---|
| M01 | 프로젝트/작업 공간 | 자체 |
| M02 | 범용 Import | 자체 orchestration + codec/parsers |
| M03 | 에셋 라이브러리 | SQLite + 썸네일 + 필터 |
| M04 | 아트 스타일/프리셋 | 자체 버전 관리 |
| M05 | 2D 이미지 처리 | image/imageproc/resvg |
| M06 | 픽셀 아트 변환 | CPU baseline + PixelOE 검토 |
| M07 | 3D 모델 처리 | gltf + Blender adapter |
| M08 | 텍스처/재질 | glTF/Blender, 포맷 메타데이터 |
| M09 | 리깅/애니메이션 | Blender 외부 연동 |
| M10 | 3D→2D 렌더 | Blender background batch |
| M11 | 캐릭터 조합 | 자체 layered recipe, LPC 구조 참고 |
| M12 | sprite sheet/atlas | native packing + metadata |
| M13 | tileset/map | rs-tiled/LDtk 형식 |
| M14 | UI/아이콘/폰트 | resvg 및 asset registry |
| M15 | VFX | PNG sequence 및 Effekseer 선택 연동 |
| M16 | 오디오 | Symphonia/Hound/FFmpeg |
| M17 | 워크플로 | Rust typed DAG + UI adapter |
| M18 | 도구/API 연동 | capability adapter |
| M19 | batch/job | Tokio/Rayon + durable job DB |
| M20 | 품질 검수 | 자체 validator + parser |
| M21 | 버전/변경 이력 | immutable revisions + hashes |
| M22 | 라이선스 | 자체 메타데이터 및 approval |
| M23 | 엔진 export | generic PNG/JSON 우선, Godot/Unity adapter |
| M24 | 확장/설정 | tool discovery, adapter config, schema migration |

## 8. 필수 파이프라인 템플릿

### P01 — 원화 → 2D 도트

외부 이미지 import → (선택) 배경 제거 → crop/alpha 정리 → pixel-aware resize → 팔레트 매핑 → 미리보기/수정 → validator → 승인 → PNG export.

### P02 — 외부 도트 통합

PNG/ASE/sprite sheet import → 프레임 분할과 pivot 분석 → 대상 프리셋과 비교 → 필요한 경우 변환 → 원본/결과 비교 → atlas/JSON.

### P03 — 3D → 2D

외부 GLB/FBX/BLEND → Blender adapter import → 단위·축·메시 규격 점검 → orthographic 카메라/조명/투명 배경 → 방향·프레임별 PNG → 동일 팔레트/정렬 → sprite sheet/JSON.
- 카메라 각도, 프레임 크기, 방향(4/8 등), 피벗, ground plane, 조명/샘플, 렌더러 및 버전 기록.
- 새 모델/포즈별 애니메이션이 없으면 생성된 것처럼 표시하지 않음.
- 투구·타격 같은 고유 모션은 별도 승인된 애니메이션 소스 또는 직접 제작이 필요.
- 원본 3D 모델과 출력 프레임을 연결해서 재렌더링 가능.

### P04 — 캐릭터 파츠

기본 신체 + hair/face + outfit + equipment → 방향/동작별 anchor·occlusion rule → compose → atlas. 파츠 불일치 방향/프레임/레이어 순서 오류 검사.

### P05 — 타일셋

이미지 → 지정 크기 타일 분할 → 여백/spacing/투명도 검사 → terrain/meta mapping → Tiled/LDtk 호환 JSON/포맷. 맵 에디터는 외부 툴 활용.

### P06 — 오디오

외부 권리 확인 오디오 → metadata/파형 → trim/fade/normalize/loop point → preview → WAV/OGG 등 지원 포맷 export. 원본 음악을 임의로 생성·다운로드하지 않음.

## 9. 워크플로 및 외부 어댑터 계약

노드: 명시적인 input/output asset types, parameter schema, version, resource requirements, external dependencies, deterministic flag. 타입 불일치/순환 그래프/필수 입력 누락은 실행 전에 차단.
- 노드 실행: pending → running → succeeded/failed/cancelled/skipped. 승인 필요 노드는 awaiting_review.
- 캐시 키: 입력 hashes + 정규화된 parameters + node version + tool version + 관련 preset revision. 비결정적 AI 노드는 사용자의 승인 없이 캐시 결과를 새 결과라고 표시하지 않는다.
- 실패 시 실패 노드 후속 실행 금지; 독립 노드 계속 실행 여부 정책 적용; retry에서 성공 산출물 중복 등록 금지.
- 앱 종료/재시작 시 interrupted 작업을 감지하고 복구·재실행·취소 선택 제공.
- 작업 취소, 진행률, 로그, 예상/실제 비용(유료만), 고급 작업 전 사용자 승인.
- GPU/CPU 작업 자원 상한, 제한된 워커, 임시 파일 정리.

Adapter 인터페이스는 tool detection, version probe, capabilities, validation, execute, cancel, parse output, diagnostics를 제공한다. 외부 도구가 설치되어 있지 않아도 Import/Native processing/Library는 동작해야 한다.

```text
Blender adapter   -> 정해진 script + job.json -> PNG sequence / diagnostics
Aseprite adapter  -> 사용자 설치본 + 허용된 CLI 명령 -> PNG / JSON
FFmpeg adapter    -> 사용자 설정 executable + 지정 arguments -> media
PixelOE adapter   -> 승인된 버전 + 입력/출력 경로 -> raster
AI adapter        -> API key(OS vault), 수동 실행, usage -> artifact
```

## 10. UI 계획 

정확한 UI 구현 전 사용자 승인된 와이어프레임 확보. 기존 제품의 외관을 복제하지 않고 기능만 참고.
- Dashboard/Project switcher
- Import queue & compatibility report
- Library: 검색, 태그, 원본/리비전, 출처 및 권리
- Asset inspector: metadata, preview, 원본/변환 비교
- Pixel workspace: 정수 배율 nearest-neighbor, 격자, 팔레트, 프리셋
- Model preview: orbit, direction/camera, 애니메이션
- Sprite/atlas preview: 프레임/방향/anchor, 누락 표시
- Workflow builder, job queue, logs
- Export wizard, license summary, adapter settings

초기 UI는 2D import/미리보기/변환/승인/export의 흐름에 집중한다. QHD/FHD 및 한글 Windows 경로를 검증한다. 색상만으로 상태를 전달하지 않고 실패 원인 및 재실행 선택을 표시한다.

## 11. 구현 단계와 산출물

### Phase 0 — 조사/설계 (코드 본격 구현 전)
- 기존 저장소 분석, 결정 기록(ADR), 버전/라이선스/Windows 호환성 표.
- Tauri 2 기반 Windows 실행 환경과 세부 프론트엔드 스택 검증, 프로젝트 네이밍 확정.
- Cargo Workspace, 데이터 계약, 파일 안전 정책, UI wireframe 계획.
- 에셋 테스트 샘플 및 라이선스 승인 목록 확보.
- 제출: docs/research.md, docs/architecture.md, docs/third-party-inventory.md, docs/implementation-plan.md, docs/acceptance.md.

### Phase 1 — 첫 수직 단면 (MVP)
- 프로젝트 생성/열기, PNG/JPEG/WebP 등 native 지원 포맷 import, original hash/보존, 썸네일, 목록.
- 1개 스타일 프리셋으로 nearest resize, transparent PNG, 명시적 팔레트 변환, 원본/결과 비교.
- 파생 revision, 검수/승인, PNG+manifest export.
- SQLite migration, job 실행 기록, 앱 재시작 복구, 한글 경로.
- 테스트 및 설치 가능한 Windows 개발 빌드. 실제 Windows 검증 환경이 없으면 이를 명시.

### Phase 2 — 대량 처리/픽셀 품질
- 배경 제거(선택), PixelOE 기준 비교, batch, 작업 취소/재시도, atlas, PNG sequence.
- ASE/PSD 등 부분 지원 도입, 정확한 compatibility matrix 표기.

### Phase 3 — 3D 기반 스프라이트
- Blender adapter, GLB/FBX import path, 카메라/조명 설정, 정적 4방향 렌더.
- 그 후 8방향/애니메이션/일관된 anchor, 알파, 프레임 규격.
- 선택적 Tripo/Meshy 자동 연동은 사용자 승인 이후.

### Phase 4 — 파이프라인 재사용/워크플로 UI
- typed DAG, 캐시, durable job state, preset versioning, node UI, recipe 공유/복제.
- 프로젝트 간 공유 라이브러리와 승인된 리비전 재사용.

### Phase 5 — 카테고리 확장
- 캐릭터 파츠, 타일셋/맵, UI/폰트, VFX, 오디오, Godot/Unity export.
- 실제 게임 엔진에 가져오는 smoke test. 대상 엔진 버전별 호환성 명시.

### Phase 6 — 안정화
- Windows 설치/업데이트, 접근성, 복구/백업, 성능, 의존성 감사, 문서화.
- 사용자 요구 없이 자동 업데이트/외부 전송/대형 GPU 설치 활성화 금지.

## 12. 수용 테스트(초기)

| ID | 검증 |
|---|---|
| AC-01 | 외부 PNG 및 JPEG import 원본 hash가 바뀌지 않는다 |
| AC-02 | 동일 파일 import 중복 blob 최소화, 프로젝트별 참조는 유지 |
| AC-03 | 손상·미지원 파일에서 crash 없이 이유 및 지원 수준 표시 |
| AC-04 | 크기 불일치, 과도한 픽셀 크기, 투명도 오류 검출 |
| AC-05 | nearest resize가 의도하지 않은 색상 보간을 추가하지 않는다 |
| AC-06 | 팔레트 매핑·alpha 처리가 테스트 fixture 예상 결과와 일치 |
| AC-07 | 결과 재생성 시 동일한 입력/버전/설정에서 결정론적인 native 결과 유지 |
| AC-08 | 결과물은 별도 revision, 원본을 덮어쓰지 않는다 |
| AC-09 | 승인 안 된 결과는 일반 승인 export 목록에 포함되지 않는다 |
| AC-10 | 라이선스 미확인 및 소스 누락 상태가 UI와 manifest에 드러난다 |
| AC-11 | 작업 실패/취소 후 중간 파일 정리 및 성공 기록 보존 |
| AC-12 | 재시작 시 프로젝트·리비전·작업 이력 일관성 유지 |
| AC-13 | ZIP traversal 및 압축 폭탄 제한, 출력 경로 탈출 방지 |
| AC-14 | 외부 툴 미설치 상태에서도 native pipeline 실행 |
| AC-15 | 한글/공백 경로 및 Windows 장경로/충돌 정책 검증 |
| AC-16 | export PNG와 manifest의 hash/규격/참조 일치 |
| AC-17 | 3D 후속: 방향별 렌더 count, 이미지 크기, 기준점, alpha 일치 |
| AC-18 | atlas 후속: 영역 overlap 없음, padding·trim metadata 복원 검증 |
| AC-19 | DAG 후속: cycle/type mismatch 실행 전 차단, 실패 downstream 차단 |
| AC-20 | 대량 처리: 실제 개발 PC에서 시간/메모리 peak 측정, 사용자 승인된 예산 충족 |
| AC-21 | 사용자 동의 없이 AI API 호출·파일 외부 전송·비밀 로그 출력 없음 |
| AC-22 | 설치 대상 PC에서 빌드 및 기본 수직 단면 정상 동작 |
| AC-23 | third-party attribution/NOTICE, dependency audit 결과 명시 |
| AC-24 | Codex 리뷰에서 확인 가능한 테스트 명령, 로그, 변경 근거 제공 |

성능 수치는 실제 기준 측정 전 보장하지 않는다. Phase 1에서 예: 128×128/512×512/2048×2048 이미지 각 100개, 파일 import+transform별 시간 및 메모리 peak 측정. 지원 포맷별 기록과 hardware profile을 남긴다.

## 13. Claude Code 작업 완료 보고 양식

각 task는 scope, 입력 계약, 산출물, 수용 테스트, 변경 파일, 의존성 추가, 라이선스, 실제 실행 명령, 결과 및 미검증 항목을 기록한다.
- cargo fmt --all -- --check
- cargo clippy --workspace --all-targets (선정 feature 조합)
- cargo test --workspace (선정 feature 조합)
- cargo deny check (정책 구성 후)
- UI 선택 기술에 따른 lint/typecheck/test/build
- Windows 실제 실행 및 설치 테스트(가능할 때)

실제로 실행하지 않은 명령은 통과로 쓰지 않는다. 테스트 실패나 환경 제약과 workaround는 별도로 명시한다. Git 커밋은 기존 사용자 변경을 보존하며 작은 단위로 남긴다. 기능 구현 후 Codex 리뷰를 요청하고 지적 사항을 검증한다.

## 14. 첫 Claude Code 응답 요구 형식

1. 기존 저장소 요약 및 확인한 주요 파일
2. 문서 요구사항과 기존 설계 간 충돌 여부
3. GitHub 후보별 권장 선택/보류/제외, 근거 URL, 버전/커밋, 라이선스, Windows 호환성
4. 확정된 Tauri 2 기반 구조, 프론트엔드 스택, IPC 및 Windows 배포 검증 계획
5. Phase 1 범위와 구현 순서, 디렉터리 구조
6. 데이터 모델과 import-to-export 수직 단면
7. 시험 계획 및 위험·미확인 사항
8. 사용자 결정이 필요한 사항(최소 목록)

이 응답과 사용자 승인 후 구현을 시작한다. 첫 응답부터 24개 모듈을 동시에 구현하지 않는다.

## 15. 조사 근거 및 재검증 링크

아래 자료는 공개 웹 검색을 통해 확인한 주요 공식 근거이며, 최신 커밋 및 실제 설치 검증은 Claude Code가 Phase 0에서 수행해야 한다.

- Tauri 2 공식 문서: https://v2.tauri.app/
- Tauri 라이선스: https://github.com/tauri-apps/tauri/blob/dev/LICENSE.spdx
- PixelOE 코드 및 라이선스: https://github.com/KohakuBlueleaf/PixelOE
- PixelOE 처리 방식/Slang: https://github.com/KohakuBlueleaf/PixelOE/blob/main/README.md
- OxiPNG MIT: https://github.com/oxipng/oxipng/blob/master/LICENSE
- libimagequant GPL/상용 조건: https://github.com/ImageOptim/libimagequant
- resvg: https://github.com/linebender/resvg
- Aseprite EULA 및 구성요소: https://github.com/aseprite/aseprite
- LibreSprite GPL: https://github.com/LibreSprite/LibreSprite
- Pixelorama: https://github.com/Orama-Interactive/Pixelorama
- Tiled 구성요소별 라이선스: https://github.com/mapeditor/tiled/blob/master/COPYING
- rs-tiled Cargo 메타데이터: https://github.com/mapeditor/rs-tiled/blob/main/Cargo.toml
- LDtk: https://github.com/deepnight/ldtk
- Blender background Python: https://github.com/blender/blender/blob/main/doc/python_api/rst/info_advanced_blender_as_bpy.rst
- glTF parser: https://github.com/gltf-rs/gltf
- TripoSR: https://github.com/VAST-AI-Research/TripoSR
- TRELLIS.2: https://github.com/microsoft/TRELLIS.2
- Hunyuan3D 2.1 지역 제한: https://github.com/Tencent-Hunyuan/Hunyuan3D-2.1/blob/main/LICENSE
- ComfyUI GPL: https://github.com/Comfy-Org/ComfyUI/blob/master/LICENSE
- React Flow: https://github.com/xyflow/xyflow/tree/main/packages/react
- petgraph: https://github.com/petgraph/petgraph
- Symphonia 디코더: https://github.com/pdeljanov/Symphonia
- PSD 지원 범위: https://github.com/chinedufn/psd
- Free Texture Packer 유지보수 안내: https://github.com/odrick/free-tex-packer
- rembg: https://github.com/danielgatis/rembg
- ONNX Runtime Rust: https://github.com/pykeio/ort

**결론:** 자체 개발의 중심은 개별 편집기 복제가 아니라 asset registry, immutable revisions, typed workflow, tool adapters, validation, export이다. Rust의 장점을 대량 처리와 로컬 안정성에 활용하고, 기존 도구의 전문 기능은 가능한 범위에서 안전하게 통합한다.
