# 서드파티 목록과 라이선스

- 조사일: 2026-12-25 · 조사: Claude Code · 상태: **채택 예정 목록**이며 아직 저장소에 추가한 의존성은 없다.
- 버전·라이선스·날짜는 crates.io, npm, GitHub API에서 읽었다. 저장소 라이선스가 "자동 판별 안 됨"이면 비고의 내용을 직접 확인했다는 뜻이 아니라 **채택 전 원문 확인이 필요하다**는 뜻이다. 직접 원문을 읽은 항목은 [3절](#3-조건을-직접-확인한-항목)에 따로 적었다.

방식: **N** 직접 링크 · **P** 알고리즘 이식 · **E** 별도 프로세스 · **F** 파일 형식 · **R** 설계 참고만 · **O** 선택적 로컬 AI · **X** 제외 · **dev/build** 개발·빌드 때만

## 1. 허용 정책

| 분류 | 라이선스 | 처리 |
|---|---|---|
| 허용 | MIT, Apache-2.0(LLVM 예외 포함), BSD-2/3, ISC, Zlib, CC0, Unlicense, BSL-1.0, Unicode-3.0, 0BSD, BlueOak-1.0.0 | 고지문 포함 |
| 조건부 | MPL-2.0 | 수정하지 않고 사용, 출처 표시. 수정하면 해당 파일 공개 |
| 링크 금지 | GPL, AGPL, LGPL(정적), 상용 EULA | 사용자 설치 프로그램을 별도 프로세스로만 실행 |
| 제외 | 비상업, 지역 제한, 조건 불명 | 사용하지 않음 |

별도 프로세스로 실행한다고 의무가 자동으로 없어지지는 않는다. Blender 안에서 도는 우리 bpy 스크립트가 그 예다([ADR-0008](adr/0008-blender-job-adapter.md)). 이 문서는 법률 자문이 아니다.

`cargo deny check`를 1단계부터 점검 스크립트에 넣어 정책을 자동으로 확인한다. `cargo-deny`는 아직 설치하지 않아 이번 조사에서는 실행하지 않았다.

## 2. 채택 예정 의존성

### 2.1 Rust

| 크레이트 | 버전 | 라이선스 | 최근 배포 | 용도 | 방식 | 단계 |
|---|---|---|---|---|---|---|
| tauri | 2.13.1 | Apache-2.0 OR MIT | 2026-12-12 | 데스크톱 셸 | N | 1 |
| tauri-build | 2.8.1 | Apache-2.0 OR MIT | 2026-12-12 | 빌드 | N | 1 |
| tauri-plugin-dialog | 2.9.0 | Apache-2.0 OR MIT | 2026-11-30 | 파일 대화상자 | N | 1 |
| tauri-plugin-single-instance | 2.5.5 | Apache-2.0 OR MIT | 2026-10-28 | 중복 실행 방지 | N | 1 |
| tokio | 1.55.0 | MIT | 2026-12-20 | 외부 프로세스·네트워크 I/O. 1단계는 Tauri가 간접으로만 쓴다 | N | 2 |
| tokio-util | 0.7.20 | MIT | 2026-10-09 | 취소 토큰(필요할 때) | N | 2 |
| rayon | 1.12.0 | MIT OR Apache-2.0 | 2026-04-14 | CPU 병렬 | N | 1 |
| serde | 1.0.230 | MIT OR Apache-2.0 | 2026-12-08 | 직렬화 | N | 1 |
| serde_json | 1.0.157 | MIT OR Apache-2.0 | 2026-12-07 | JSON | N | 1 |
| tracing | 0.1.45 | MIT | 2026-12-14 | 로그 | N | 1 |
| tracing-subscriber | 0.3.24 | MIT | 2026-12-14 | 로그 출력 | N | 1 |
| uuid | 1.30.0 | Apache-2.0 OR MIT | 2026-12-22 | ID v7 | N | 1 |
| blake3 | 1.8.9 | CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception | 2026-12-01 | 내용 해시 | N | 1 |
| sha2 | 0.11.3 | MIT OR Apache-2.0 | 2026-11-30 | manifest 검증용 해시 | N | 1 |
| rusqlite | 0.44.0 | MIT | 2026-12-10 | SQLite(bundled) | N | 1 |
| image | 0.25.10 | MIT OR Apache-2.0 | 2026-03-10 | 디코딩·인코딩·nearest | N | 1 |
| moxcms | 0.9.3 | BSD-3-Clause OR Apache-2.0 | 2026-12-11 | ICC 변환 | N | 1 |
| ts-rs | 12.0.1 | MIT | 2026-01-31 | TypeScript 타입 생성 | N | 1 |
| tempfile | 3.27.0 | MIT OR Apache-2.0 | 2026-03-11 | 테스트 임시 폴더 | dev | 1 |
| proptest | 1.12.0 | MIT OR Apache-2.0 | 2026-10-10 | 속성 테스트 | dev | 1 |
| petgraph | 0.8.3 | MIT OR Apache-2.0 | 2025-09-30 | 그래프 검증. T2-01에서 필요 없어 넣지 않음 | N | 보류 |
| rectangle-pack | 0.4.2 | MIT/Apache-2.0 | 2021-05-03 | 사각형 배치 | N | 2 |
| oxipng | 10.2.1 | MIT | 2026-09-02 | PNG 최적화 | N | 2 |
| imageproc | 0.27.0 | MIT | 2026-06-02 | 필터·윤곽 | N | 2 |
| gif | 0.14.2 | MIT OR Apache-2.0 | 2026-04-09 | GIF 프레임 | N | 2 |
| png | 0.18.1 | MIT OR Apache-2.0 | 2026-02-14 | APNG 프레임 | N | 2 |
| aseprite-loader | 0.4.2 | MIT OR Apache-2.0 | 2026-02-19 | ASE 읽기 | N | 2 |
| psd | 0.3.5 | MIT/Apache-2.0 | 2024-01-04 | PSD 합성본·기본 레이어. T2-07에서 직접 구현해 넣지 않음 | N | 보류 |
| resvg | 0.51.0 | Apache-2.0 OR MIT | 2026-12-07 | SVG 래스터화 | N | 2 |
| zip | 9.10.1 | MIT | 2026-12-22 | ZIP 안의 파일 읽기 | N | 2 |
| encoding_rs | 0.8.35 | (Apache-2.0 OR MIT) AND BSD-3-Clause | 2024-10-24 | ZIP 안의 한국어(CP949) 이름 | N | 2 |
| winreg | 0.56.0 | MIT | - | Windows에 등록된 PATH 읽기. 빌드 도구가 이미 쓰던 것 | N | 5(먼저) |
| process-wrap | 11.0.0 | Apache-2.0 OR MIT | 2026-11-24 | 자식 프로세스 관리(Job Object) | N | 2 |
| ort | 2.0.0-rc.15 | MIT OR Apache-2.0 | 2026-10-19 | ONNX Runtime 연결 | N | 2 |
| trash | 5.4.2 | MIT | 2026-12-13 | 휴지통 이동 | N | 2 |
| gltf | 1.4.1 | MIT OR Apache-2.0 | 2024-05-10 | glTF·GLB 읽기 | N | 3A |
| tobj | 4.0.5 | MIT | 2026-08-02 | OBJ 읽기. ufbx가 OBJ도 읽어 T3A-01에서 넣지 않음 | N | 보류 |
| ufbx | 0.11.8 | MIT OR Unlicense | 2026-12-13 | FBX·OBJ 읽기 | N | 3A |
| glam | 0.34.4 | MIT OR Apache-2.0 | 2026-12-21 | 벡터 계산 | N | 3A |
| ureq | 3.6.0 | MIT OR Apache-2.0 | - | HTTPS 클라이언트. 암호화는 Windows 것을 쓴다 | N | 2 |
| keyring | 4.2.0 | MIT OR Apache-2.0 | 2026-08-29 | API 키를 Windows 자격 증명에 보관 | N | 2 |
| meshopt | 0.7.0 | MIT OR Apache-2.0 | 2026-10-17 | 메시 감소·LOD | N | 3C |
| bevy_mikktspace | 1.0.0 | Zlib AND (MIT OR Apache-2.0) | 2026-02-17 | 탄젠트 계산 | N | 3C |
| cc | 1.15.0 | MIT OR Apache-2.0 | - | xatlas C++ 빌드 | build | 3C |
| tiled | 0.16.1 | MIT | 2026-12-02 | TMX·TSX 읽기 | N | 5 |
| ttf-parser | 0.25.1 | MIT OR Apache-2.0 | 2024-11-29 | 폰트 정보 | N | 5 |
| symphonia | 0.6.1 | MPL-2.0 | 2026-08-13 | 오디오 디코딩 | N | 5 |
| hound | 3.5.1 | Apache-2.0 | 2023-09-25 | WAV 쓰기 | N | 5 |
| rubato | 5.1.1 | MIT OR Apache-2.0 | 2026-12-10 | 리샘플링 | N | 5 |
| rodio | 0.23.0 | MIT OR Apache-2.0 | 2026-10-11 | 재생 | N | 5 |
| ebur128 | 0.1.11 | MIT | 2026-10-26 | 음량 측정 | N | 5 |
| cargo-deny | 0.22.3 | MIT OR Apache-2.0 | 2026-12-03 | 의존성 정책 검사 | dev | 1 |
| notify | 9.0.1 | CC0-1.0 | 2026-12-19 | 외부 편집 파일 감시 | N | 2 |
| criterion | 0.8.2 | Apache-2.0 OR MIT | 2026-02-04 | 성능 측정 | dev | 1 |

`tauri-plugin-opener`, `jiff`, `tracing-appender`, `thiserror`, `fast_image_resize`, `texture_packer`, `asefile`, `rusqlite_migration`, `sqlx`, `tauri-specta`는 검토 후 넣지 않았다. `jiff`는 SQLite의 시각 함수로, `tracing-appender`는 파일 하나로, `thiserror`는 자체 오류 타입으로 충분하다. 나머지 이유는 [technology-stack.md](technology-stack.md)에 있다.

### 2.2 프런트엔드

| 패키지 | 버전 | 라이선스 | 최근 배포 | 용도 | 단계 |
|---|---|---|---|---|---|
| react | 19.3.1 | MIT | 2026-10-14 | UI | 1 |
| react-dom | 19.3.1 | MIT | 2026-10-14 | UI | 1 |
| @tauri-apps/api | 2.13.0 | Apache-2.0 OR MIT | 2026-11-28 | IPC | 1 |
| @tauri-apps/cli | 2.13.1 | Apache-2.0 OR MIT | 2026-12-12 | 빌드 도구 | 1 |
| NSIS (Tauri가 내려받음) | 3.13 | zlib/libpng, LZMA 압축 모듈은 CPL-1.0(설치 파일에 넣는 것은 예외로 허용) | 2026-12-25 | 설치 파일 만들기. 설치 프로그램에 실행부가 포함됨 | 1 |
| typescript | 7.1.2 | Apache-2.0 | 2026-12-17 | 타입 검사 | 1 |
| vite | 8.4.6 | MIT | 2026-12-24 | 번들러 | 1 |
| @vitejs/plugin-react | 6.4.0 | MIT | 2026-12-22 | React 변환 | 1 |
| tailwindcss | 4.3.5 | MIT | 2026-11-06 | 스타일 | 1 |
| @tailwindcss/vite | 4.3.5 | MIT | 2026-11-06 | 스타일 빌드 | 1 |
| lucide-react | 1.96.0 | ISC | 2026-12-23 | 아이콘 | 1 |
| @tanstack/react-query | 5.108.9 | MIT | 2026-12-18 | Rust 상태 조회·캐시 | 1 |
| @tanstack/react-virtual | 3.15.4 | MIT | 2026-12-18 | 대량 목록 | 1 |
| @biomejs/biome | 2.6.12 | MIT OR Apache-2.0 | 2026-12-22 | lint·format | 1 |
| vitest | 5.1.2 | MIT | 2026-11-25 | 단위 테스트 | 1 |
| three | 0.188.0 | MIT | 2026-12-21 | 3D 미리보기 | 3A |
| @types/three | 0.188.0 | MIT | 2026-12-21 | 타입 | 3A |
| @xyflow/react | 13.1.0 | MIT | 2026-12-10 | 노드 편집 | 4 |
| wavesurfer.js | 8.1.6 | BSD-3-Clause | 2026-12-23 | 파형 | 5 |

Vite가 쓰는 `lightningcss`는 MPL-2.0, `graceful-fs` 계열은 BlueOak-1.0.0이다. 둘 다 빌드 때만 쓰이고 배포본에 들어가지 않는다.

### 2.3 GitHub 저장소·외부 프로그램·참고 자료

| 저장소 | 확인한 커밋 | 최근 커밋일 | 저장소 라이선스 표시 | 용도 | 방식 | 단계 | 조건·비고 |
|---|---|---|---|---|---|---|---|
| [KohakuBlueleaf/PixelOE](https://github.com/KohakuBlueleaf/PixelOE) | `7ce444b36d` | 2026-09-28 | Apache-2.0 | 대비 보존 축소 알고리즘 | P | 2 | 이식함(T2-04). 고지는 `THIRD_PARTY_NOTICES.md` |
| [Hugo-Dz/spritefusion-pixel-snapper](https://github.com/Hugo-Dz/spritefusion-pixel-snapper) | `02f9315d73` | 2026-10-20 | MIT | 가짜 도트 격자 정렬 | P | 2 | 이식함(T2-03). 고지는 `THIRD_PARTY_NOTICES.md` |
| [jpcy/xatlas](https://github.com/jpcy/xatlas) | `f700c7790a` | 2022-07-25 | MIT | UV 전개 C++ 원본 | N | 3C | 2022년 이후 커밋 없음, 커밋 고정 |
| [microsoft/onnxruntime](https://github.com/microsoft/onnxruntime) | `560914851a` | 2026-12-25 | MIT | 추론 실행 DLL | N | 2 | CPU 빌드만 배포 |
| [danielgatis/rembg](https://github.com/danielgatis/rembg) | `18c4a9055b` | 2026-12-24 | MIT | 모델 입출력 전·후처리 참고 | R | 2 | 코드 배포 안 함 |
| [ZhengPeng7/BiRefNet](https://github.com/ZhengPeng7/BiRefNet) | `f795b9a2a2` | 2026-12-23 | MIT | 배경 제거 모델 | 모델 | 2 | 아래 모델 표 참고 |
| [DepthAnything/Depth-Anything-V2](https://github.com/DepthAnything/Depth-Anything-V2) | `a561b849eb` | 2026-03-24 | Apache-2.0 | 깊이 추정 모델 | 모델 | 3B | Small만 허용 |
| [ByteDance-Seed/Depth-Anything-3](https://github.com/ByteDance-Seed/Depth-Anything-3) | `3d835ec1a5` | 2026-07-27 | Apache-2.0 | 깊이·자세 추정 대안 | 모델 후보 | 3B | SMALL·BASE만 허용 |
| [facebookresearch/dinov2](https://github.com/facebookresearch/dinov2) | `7764ea0f91` | 2026-06-03 | Apache-2.0 | 뷰 유사도(선택) | 모델 후보 | 3B | small만 사용 |
| [blender/blender](https://github.com/blender/blender) | `5087d6fa7c` | 2026-12-24 | 자동 판별 안 됨 | 3D 편집·렌더링·베이크 | E | 3A | GPL, 사용자 설치본. 동봉하지 않음. 우리 스크립트만 GPL-3.0-or-later로 배포 |
| [FFmpeg/FFmpeg](https://github.com/FFmpeg/FFmpeg) | `efe92f0475` | 2026-12-25 | 자동 판별 안 됨 | 영상·오디오 | E | 소리는 T5-08, 영상은 T3B-05 | LGPL/GPL은 빌드에 따라 다름, 사용자 설치본 |
| [aseprite/aseprite](https://github.com/aseprite/aseprite) | `a42748c7b7` | 2026-12-23 | 표시 없음 | 픽셀 편집·CLI | E | 2 | EULA, 동봉 금지 |
| [makehumancommunity/mpfb2](https://github.com/makehumancommunity/mpfb2) | `30c159e463` | 2026-12-20 | 자동 판별 안 됨 | 신체·의상 베이스 생성 | E | 3C | 코드 GPLv3 애드온, 사용자 설치 |
| [naver/anny](https://github.com/naver/anny) | `8f35dc2df1` | 2026-10-26 | 자동 판별 안 됨 | 신체 모델 대안 | E 후보 | 3C | 코드 Apache-2.0, 데이터 CC0 |
| [facebookresearch/MHR](https://github.com/facebookresearch/MHR) | `f03a9bf60d` | 2026-12-24 | Apache-2.0 | 신체 모델 대안, glTF 출력 | E 후보 | 3C | Apache-2.0 |
| [google/GNM](https://github.com/google/GNM) | `69a73d4e70` | 2026-12-21 | Apache-2.0 | 머리·표정 모델 | E 후보 | 3C | Body는 Preview |
| [saturday06/VRM-Addon-for-Blender](https://github.com/saturday06/VRM-Addon-for-Blender) | `0058759998` | 2026-12-22 | MIT | VRM 골격 변환 | E | 3C | MIT |
| [pixiv/three-vrm](https://github.com/pixiv/three-vrm) | `d381848d37` | 2026-12-22 | MIT | VRM 미리보기(선택) | N 후보 | 3C | MIT |
| [KhronosGroup/glTF-Validator](https://github.com/KhronosGroup/glTF-Validator) | `40a561dad1` | 2026-11-24 | Apache-2.0 | glTF 규격 검사 | E | 3A | 개발·검증용 |
| [deepnight/ldtk](https://github.com/deepnight/ldtk) | `2b7b5512f2` | 2026-10-06 | MIT | 레벨 JSON 규격 | F | 5 | - |
| [mapeditor/tiled](https://github.com/mapeditor/tiled) | `16425af0e5` | 2026-12-20 | 자동 판별 안 됨 | 맵 편집 외부 실행 | E | 5 | 구성 요소별 GPL/BSD |
| [effekseer/Effekseer](https://github.com/effekseer/Effekseer) | `b5700082b4` | 2026-10-30 | MIT | 이펙트 외부 편집 | E | 5 | - |
| [audacity/audacity](https://github.com/audacity/audacity) | `f29cf3d922` | 2026-12-24 | 자동 판별 안 됨 | 오디오 외부 편집 | E | 5 | GPL |
| [Orama-Interactive/Pixelorama](https://github.com/Orama-Interactive/Pixelorama) | `99ffd153f5` | 2026-12-24 | MIT | 외부 픽셀 편집기 | E | 2 | MIT |
| [LiberatedPixelCup/Universal-LPC-Spritesheet-Character-Generator](https://github.com/LiberatedPixelCup/Universal-LPC-Spritesheet-Character-Generator) | `505d947928` | 2026-12-23 | GPL-3.0 | 파츠 구조 참고 | R | 5 | 코드 GPL-3.0, 그림별 조건 다름 |
| [craigrusselltiu/pseudo-pixel](https://github.com/craigrusselltiu/pseudo-pixel) | `f7ec3a21b9` | 2026-10-13 | MIT | 파이프라인·승인 지점 참고 | R | 3A | MIT |
| [AlvaroCortesTellez/Pixel-Art-Renderer-Pro](https://github.com/AlvaroCortesTellez/Pixel-Art-Renderer-Pro) | `902f2997a6` | 2026-03-21 | GPL-3.0 | Blender 설정 참고 | R | 3A | GPL-3.0, 코드 복사 금지 |
| [Comfy-Org/ComfyUI](https://github.com/Comfy-Org/ComfyUI) | `f9d2c10826` | 2026-12-24 | GPL-3.0 | 그래프 개념 참고 | R | 4 | GPL-3.0, 코드 복사 금지 |
| [odrick/free-tex-packer](https://github.com/odrick/free-tex-packer) | `ce72fe90c5` | 2026-11-24 | MIT | packing 개념 참고 | R | 2 | MIT |
| [VAST-AI-Research/TripoSR](https://github.com/VAST-AI-Research/TripoSR) | `107cefdc24` | 2026-06-04 | MIT | 로컬 이미지→3D | O 보류 | 3B | 단일 이미지만, CPU 미측정 |
| [VAST-AI-Research/TripoSG](https://github.com/VAST-AI-Research/TripoSG) | `a2fce33522` | 2026-12-24 | MIT | 이미지→3D | O 보류 | 3B | CUDA 필요, 부속 모델 조건 |
| [microsoft/TRELLIS.2](https://github.com/microsoft/TRELLIS.2) | `75fbf01830` | 2026-06-05 | MIT | 이미지→3D | O 보류 | 3B | Linux·NVIDIA 24GB |
| [VAST-AI-Research/UniRig](https://github.com/VAST-AI-Research/UniRig) | `6793c6640f` | 2026-06-04 | MIT | 자동 리깅 | O 보류 | 3C | CUDA 8GB |
| [colmap/colmap](https://github.com/colmap/colmap) | `62292fe746` | 2026-12-24 | 자동 판별 안 됨 | 실물 사진 재구성 | E 보류 | - | BSD |
| [alicevision/AliceVision](https://github.com/alicevision/AliceVision) | `9503d2501b` | 2026-12-24 | 자동 판별 안 됨 | 실물 사진 재구성 | E 보류 | - | MPL-2.0, CUDA 필요 |
| [isl-org/Open3D](https://github.com/isl-org/Open3D) | `d40a92d1f0` | 2026-12-13 | 자동 판별 안 됨 | 메시·점군 처리 | X | - | MIT, C++·Python 의존이 큼 |
| [cnr-isti-vclab/meshlab](https://github.com/cnr-isti-vclab/meshlab) | `71e7b0b53c` | 2026-07-24 | GPL-3.0 | 메시 처리 | X | - | GPL-3.0, Blender와 중복 |
| [hjwdzh/QuadriFlow](https://github.com/hjwdzh/QuadriFlow) | `810b7a0967` | 2019-12-07 | 자동 판별 안 됨 | 쿼드 리메시 | X | - | Blender 내장 기능 사용 |
| [wjakob/instant-meshes](https://github.com/wjakob/instant-meshes) | `7b3160864a` | 2019-11-03 | 자동 판별 안 됨 | 쿼드 리메시 | X | - | 2019년 이후 갱신 없음 |
| [Tencent-Hunyuan/Hunyuan3D-2.1](https://github.com/Tencent-Hunyuan/Hunyuan3D-2.1) | `cb8965df64` | 2026-12-22 | 자동 판별 안 됨 | 이미지→3D | X | - | 라이선스가 대한민국 제외 |
| [baegwangbin/DSINE](https://github.com/baegwangbin/DSINE) | `ef0c2afa32` | 2024-05-17 | 자동 판별 안 됨 | 노멀 추정 | X | - | 비상업 라이선스 |
| [microsoft/MoGe](https://github.com/microsoft/MoGe) | `7ff472ddec` | 2026-12-14 | 자동 판별 안 됨 | 깊이·노멀 추정 | X | - | 가중치 CC BY-NC-SA |
| [vchoutas/smplx](https://github.com/vchoutas/smplx) | `1265df7ba5` | 2023-10-12 | 자동 판별 안 됨 | 신체 모델 | X | - | 비상업 |
| [Stability-AI/stable-fast-3d](https://github.com/Stability-AI/stable-fast-3d) | `ff21fc491b` | 2025-01-22 | 자동 판별 안 됨 | 이미지→3D | X | - | Stability 자체 라이선스 |
| [deepinsight/insightface](https://github.com/deepinsight/insightface) | `c183a873e3` | 2026-12-17 | 표시 없음 | 얼굴 유사도 | X | - | 모델 조건 불명확 |
| [ImageOptim/libimagequant](https://github.com/ImageOptim/libimagequant) | `9388d26902` | 2026-06-21 | 자동 판별 안 됨 | 색 줄이기 | X | - | GPL 또는 상용 |

## 3. 조건을 직접 확인한 항목

| 항목 | 확인한 내용 | 결론 |
|---|---|---|
| Depth Anything V2 | Small은 Apache-2.0, Base·Large·Giant는 CC BY-NC 4.0 | Small만 등록 허용 |
| Depth Anything 3 | SMALL·BASE·METRIC-LARGE·MONO-LARGE는 Apache-2.0, LARGE·GIANT·NESTED는 CC BY-NC | 앞의 4종만 후보 |
| DSINE | Imperial College 비상업 라이선스 | 제외 |
| MoGe | 코드는 MIT·Apache, 가중치는 CC BY-NC-SA | 제외 |
| Hunyuan3D 2.1 | 라이선스 적용 지역에서 대한민국 제외 | 제외 |
| TripoSR | 코드·가중치 MIT | 조건은 문제없음. 성능 미측정 |
| TripoSG | 코드 MIT. 예제의 RMBG-1.4는 비상업, 선택 부품 일부도 별도 조건 | 부속 부품까지 심사 후에만 |
| TRELLIS.2 | 코드 MIT. nvdiffrast 등 부속 라이브러리와 DINOv3 인코더는 별도 조건 | 보류 |
| GNM | 코드·모델 파일 Apache-2.0. Body는 Preview | 선택 사항 |
| Anny | 코드 Apache-2.0, 데이터 CC0. smplx 위상 데이터는 비상업 | smplx 위상은 사용 금지 |
| MHR | Apache-2.0 | 후보 |
| MPFB2 | 애드온 코드 GPLv3, 기본 에셋 CC0. 추가 에셋 팩은 개별 확인 | 사용자가 설치한 애드온만 호출 |
| Universal LPC | 코드 GPL-3.0, 그림은 파일별 OGA-BY·CC BY-SA·GPL | 그림·코드 모두 가져오지 않음 |
| rembg의 bria-rmbg | 비상업 | 제외 |
| libimagequant | GPL 또는 상용 | 제외 |

## 4. 모델 가중치

저장소와 설치 파일에는 넣지 않는다. 앱에서 사용자가 건별로 승인해야 내려받는다.

| 모델 | 용도 | 크기 | 라이선스 | 단계 |
|---|---|---|---|---|
| BiRefNet lite (ONNX) | 배경 제거 기본 | 224MB, fp16 114MB | MIT | 2 |
| ISNet anime | 배경 제거, 만화풍 비교 후보 | 176MB | Apache-2.0(SkyTNT anime-segmentation) | 2 |
| Depth Anything V2 Small (ONNX) | 깊이 추정(줄이지 않은 것을 쓴다) | 99MB, int8 27MB | Apache-2.0 | 3B |
| DINOv2 small (ONNX) | 뷰 유사도, 선택 | 88MB, int8 24MB | Apache-2.0 | 3B |
| TripoSR | 로컬 3D 생성 실험, 보류 | 1.7GB | MIT | - |

학습 데이터의 권리 문제는 모델 라이선스로 해결되지 않는다. 위 모델은 분석(마스크·깊이)에만 쓰고 그림을 만들지 않으므로 위험이 비교적 낮다. 커뮤니티가 변환한 ONNX 파일은 변환자가 공식 배포자와 다를 수 있어 등록할 때 원본 라이선스와 파일 해시를 함께 기록한다.

## 5. 유료 서비스

| 서비스 | 확인한 규격 | 약관에서 확인할 것 |
|---|---|---|
| Tripo V3 API | 입력 2–4장, 1크레딧=$0.01, 결과 7일 보관 | 요금제별 상업 이용, 입력 이미지 보관·학습 사용 |
| Meshy v2 API | 입력 1–4장, Pro 이상, 결과 3일 보관 | 요금제별 소유권, 무료 요금제의 공개 조건 |
| Rodin Gen-2.5 API | 입력 최대 5장, 기본 0.5크레딧 | 위와 같음, 크레딧 단가 |

상업 이용 약관은 아직 읽지 않았다. 첫 유료 호출 전에 약관 사본을 `license_record`로 저장해야 한다(REQ-M22-04).

## 6. 테스트 파일

`tests/fixtures/`에는 코드로 만들었거나 직접 그린 파일만 넣고, `tests/fixtures/README.md`에 만든 방법을 적는다. 사용자의 실제 게임 원화는 저장소에 넣지 않는다.

## 7. 미해결 사항

| 번호 | 내용 | 시점 |
|---|---|---|
| L-1 | "자동 판별 안 됨" 저장소의 라이선스 원문 확인 | 각 항목 채택 직전 |
| L-2 | 전이 의존성 전체 라이선스 검사(`cargo deny`) | T1-01 |
| L-3 | bpy 스크립트를 GPL 호환 조건으로 배포하는 방침 확정 | GPL-3.0-or-later로 결정(2026-12-26). 남에게 배포하기 전에 전문을 함께 넣는다 |
| L-4 | Tripo·Meshy 상업 이용 약관과 데이터 처리 조건. 구독 요금제 기준으로 확인([ADR-0013](adr/0013-subscription-web-services.md)) | T3B-06 전 |
| L-5 | FFmpeg는 사용자가 고른 빌드의 LGPL/GPL 여부를 `ffmpeg -version`의 구성 문자열로 표시(설정 화면, 처리 기록) | T5-08에서 구현 |
