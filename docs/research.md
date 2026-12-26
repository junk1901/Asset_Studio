# 기술 조사 보고서

- 조사일: 2026-12-25 · 조사: Claude Code
- 방법: 주요 후보의 소스를 받아 핵심 코드를 읽고, 공식 API 문서와 라이선스 원문을 확인하고, 일부는 개발 PC에서 빌드했다. **모델 다운로드와 유료 호출은 하지 않았다.**
- 표기: **[소스]** 코드를 읽음 · **[빌드]** 이 PC에서 빌드 또는 실행 · **[문서]** 공식 문서만 확인 · **[미검증]** 확인하지 못함
- 버전·커밋·라이선스 표: [third-party-inventory.md](third-party-inventory.md)

## 1. 저장소와 요구사항 현황

- 작업 저장소 `junk1901/Asset_Studio`는 비어 있었고 로컬 폴더에도 파일이 없었다. 보존할 기존 코드나 설계는 없다.
- 핸드오프 문서는 저장소가 아니라 다운로드 폴더에 있어 저장소 루트로 복사했다.
- Serena MCP는 연결되어 있지만 분석할 코드가 없다. Rulesync는 전역 설치만 되어 있고 프로젝트 설정이 없어 그대로 두었다.

### 핸드오프에서 조정한 부분

| 핸드오프 내용 | 조정 | 이유 |
|---|---|---|
| fast_image_resize 후보 | 제외 | nearest 결과가 image와 같음 [빌드] |
| PixelOE 외부 실행 후 이식 | 바로 이식 | 알고리즘이 작고 torch 의존이 큼 [소스] |
| asefile | aseprite-loader로 교체 | asefile은 2024년 이후 배포 없음 |
| Texture-Atlas | rectangle-pack으로 교체 | crates.io 배포가 없고 사용자가 거의 없음 |
| libimagequant 보류 | 제외 확정 | GPL/상용 |
| 3단계 하나 | 3A·3B·3C로 분리 | 추가 요청 범위 반영 |
| FTS 검색(암묵적 기대) | `LIKE` | 2글자 한글 검색 실패 [빌드] |

충돌하는 요구사항은 없었다. Rust와 Tauri 2는 그대로다.

## 2. 핵심 결론

1. **2D 처리는 Rust만으로 충분하다.** Python 런타임이 필요 없다.
2. **3D→2D는 Blender로 바로 만들 수 있다.** 유료 서비스나 CUDA가 필요 없다.
3. **로컬 3D 생성은 기본 기능이 될 수 없다.** 현재 공개 모델은 대부분 NVIDIA GPU가 필요하다.
4. **3D 생성 서비스는 뷰 4~5장까지만 받고 깊이·노멀 맵은 받지 않는다.** 24프레임을 넣는 방식은 LLM에만 가능하다.
5. 게시글에서 가장 쓸 만한 생각은 깊이맵이 아니라 **부위별 분리, 클레이 형태 참조, 텍스처를 마지막에 하는 순서**다.
6. 베이스 메시는 GNM보다 **MPFB2가 먼저**다. GNM Body는 미리보기이고 옷과 머리카락이 없다.

## 3. 게시글 검증

대상: [dcinside ai_utilize 274001](https://gall.dcinside.com/mgallery/board/view/?id=ai_utilize&no=274001). 정량 자료나 조건을 맞춘 비교는 없었다.

| 주장 | 판정 | 근거 |
|---|---|---|
| 회색 클레이 렌더가 형태 참조로 가장 좋다 | **그럴듯함, 비교 필요** | 무늬와 조명의 혼동이 줄어든다. 대신 재질 경계 정보도 사라진다. 벤치마크 방식 3에서 확인 |
| 이미지 AI로 깊이·노멀 맵을 만들어 정확도를 높인다 | **기하 정보로는 근거 없음** | 이미지 모델은 카메라와 거리를 계산하지 않는다. 사람이나 LLM의 시각 참고 이상으로 쓰지 않는다 |
| 턴테이블 영상에서 24장을 뽑아 쓴다 | **조건부** | 추출은 쉽다. 하지만 프레임 사이 형태가 바뀔 수 있고 3D 서비스는 4~5장만 받는다 |
| 베이스 메시, 깊이, 노멀을 LLM이나 Tripo에 넣는다 | **절반만 맞음** | LLM은 여러 장을 볼 수 있다. Tripo에는 해당 입력 항목이 없다 [문서] |
| GNM Body를 쓰면 표정과 리그가 자동으로 해결된다 | **과장** | 메시에 표정 계수와 관절은 있다. 옷·머리카락, 게임용 리그 출력, 위상 변경 뒤 재연결은 따로 해야 한다 [소스] |
| 텍스처는 UV 이후 마지막에 한다 | **맞음** | 일반적인 제작 순서이고 단계 분리 요구와도 같다 |
| 100% 똑같이 나온다 | **근거 없음** | 측정값이나 정답 비교가 없다 |

글쓴이는 댓글에서 대상이 "Blender 모델링 코드를 쓰는 멀티모달 LLM"이라고 설명했다. 3D 생성 서비스와는 다른 소비자이므로 두 경로를 구분해서 설계하고 평가한다.

설계에 반영한 것: 부위별 레퍼런스 세트, 클레이와 컬러 뷰의 분리, 형태와 텍스처 단계 분리, 베이스 메시 라이브러리.
반영하지 않은 것: 깊이·노멀 맵을 정확한 정보로 취급하는 것, 24장 입력 전제.

## 4. 2D·픽셀

### PixelOE [소스]
- 기존(legacy) 경로는 비어 있지 않은 코드 약 360줄이다. LAB 밝기에서 patch별 중앙값·최대·최소를 구해 가중치를 만들고, 팽창과 침식 결과를 섞은 뒤, 대비를 살리는 규칙으로 축소한다.
- 3채널만 다루고 **알파를 무시한다.** 그대로 쓰면 스프라이트 경계가 망가진다.
- torch, OpenCV, kornia 등을 요구한다. 데스크톱 앱에 묶기에는 크다.
- 결론: 알고리즘을 Rust로 옮기고 알파 처리를 추가한다. Apache-2.0 고지와 변경 사실을 남긴다.

### spritefusion-pixel-snapper [소스] — 새로 찾음
- 순수 Rust, MIT, 라이브러리 파일 하나(약 1,460줄)다. AI가 만든 가짜 도트의 격자를 찾는다.
- 행·열 경사 합 → 봉우리 간격의 중앙값 → 셀 크기 → 절단선 → 다수결 재표본. 색 묶기는 시드가 고정되어 결정적이다.
- 의존하는 image 버전이 오래되어(0.24) 필요한 함수만 옮긴다.
- 우리 요구(REQ-M06-03)에 정확히 맞는 가장 큰 수확이다.

### 축소 방법 비교 (2026-12-26)

사용자가 준 캐릭터 그림을 같은 26색으로 줄여 눈으로 비교했다. 네 방법은 논문이나 공개 코드를 보고 간단히 다시 만든 것이라 원래 프로그램의 결과와 다를 수 있다.

| 방법 | 확인 내용 | 결론 |
|---|---|---|
| 앱의 `mode` | 전신에서 가장 깨끗하다. 얼굴 64칸에서는 다문 입이 사라진다 | 전신용 |
| [Pixelated Image Abstraction](https://gfx.cs.princeton.edu/pubs/Gerstner_2012_PIA/Gerstner_2012_PIA_small.pdf) | 얼굴에서 입과 윤곽이 가장 잘 남는다. 전신 64칸은 탁하다 | 얼굴용으로 채택(T2-20) |
| [Pixel Art Fixer](https://github.com/Retro-Diffusion/pixel-art-fixer)의 재구성 단계 | MIT. `mode`와 비슷하고 점이 조금 더 남는다 | 사용 안 함 |
| [K-Centroid](https://github.com/Astropulse/K-Centroid-Aseprite) | MIT. 전신 64칸에서 한쪽 눈이 뭉개진다 | 사용 안 함 |
| [Content-Adaptive Downscaling](https://johanneskopf.de/publications/downscaling/paper/downscaling.pdf) | 윤곽선이 점으로 흩어진다 | 사용 안 함 |
| [PAPify](https://arxiv.org/html/2611.40102) [문서] | AI가 다시 그린다. 저자의 시험에서 계산 방식을 모두 앞섰지만 AI가 심사했다. 그림 변환 코드는 아직 없다 | 지켜봄 |
| [SD-πXL](https://github.com/AlexandreBinninger/SD-piXL) [문서] | MIT. 한 장에 몇 시간, 그래픽 메모리 24GB 권장 | 사용 안 함 |
| [Make Your Own Sprites](https://github.com/WuZongWei6/Pixelization) [문서] | 상업적 사용 금지, CUDA 필요 | 제외 |
| [PixelLab 그림 변환](https://www.pixellab.ai/pixellab-api) [문서] | 64칸 약 $0.006, 128칸 약 $0.007. 시험하지 않았다 | 필요하면 연결 |

### 나머지

| 후보 | 확인 내용 | 결론 |
|---|---|---|
| image [빌드] | nearest가 새 색을 만들지 않음, 알파 0의 RGB 보존, 한도 기능 | 채택 |
| aseprite-loader [소스][빌드] | 레이어·태그·슬라이스·프레임 합성. 일부 blend에서 panic | 채택, panic 격리 |
| psd [소스][빌드] | 여러 blend가 `unimplemented!`, 조정 레이어 없음 | 합성본과 기본 레이어만 |
| rectangle-pack [빌드] | 의존성 없음, 결정적 | 채택 |
| free-tex-packer | 유지보수 제한 안내 | 개념 참고 |
| resvg, oxipng [빌드] | 활발히 유지보수 | 채택 |
| rembg [소스] | 모델별 전·후처리가 짧고 명확 | 코드 대신 절차를 Rust로 구현 |
| BiRefNet lite [문서] | MIT, ONNX 224MB(fp16 114MB) | 기본 배경 제거 모델 |
| Universal LPC [소스] | JSON으로 레이어·방향·동작을 정의. 코드는 GPL, 그림은 개별 조건 | 구조만 참고 |

## 5. 맵·오디오·워크플로

| 후보 | 확인 내용 | 결론 |
|---|---|---|
| rs-tiled [소스][빌드] | TMX·TSX 읽기 전용 | 읽기에 사용, 쓰기는 최소 구현 |
| LDtk [소스] | JSON 스키마 공개, 1.5.3 | 직접 읽기 |
| symphonia, hound, rubato, rodio [빌드] | 오디오 읽기·쓰기·변환·재생 | 5단계에 채택 |
| ComfyUI [소스] | 위상 정렬 실행 목록, 입력 서명 기반 캐시 | 개념만 참고. GPL 코드는 사용 안 함 |
| petgraph [빌드] | 순환 검사와 정렬 | 보류. T2-01은 짧은 코드로 충분했다 |
| pseudo-pixel [소스] | 형태·색·동작 3단계 승인, 최빈색 축소, 프레임 간 유지 규칙 | 승인 지점과 축소 규칙 참고(MIT) |
| Pixel-Art-Renderer-Pro [소스] | 직교 카메라, 표본 1, 매우 작은 필터 | 설정값 개념만 참고. GPL 코드는 사용 안 함 |

## 6. 3D 생성

### 6.1 서비스 [문서]

입력 규격과 단가 표는 [multi-view-pipeline.md 4절](multi-view-pipeline.md#4-공급자-입력-규격)에 있다.

| 서비스 | 요점 |
|---|---|
| Tripo V3 | 이름이 붙은 4방향, 최소 2장. 저폴리·쿼드용 P2 모델. 리깅은 vrm·mixamo·unity·unreal 이름 지원. 1크레딧 = $0.01 |
| Meshy v2 | 1–4장. v1은 2027-03-15 종료. 결과 3일 보관. 시간 초과 후 다시 보내면 새 유료 작업이 생김 |
| Rodin Gen-2.5 | 최대 5장, 방향 라벨 10종 + 알 수 없음, bbox 조건, T·A 자세 옵션. 접수 실패도 HTTP 201로 올 수 있어 `error` 필드를 확인해야 함 |

세 서비스 모두 깊이맵이나 노멀맵 입력 항목이 없다. 노멀맵은 출력으로만 나온다.

첫 연결 대상은 **Tripo**다. 방향 이름이 명확하고, 달러 단가가 공개되어 있으며, 저폴리 모델과 리깅까지 한 API에 있다. 결과 품질은 비교하지 않았다.

### 6.2 로컬 모델 [소스][문서]

| 모델 | 입력 | 요구 사양 | 라이선스 | 결론 |
|---|---|---|---|---|
| TripoSR | 1장 | GPU 메모리 약 6GB, CPU 경로 있음(속도 미측정) | MIT | 필요하면 실험 |
| TripoSG | 1장 | CUDA 8GB 이상 | MIT + 부속 조건 | 보류 |
| TRELLIS.2 | 1장 | Linux, NVIDIA 24GB 이상 | MIT + 부속 조건 | 보류 |
| Hunyuan3D 2.1 | 이미지 | NVIDIA | **대한민국 제외** | 사용 안 함 |
| Stable Fast 3D, SPAR3D | 1장 | GPU | Stability 자체 조건 | 제외 |
| InstantMesh | 1장 | GPU | Apache-2.0, 2025년 1월 이후 갱신 없음 | 제외 |

개발 PC의 780M에서 쓸 만한 로컬 생성 경로는 확인되지 않았다.

## 7. 깊이·노멀 추정

| 후보 | 라이선스 | 결론 |
|---|---|---|
| Depth Anything V2 Small | Apache-2.0 | **기본.** ONNX 99MB, int8 27MB |
| Depth Anything V2 Base 이상 | CC BY-NC 4.0 | 제외 |
| Depth Anything 3 SMALL·BASE | Apache-2.0 | 여러 뷰와 카메라 자세까지 다룸. ONNX 파일이 나와 교체 후보 |
| DSINE | 비상업 | 제외 |
| MoGe | 가중치 비상업 | 제외 |
| StableNormal, Lotus, Marigold | 사용 가능 | 3.5GB 이상, CPU 우선 원칙에 맞지 않아 보류 |

상세 규칙은 [geometry-map-pipeline.md](geometry-map-pipeline.md)에 있다.

## 8. 사진 측량

COLMAP(BSD)과 AliceVision(MPL-2.0)은 질감이 있는 실물을 여러 위치에서 찍은 사진용이다. COLMAP은 CUDA가 없으면 밀집 재구성을 쓸 수 없고 AliceVision의 Windows 빌드도 CUDA를 요구한다 [문서]. 클레이 그림과 AI 턴테이블에는 맞지 않아 제외했다.

## 9. 신체 베이스 모델

비교표는 [base-mesh-system.md](base-mesh-system.md#2-신체-모델-비교)에 있다. 요청에 없던 Anny, MHR, MPFB2를 추가로 찾았다.

GNM 소스에서 확인한 점은 다음과 같다. 계산은 `기준 형태 + 체형 계수 + 표정 계수 → 관절 위치 → 선형 스키닝`이다. Rust 이식은 가능하지만 이 자체로 게임용 캐릭터가 나오지는 않는다. 모델 파일은 처음 쓸 때 자동으로 내려받으므로 우리 원칙(사전 승인)에 맞게 파일을 미리 등록하는 방식이 필요하다. 크기는 Body 78.7MB, Head 53.8MB다.

## 10. 메시·UV·베이크

| 후보 | 확인 내용 | 결론 |
|---|---|---|
| meshoptimizer / meshopt [빌드] | 감소가 빠르지만 새 결함이 생길 수 있음 | 채택 + 재검사 |
| xatlas [빌드] | 2022년 이후 커밋 없음. Rust 바인딩은 libclang 필요 | 원본을 직접 빌드 |
| bevy_mikktspace [빌드] | 표준 탄젠트 계산 | 채택 |
| ufbx [빌드] | FBX 읽기, MIT 선택 가능 | 정보 읽기에 채택 |
| gltf [소스][빌드] | 지원하지 않는 필수 확장을 오류로 알림 | 채택 |
| Blender | 리메시, 베이크, 리깅, 변환 | 핵심 외부 도구 [미검증: 미설치] |
| QuadriFlow, Instant Meshes | 2019년 이후 갱신 없음 | Blender 내장 기능 사용 |
| Open3D | C++·Python 의존이 큼 | 제외 |
| MeshLab, PyMeshLab | GPL, Blender와 중복 | 제외 |
| UniRig | CUDA 8GB 이상 | 보류 |

## 11. 실행 환경

- **ONNX Runtime**: MIT. CPU 경로가 기준이다. DirectML은 유지보수 단계이고 Windows 11 24H2 이상에서는 Windows ML이 권장된다 [문서]. 개발 PC는 이 조건에 맞는다. 780M 가속은 실측 전이라 약속하지 않는다.
- **ort**: 2.0.0-rc.15. 정식 버전이 아니므로 버전을 고정한다. DLL을 실행 중에 불러오는 방식으로 빌드했다 [빌드].
- **wgpu**: 활발하지만 당장 필요하지 않다. [ADR-0009](adr/0009-no-custom-3d-engine.md) 참고.
- **FFmpeg**: 별도 프로세스로만 쓴다. 배포 빌드에 따라 LGPL 또는 GPL이다.

## 12. 직접 만들 것과 가져다 쓸 것

| 직접 만듦 | 가져다 씀 |
|---|---|
| 리비전·승인·권리·export 관리 | SQLite, BLAKE3 |
| 작업 실행기와 캐시 | Tokio, Rayon, petgraph |
| 픽셀 처리 조합과 알파 규칙 | image, PixelOE·pixel-snapper 알고리즘 |
| 메시·UV·일관성 검사 | gltf, meshopt, xatlas |
| 공급자 규격 검사와 과금 보호 | ureq, keyring(Windows 자격 증명) |
| Blender 작업 스크립트 | Blender의 렌더링·베이크·리메시 |
| 맵 등급과 레퍼런스 버전 관리 | ONNX Runtime, 공개 모델 |

## 13. 남은 의문

1. 만화풍 그림에서 Depth Anything V2 Small의 품질 → [잰 결과](geometry-map-pipeline.md#품질)
2. 780M에서 EEVEE 배경 렌더링과 ONNX GPU 가속의 속도
3. 각 서비스의 `left`가 대상 기준인지 화면 기준인지
4. 서비스별 상업 이용 약관
5. MPFB2의 자동 실행 안정성
6. 스타일화 캐릭터에 인체 베이스를 맞추는 데 드는 시간

1~3은 벤치마크 초기에, 4는 첫 유료 호출 전에, 5~6은 3C단계 첫 작업에서 확인한다.
