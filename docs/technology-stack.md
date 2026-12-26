# 기술 스택

- 기준일: 2026-12-25 · 상태: 승인됨(2026-12-25)
- 버전별 라이선스는 [third-party-inventory.md](third-party-inventory.md)에 있다.
- "검증"은 개발 PC에서 실제로 빌드하거나 실행한 결과다. 실행하지 않은 항목은 미검증으로 적었다.

## 1. 최종 추천

| 영역 | 선택 | 검증 |
|---|---|---|
| 데스크톱 | Tauri 2.13.1 (`=2` 계열 고정, 3.0 알파 제외) | 최소 앱 빌드·실행 성공, WebView2 159.0.4402.78 인식 |
| 언어 | Rust 1.100.1 고정, edition 2024 | 빌드에 사용 |
| 화면 | React 19.3.1, TypeScript 7.1.2, Vite 8.4.6, Tailwind 4.3.5 | 설치·타입 검사·빌드 성공 |
| UI 부품 | 브라우저 기본 요소, Lucide, TanStack Query·Virtual | 빌드 성공 |
| lint | Biome 2.6.12 | 설치 확인 |
| DB | rusqlite 0.44.0(SQLite 3.55.0 내장), WAL | 1만 행 삽입·검색 측정 |
| 비동기·병렬 | Tokio 1.55, Rayon 1.12 | 빌드 성공 |
| 이미지 | image 0.25.10, moxcms 0.9.3 | nearest·알파·한도 동작 확인 |
| 해시 | BLAKE3 1.8.9, SHA-256(manifest) | 256MiB 79.6ms(단일 스레드) |
| 타입 공유 | ts-rs 12.0.1 | 빌드 성공 |
| 그래프 | 자체 정렬·실행기. 노드가 수천 개가 되면 petgraph 0.8.3 | T2-01에서 구현. petgraph는 0단계에 빌드 성공 |
| 추론 | ONNX Runtime 1.32 + ort 2.0.0-rc.15 | 컴파일만 확인. 추론 미검증 |
| 3D 읽기 | gltf 1.4.1, ufbx 0.11.8(FBX·OBJ) | T3A-01에서 구현 |
| 메시 | meshopt 0.7.0, xatlas C++ 원본 | 구 모델로 동작 확인 |
| 3D 편집·렌더 | Blender 5.2 LTS, 사용자 설치 | 5.2.6으로 T3A-03에서 구현 |
| 영상·소리 | FFmpeg, 사용자 설치 | 9.1로 소리 변환(T5-08)과 영상에서 그림 꺼내기(T3B-05) 확인 |
| 3D 화면 | three.js 0.188 | T3A-07에서 구현 |
| 설치본 | NSIS, 사용자 단위 | 미검증 |

## 2. 고른 이유

### 2.1 데이터베이스: rusqlite

| 기준 | rusqlite | sqlx |
|---|---|---|
| 우리 구조와의 적합성 | 쓰기 스레드 1개에 동기 API가 단순함 | 비동기 풀은 SQLite에서 이점이 작음 |
| 빌드 | SQL 검사용 DB가 필요 없음 | 컴파일 때 DB 또는 캐시 파일 필요 |
| SQLite 기능 | backup, FTS, 트리거 직접 사용 | 일부 우회 필요 |

- `rusqlite_migration 2.9.0`은 `rusqlite 0.44.0`과 `libsqlite3-sys` 버전이 충돌해 함께 쓸 수 없었다. SQL 파일을 넣고 `PRAGMA user_version`으로 순서를 관리하면 수십 줄로 충분하다.
- FTS5 trigram은 3글자 이상만 찾는다. '한복' 검색 결과가 0건이었고 `LIKE`는 1만 건을 찾았다. 그래서 `LIKE`를 쓴다. 10만 건에서 느려지면 2글자 색인을 추가한다.

### 2.2 이미지: image 크레이트만 사용

nearest 결과가 `fast_image_resize`와 완전히 같았고 정수·비정수 배율 모두 새로운 색이 생기지 않았다. 도트 변환의 병목은 디코딩과 인코딩이므로 SIMD 확대·축소 라이브러리를 더할 이유가 없다.

| 크기 | PNG 인코딩 | PNG 디코딩 |
|---|---|---|
| 128² | 5.4ms | 2.3ms |
| 512² | 8.8ms | 6.8ms |
| 2048² | 56.9ms | 87.2ms |

1회 측정값이므로 성능 보장이 아니라 규모를 가늠하는 자료다.

### 2.3 화면: React + TypeScript 7 + Biome

- 노드 편집(React Flow)과 3D(three.js)를 같은 생태계에서 쓸 수 있다.
- `typescript-eslint 8.77`은 TypeScript 6.1 미만만 지원해 TypeScript 7과 충돌한다. Biome은 충돌이 없고 lint와 format을 함께 처리한다.
- 전역 상태 라이브러리와 라우터는 넣지 않는다. 데이터의 기준은 Rust이고 화면 수가 적어 TanStack Query와 React 상태로 충분하다.
- shadcn/ui와 Radix는 쓰지 않는다. 이유는 [ADR-0002](adr/0002-frontend-stack.md)에 있다.

### 2.4 타입 공유: ts-rs

`tauri-specta 2`는 아직 rc다. ts-rs는 안정 버전이고 DTO 타입만 만들면 되는 우리 용도에 충분하다. 명령 이름과 인자를 묶는 얇은 함수는 직접 쓴다(명령 약 20개).

### 2.5 추론: ONNX Runtime CPU 우선

- Python·PyTorch 없이 배경 제거와 깊이 추정을 실행할 수 있는 가장 작은 구성이다.
- `ort`는 rc 버전이라 정확한 버전으로 고정하고 `adapters::onnx` 한 곳에서만 쓴다.
- GPU는 실험 기능으로 둔다. DirectML은 유지보수 단계이고, Microsoft는 Windows 11 24H2 이상에서 Windows ML을 권장한다. Radeon 780M에서 CPU·DirectML·WebGPU·Windows ML을 비교한 뒤 2배 이상 빠를 때만 켠다.

### 2.6 메시: meshopt와 xatlas 원본

- `xatlas-rs-v2 0.1.4`는 빌드에 libclang이 필요해 이 PC에서 **빌드에 실패했다**. 같은 C++ 원본을 `cc`와 약 20줄의 연결 코드로 직접 빌드하니 성공했다. 이 방식을 쓴다.
- 26만 삼각형 구로 확인한 결과는 다음과 같다(최적화 개발 빌드, 1회).

| 작업 | 결과 | 시간 |
|---|---|---|
| 간선 검사 | 정상 모델 0건, 심어 둔 구멍·뒤집힌 면·추가 면을 모두 검출 | 69ms |
| 25%로 감소 | 65,280면, 새 결함 없음 | 107ms |
| 5%로 감소 | 13,056면, **비다양체 간선 2개 발생** | 121ms |
| 2%로 감소 | 5,222면, 새 결함 없음 | 108ms |
| 13,056면 UV 전개 | 조각 43개, 사용률 61.8%, **겹친 텍셀 74개** | 2.16초 |

감소와 UV 전개는 결과를 다시 검사해야 한다는 뜻이다. 이 재검사를 요구사항(REQ-M07-04, REQ-M08-03)에 넣었다.

### 2.7 Python을 쓰지 않는 이유

PixelOE의 기존 알고리즘은 작아서 Rust로 옮길 수 있고, rembg와 Depth Anything은 ONNX로 실행할 수 있다. Python 환경을 배포하면 용량과 오류 원인이 크게 늘어난다. Python은 Blender 안에서만 돈다.

## 3. 검토했지만 넣지 않은 것

| 후보 | 이유 |
|---|---|
| sqlx, rusqlite_migration, refinery | 2.1절 |
| fast_image_resize | nearest 결과가 같음 |
| tauri-specta | rc |
| asefile | 2024년 이후 배포 없음, aseprite-loader가 더 최신 |
| texture_packer, Texture-Atlas | rectangle-pack이 작고 결정적이며 의존성이 없음 |
| wgpu, bevy | 자체 렌더러를 만들지 않음 |
| candle, burn, tract | ONNX Runtime이 ONNX의 기준 구현이라 모델 호환 위험이 가장 작음 |
| ffmpeg-sidecar, ffmpeg-next | 공통 프로세스 실행기로 충분하고, 후자는 FFmpeg 링크가 필요 |
| Open3D, MeshLab | 큰 C++·Python 의존 또는 GPL, Blender와 중복 |
| MSI | NSIS로 충분. 필요하면 추가 |

## 4. 개발 환경

| 항목 | 현재 상태 |
|---|---|
| Windows 11 Pro 26300, 긴 경로 사용 설정됨 | 확인 |
| Ryzen 7 PRO 8840U, Radeon 780M, RAM 30.7GB 표시, 여유 공간 약 465GB | 확인 |
| VS Build Tools 2022 17.14, Windows SDK | 확인 |
| Node 24.19.0, npm 11.17.0 | 확인. npm과 `package-lock.json` 사용 |
| Serena MCP | 연결됨. 빈 저장소라 분석할 코드가 없음 |
| Rulesync 50.0.0 | 전역 설치됨, 프로젝트 설정 없음. 새로 만들지 않음 |
| FFmpeg 9.1 essentials(gyan.dev, GPLv3) | 사용자 승인으로 winget 설치(2026-12-26) |
| Blender | 5.2.6 LTS. 2026-12-26에 blender.org에서 설치 |
| cargo-deny, tauri-cli, Aseprite | 미설치. 설치는 승인 후 |

버전은 `rust-toolchain.toml`, `Cargo.lock`, `package-lock.json`으로 고정한다.
