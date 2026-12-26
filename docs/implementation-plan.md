# 구현 계획

- 기준일: 2026-12-25 · 상태: **1단계 완료(2026-12-25). 2단계는 코드를 마쳤고, 유료 생성 서비스는 사용자가 키를 넣으면 실물로 확인한다. 3A단계는 T3A-01~05, T3A-07, T3A-09~12를 구현했다.**
- 요구사항 140개, 작업 78개(보류한 API 연동 포함). 요구사항 문구는 [feature-specification.md](feature-specification.md), 합격 조건은 [acceptance.md](acceptance.md)에 있다.

## 1. 순서를 정한 기준

1. 매일 쓰는 흐름(가져오기 → 변환 → 승인 → 내보내기)을 먼저 끝까지 잇는다.
2. **3D→2D 렌더링을 3D 생성보다 먼저** 만든다. 무료이고 결과를 예측할 수 있으며 외부에서 만든 GLB만으로 가치가 있다.
3. 3D 생성 서비스는 웹 구독으로 쓴다. 앱은 올릴 자료를 준비하고 결과를 받아 등록한다. 픽셀 아트 서비스(PixelLab, Retro Diffusion)는 API와 MCP로 연결하고, 견적·승인·중복 방지를 먼저 만든다([ADR-0013](adr/0013-subscription-web-services.md), [ADR-0014](adr/0014-pixel-services-api-mcp.md)).
4. 품질이 불확실한 방식은 벤치마크 결과로 기본값을 정한다.

핸드오프의 0~6단계 번호는 유지하고 3단계만 3A·3B·3C로 나눴다.

```mermaid
flowchart LR
  P0[0 조사·설계] --> P1[1 첫 수직 단면]
  P1 --> P2[2 대량 처리·픽셀 품질]
  P2 --> P3A[3A 3D→2D]
  P3A --> P3B[3B 레퍼런스·3D 생성]
  P3A --> P3C[3C 베이스 메시·재질·리그]
  P2 --> P4[4 워크플로 화면]
  P2 --> P5[5 분야 확장]
  P3A --> P6[6 안정화]
  P4 --> P6
  P5 --> P6
```

3B와 3C, 4와 5는 서로 막지 않는다. 필요한 프로젝트에 맞춰 순서를 바꿀 수 있다.

**3A보다 먼저 할 일**: 5단계의 T5-08(소리 파일 등록과 OGG 변환). 사용자 요청(2026-12-26)이다. 구현했고 결과는 [phase5.md](verification/phase5.md)에 있다.

## 2. 진행 방식

- 작업 하나가 브랜치 하나, PR 하나다. 규모 L은 PR을 나눈다.
- 실패하는 테스트를 먼저 쓰고 구현한다.
- PR에는 핸드오프 13장 양식(범위, 입력 계약, 산출물, 테스트, 변경 파일, 의존성·라이선스, 실행한 명령과 결과, 미검증 항목)을 채운다.
- Codex는 PR의 요구사항·테스트 ID로 검토한다. 지적 사항은 재현한 뒤 고친다.
- 규모 S·M·L은 변경 범위의 상대 크기이며 기간 약속이 아니다.

점검 명령은 `scripts/check.ps1` 하나로 묶는다.

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
npm run typecheck && npm run lint && npm test && npm run build
```

## 3. 단계별 작업

### 1단계 — 첫 수직 단면

목표: PNG 원화를 가져와 팔레트가 적용된 128픽셀 도트로 바꾸고, 비교·승인한 뒤 manifest와 함께 내보낸다.

| 작업 | 내용 | 선행 | 산출물 | 규모 | 요구사항 |
|---|---|---|---|---|---|
| T1-01 | 워크스페이스·툴체인 고정·점검 스크립트·라이선스 정책 | - | Cargo workspace, rust-toolchain.toml, deny.toml, biome.json, scripts/check.ps1 | S | REQ-M24-10 |
| T1-02 | 도메인 타입·ID·오류 체계 | T1-01 | crates/core, 생성된 TypeScript 타입 | S | REQ-M24-11 |
| T1-03 | SQLite 카탈로그·마이그레이션·잠금·프로젝트 | T1-02 | crates/storage, migrations/0001_init.sql | M | REQ-M01-01, REQ-M01-03, REQ-M24-01, REQ-M24-02 |
| T1-04 | blob 저장소·staging·복구 저널 | T1-03 | storage::blob, storage::recovery | M | REQ-M02-05 |
| T1-05 | 포맷 판정·한도·디코딩·색 관리 | T1-02 | processing::probe, processing::decode | M | REQ-M02-01, REQ-M02-04, REQ-M05-04 |
| T1-06 | import 서비스(복사·해시·중복·출처) | T1-04, T1-05 | workflow::import | M | REQ-M02-02, REQ-M02-03 |
| T1-07 | 픽셀 기본 엔진(nearest·알파·crop·팔레트·비교) | T1-05 | processing::pixel | M | REQ-M05-01, REQ-M05-02, REQ-M05-03, REQ-M06-01, REQ-M06-02 |
| T1-08 | 스타일 프리셋·팔레트·프리셋 리비전 | T1-03 | core::preset, 팔레트 입출력 | S | REQ-M01-02, REQ-M04-01, REQ-M04-02, REQ-M04-03 |
| T1-09 | 내구성 작업 실행기(진행·취소·복구) | T1-03 | workflow::jobs | M | REQ-M19-01, REQ-M19-02, REQ-M19-05 |
| T1-10 | 리비전·검수·승인 | T1-07, T1-08, T1-09 | workflow::revision, core::rules | M | REQ-M20-01, REQ-M20-02, REQ-M21-01, REQ-M21-02 |
| T1-11 | 라이선스 기록·승인 게이트 | T1-10 | core::license | S | REQ-M22-01, REQ-M22-02, REQ-M22-03 |
| T1-12 | PNG + manifest export | T1-10, T1-11 | workflow::export, manifest JSON Schema | M | REQ-M23-01, REQ-M23-02, REQ-M23-03 |
| T1-13 | Tauri 셸·IPC·권한·썸네일 프로토콜 | T1-06, T1-09 | apps/desktop/src-tauri | M | REQ-M03-04, REQ-M24-04 |
| T1-14 | UI: 라이브러리·상세·비교·승인·export | T1-13, 와이어프레임 승인 | apps/desktop/src | L | REQ-M03-01, REQ-M03-03, REQ-M21-03 |
| T1-15 | 설치본·Windows 실기 검증·성능 기준 측정 | T1-12, T1-14 | NSIS 설치본, docs/verification/phase1.md | M | REQ-M24-05, REQ-M24-09 |

**구현 순서**: T1-01 → T1-02 → T1-03 → T1-04 → T1-05 → T1-06과 T1-07 → T1-08 → T1-09 → T1-10 → T1-11 → T1-12 → T1-13 → T1-14 → T1-15. T1-14 전에 와이어프레임 승인이 필요하다. 와이어프레임은 T1-01과 함께 시작할 수 있다.

**1단계에서 하지 않는 것**: 외부 도구, AI 모델, 네트워크, 애니메이션, 노드 화면.

**종료 조건**: AC-01~AC-12, AC-14~AC-16, AC-22, AC-24 통과. AC-13은 경로 탈출 부분까지. 개발 PC에서 측정한 시간·메모리로 성능 예산을 정하고 승인받는다.

### 2단계 — 대량 처리와 픽셀 품질

| 작업 | 내용 | 선행 | 산출물 | 규모 | 요구사항 |
|---|---|---|---|---|---|
| T2-01 | 타입 DAG 실행기·캐시(화면 없음) | T1-09 | workflow::graph | M | REQ-M17-01, REQ-M17-02, REQ-M17-03, REQ-M17-04 |
| T2-02 | 대량 처리·자원 상한·부분 재시도 | T2-01 | workflow::scheduler | M | REQ-M19-03, REQ-M19-04 |
| T2-03 | 가짜 도트 격자 정렬 이식 | T1-07 | processing::pixel::snap | M | REQ-M06-03 |
| T2-04 | PixelOE 방식 축소 이식·비교 보고 | T1-07 | processing::pixel::contrast | M | REQ-M06-04 |
| T2-05 | 아틀라스·스프라이트 시트·JSON | T1-07 | processing::atlas | M | REQ-M12-01, REQ-M12-02, REQ-M12-03 |
| T2-06 | GIF·APNG·PNG 시퀀스 | T1-05 | processing::anim | S | REQ-M12-04 |
| T2-07 | ASE·PSD·SVG 읽기 | T1-05 | processing::decode 확장 | M | REQ-M02-08, REQ-M05-05 |
| T2-08 | ONNX 실행기·모델 등록·배경 제거 | T2-09, 모델 다운로드 승인 | adapters::onnx | M | REQ-M05-06, REQ-M18-09 |
| T2-09 | 도구 등록소·프로세스 실행기·Aseprite | T1-09 | adapters::tool, adapters::process | M | REQ-M18-01, REQ-M18-02, REQ-M24-03 |
| T2-10 | 폴더·ZIP·묶음 import | T1-06 | workflow::import 확장 | S | REQ-M02-06, REQ-M02-07 |
| T2-11 | 태그·한글 검색·대규모 목록 | T1-14 | storage::search | S | REQ-M03-02 |
| T2-12 | 디더링·외곽선·고립 픽셀·프레임 안정화 | T1-07, T2-06 | processing::pixel 확장 | M | REQ-M06-05, REQ-M06-06 |
| T2-13 | Retro Diffusion API 어댑터 | T3B-07, 가격·약관 확인과 예산 승인 | adapters::provider::retro_diffusion | M | REQ-M18-11 |
| T2-14 | PixelLab API 어댑터 | T3B-07, 가격·약관 확인과 예산 승인 | adapters::provider::pixellab | M | REQ-M18-11 |
| T2-15 | 두 서비스의 MCP 연결 안내와 결과 가져오기 | T1-06 | docs/mcp-pixel-services.md | S | REQ-M18-12 |
| T2-19 | 칸마다 가장 많은 색을 고르는 축소 | T1-07 | processing::mode | S | REQ-M06-07 |
| T2-20 | 얼굴용 축소(칸의 모양을 그림에 맞춤) | T1-07 | processing::superpixel | S | REQ-M06-08 |

**종료 조건**: AC-13 전체, AC-18~AC-21, AC-27, AC-36 통과. PixelOE 기준 출력과의 비교 보고서.

### 3A단계 — 3D→2D

T3A-01~05, T3A-07, T3A-09~12를 구현했고 결과는 [phase3.md](verification/phase3.md)에 있다.

| 작업 | 내용 | 선행 | 산출물 | 규모 | 요구사항 |
|---|---|---|---|---|---|
| T3A-01 | GLB·OBJ·FBX 정보 읽기 | T1-05 | processing::mesh::probe | M | REQ-M07-01 |
| T3A-02 | 메시 검사기 | T3A-01 | processing::mesh::validate | M | REQ-M07-02, REQ-M20-06 |
| T3A-03 | Blender 어댑터·표준 좌표 변환 | T2-09, Blender 설치 승인 | adapters::blender, scripts/blender/ | L | REQ-M07-03, REQ-M10-01 |
| T3A-04 | 방향별 직교 렌더링 | T3A-03 | render 작업 종류, 카메라 규약 | M | REQ-M10-02, REQ-M10-03 |
| T3A-05 | 애니메이션 렌더링·앵커 정렬 | T3A-04 | 프레임 표본화·앵커 계산 | M | REQ-M09-04, REQ-M10-04 |
| T3A-06 | 파이프라인 F 템플릿 | T2-01, T2-05, T3A-05 | templates/F.json | S | REQ-M10-05 |
| T3A-07 | 3D 미리보기 화면 | T3A-01 | three.js 뷰어 | M | REQ-M07-09 |
| T3A-08 | 클레이·깊이·노멀 참조 렌더링 | T3A-04 | rendered 등급 맵 | M | REQ-M10-06 |
| T3A-09 | 3D 흐름을 쉽게: 동작 재생, 목록의 모델 그림, 보이는 동작 그리기 | T3A-05, T3A-07 | 3D 화면, 썸네일 | S | REQ-M07-12, REQ-M03-06 |
| T3A-10 | 초보자용 기본값과 안내: 준비된 규격, 검사 한 줄 요약, 하나면 바로 열기, 그리는 동안 진행 표시 | T3A-09 | 규격·가져오기·검사 화면, 진행 소식 | S | REQ-M01-02, REQ-M19-05 |
| T3A-11 | 초보자 시험에서 크게 막힌 곳 고치기: 배경 크기, 규격 창, 원본의 승인, 막힌 내보내기 | T3A-10 | 도트로 바꾸기·규격·내보내기 화면 | S | REQ-M06-09, REQ-M01-02, REQ-M22-02 |
| T3A-12 | 지우기: 에셋과 결과를 지우고 되살린다 | T3A-11 | 라이브러리·에셋 화면, 스키마 4 | S | REQ-M03-07, REQ-M21-06 |
| T3A-13 | 화면 전체 정리: 메뉴, 배치, 색과 글자, 말투 | T3A-06, T3A-08, 시안 승인(D-15) | 시안, 앱 화면 전체 | L | 새 기능 없음 |

**쉽게 쓰기**: 앱의 모토는 초보자도 쉽게 작업하는 것이다(2026-12-26, 사용자). 고를 것을 줄이고 기본값을 채우며, 전문 용어 대신 무엇이 되는지를 적는다. 3D를 직접 써 보고 찾은 것은 T3A-09와 T3A-10에서 고쳤다. 초보자 역할의 AI에게 처음부터 써 보게 하고 크게 막힌 곳은 T3A-11에서 고쳤다. 두 번의 시험에서 모두 찾은 지우기는 T3A-12에서 넣었다. 잠깐 멈칫한 곳은 남아 있다.

- 내보낸 뒤 표에 나오는 "바뀜"이 실패처럼 보인다. 같은 이름의 파일이 이미 있다는 뜻이다. 내용이 같은 파일도 그렇게 나온다.
- 내보내기 화면이 고른 폴더를 잊는다. 내보낸 폴더를 여는 버튼이 없다.
- "승인", "반려", "검토 대기", "권리 확인 필요"가 회사 결재처럼 들린다. 취미라고 답한 뒤에도 홈에 권리 경고가 남는다.
- 설정을 바꿀 때마다 미리보기를 다시 눌러야 하고, 줄이는 방법끼리 나란히 볼 수 없다.
- 홈의 "파일 가져오기"를 눌러도 파일 창이 바로 뜨지 않는다.
- 검은 신발과 머리가 어두운 바탕에 묻힌다.
- 라이브러리에서 한 번 누르면 선택만 되고 열 수 있다는 안내가 없다.
- 권하는 규격이 게임 종류와 맞지 않을 수 있다. 보는 방향을 먼저 묻는 편이 낫다.

**화면 전체 정리**(T3A-13): 3A단계의 마지막 작업으로 한 번 크게 한다(2026-12-26, 사용자). 더 빠르면 남은 3A 작업이 화면을 다시 바꾸고, 맨 끝이면 3B~5단계의 새 화면까지 모두 고쳐야 한다. 먼저 정한 틀에 뒤의 화면을 맞춘다.

- 사용자가 써 보며 불편했던 곳과 위의 목록을 모아 시작한다.
- 색과 부품은 사용자가 준 [디자인 자료](design/atlas-studio.md)를 따른다. 배치가 다른 시안 두세 개를 먼저 보여 주고, 고른 것만 만든다.
- 메뉴 구성, 에셋 화면의 배치, 색과 글자 크기, "승인·반려" 같은 딱딱한 말을 다룬다. 기능은 더하지 않는다.
- 그전에는 막히는 곳만 그때그때 고친다. 6단계에서는 접근성(T6-03)과 함께 어긋난 곳만 다듬는다.

**첫 단면**: 권리가 확실한 정적 GLB 1개 → 4방향 → 시트. 그다음 8방향, 애니메이션 순서로 넓힌다.

**종료 조건**: AC-17, AC-30(감소 제외) 통과. 288프레임 기준 부하 측정.

### 3B단계 — 레퍼런스와 3D 생성

| 작업 | 내용 | 선행 | 산출물 | 규모 | 요구사항 |
|---|---|---|---|---|---|
| T3B-01 | 레퍼런스 세트·뷰·파생 버전 | T1-10 | reference_* 테이블과 서비스 | M | REQ-M21-04 |
| T3B-02 | 레퍼런스 전처리(정렬·실루엣·해상도) | T3B-01, T2-08 | processing::reference | M | REQ-M05-07, REQ-M05-08 |
| T3B-03 | 품질 평가·일관성 검사 | T3B-02 | processing::consistency | L | REQ-M20-03, REQ-M20-04 |
| T3B-04 | 깊이 추정·노멀 유도 | T2-08, 모델 다운로드 승인 | adapters::onnx::depth, processing::maps | M | REQ-M05-09 |
| T3B-05 | 턴테이블 처리 | T3B-03, FFmpeg 설치 승인 | adapters::ffmpeg, processing::turntable | L | REQ-M02-09, REQ-M20-05 |
| T3B-06 | 공급자 규격 선언·뷰 자동 선택 | T3B-03 | adapters::provider::spec | M | REQ-M18-03 |
| T3B-07 | (2단계에서 먼저 진행, ADR-0014) 유료 호출 보호(견적·승인·키·중복 방지) | T2-01 | adapters::provider, storage::paid, workflow::generate | M | REQ-M18-04, REQ-M18-05, REQ-M18-06 |
| T3B-08 | (보류, ADR-0013) Tripo V3 어댑터 | T3B-07 | adapters::provider::tripo | M | REQ-M18-07 |
| T3B-09 | (보류, ADR-0013) Meshy v2 어댑터 | T3B-07 | adapters::provider::meshy | M | REQ-M18-08 |
| T3B-11 | 제작 방식 벤치마크 실행 | T3B-13, T3A-04, 비용 승인 | docs/benchmarks/ 결과 | M | REQ-M20-07 |
| T3B-12 | 파이프라인 A–D 템플릿 | T3B-05, T3B-13 | templates/A–D.json | S | REQ-M17-07 |
| T3B-13 | 구독 서비스 자료 묶음과 결과 받기 | T3B-06 | workflow::handoff, adapters::service::spec | S | REQ-M18-10, REQ-M22-04 |

T3B-10은 비워 둔 번호다. Rodin 어댑터가 필요하다고 벤치마크에서 확인되면 이 번호로 추가한다.

**종료 조건**: AC-25, AC-26, AC-28, AC-29, AC-35, AC-37(A·B·D), AC-38 통과. 기본 제작 방식 결정.

### 3C단계 — 베이스 메시·재질·리그

| 작업 | 내용 | 선행 | 산출물 | 규모 | 요구사항 |
|---|---|---|---|---|---|
| T3C-01 | 베이스 메시 라이브러리 | T3A-02 | base_mesh 테이블과 화면 | M | REQ-M07-06 |
| T3C-02 | 신체 생성기 연결(MPFB2 우선) | T3C-01, 라이선스 승인 | scripts/blender/body_*.py | L | REQ-M07-07 |
| T3C-03 | 네이티브 감소·LOD·고저 비교 | T3A-02 | processing::mesh::lod | M | REQ-M07-04, REQ-M07-10 |
| T3C-04 | 리토폴로지·정리(Blender) | T3A-03 | scripts/blender/retopo.py | M | REQ-M07-05 |
| T3C-05 | UV 전개·검사 | T3A-02 | processing::mesh::uv | M | REQ-M08-03 |
| T3C-06 | 베이크·텍스처 세트·재질 export | T3A-03, T3C-05 | scripts/blender/bake.py, texture set | L | REQ-M08-01, REQ-M08-02, REQ-M08-04, REQ-M08-05, REQ-M08-06 |
| T3C-07 | 골격 검사·대응표·리타깃 | T3A-03 | processing::rig, scripts/blender/retarget.py | L | REQ-M09-01, REQ-M09-02, REQ-M09-03 |
| T3C-08 | 머리·의상·장비 부착 | T3C-02, T3C-07 | 부착 데이터와 관통 검사 | M | REQ-M07-08 |
| T3C-09 | 파이프라인 C·E 템플릿 | T3C-06, T3C-07 | templates/C.json, templates/E.json | S | REQ-M07-11 |

**종료 조건**: AC-30~AC-34, AC-37(C·E) 통과.

### 4단계 — 워크플로 화면과 재사용

| 작업 | 내용 | 선행 | 산출물 | 규모 | 요구사항 |
|---|---|---|---|---|---|
| T4-01 | 노드 편집 화면 | T2-01 | React Flow 편집기 | L | REQ-M17-06 |
| T4-02 | 워크플로·프리셋 공유와 복제 | T4-01 | 내보내기·가져오기 형식 | S | REQ-M04-04 |
| T4-03 | 프로젝트 간 승인 에셋 재사용 | T1-10 | 공유 라이브러리 화면 | S | REQ-M03-05 |
| T4-04 | 승인 대기·부분 재실행 | T4-01 | 검토 큐 | M | REQ-M17-05 |

**종료 조건**: AC-19를 화면에서 재확인, 다른 프로젝트로 복제한 워크플로 실행.

### 5단계 — 분야 확장

| 작업 | 내용 | 선행 | 산출물 | 규모 | 요구사항 |
|---|---|---|---|---|---|
| T5-01 | 캐릭터 파츠 조합 | T2-05 | processing::compose | L | REQ-M11-01, REQ-M11-02 |
| T5-02 | 타일셋·맵 형식 | T2-05 | processing::tiles | M | REQ-M13-01, REQ-M13-02, REQ-M13-03 |
| T5-03 | UI·아이콘·폰트 | T2-07 | processing::ui_assets | M | REQ-M14-01, REQ-M14-02 |
| T5-04 | 이펙트 시퀀스·Effekseer 등록 | T2-06 | processing::vfx | S | REQ-M15-01, REQ-M15-02 |
| T5-05 | 오디오 파형과 편집(자르기·음량·반복) | T5-08 | processing::audio | M | REQ-M16-01, REQ-M16-02 |
| T5-06 | Godot export | T2-05 | export::godot | M | REQ-M23-04 |
| T5-07 | Unity export | T2-05 | export::unity | M | REQ-M23-05 |
| T5-08 | (3A보다 먼저 진행) M4A·MP3·WAV 등록과 OGG 변환 | T2-09, FFmpeg 설치 승인 | adapters::ffmpeg, 소리 변환 작업과 화면 | M | REQ-M16-03, REQ-M16-04 |

**T5-08의 범위**

- 가져오기: M4A, MP3, WAV를 원본 그대로 보관하고 길이, 채널 수, 표본율을 `ffprobe`로 읽어 보여 준다. FFmpeg가 없어도 보관은 된다.
- 변환: `ffmpeg`로 OGG(Vorbis)를 만들어 새 결과로 저장한다. 원본은 바꾸지 않고, 승인과 내보내기는 그림과 같은 흐름을 쓴다. 여러 개를 한꺼번에 바꿀 수 있다.
- 설정: 품질 하나만 고른다. 표본율과 채널 수는 원본을 따른다.
- FFmpeg는 앱에 넣지 않는다. 설정 화면에서 사용자가 설치한 파일을 고르고, Aseprite와 같은 실행기로 따로 띄운다. Vorbis를 만들 수 없는 빌드면 고를 때 알린다.
- 승인하기 전에 원본과 결과를 들어 볼 수 있다. 그림을 보고 승인하는 것과 같다.
- 하지 않는 것: 파형, 자르기, 음량 맞추기, 반복 지점은 T5-05에서 한다. OGG가 아닌 형식으로 저장하지 않는다.

T5-05는 T5-08 다음에 하고, T5-01~T5-04는 서로 독립적이다. 실제로 진행 중인 게임에 필요한 것부터 한다.

**종료 조건**: 대상 엔진의 지정 버전에서 가져오기 확인.

### 6단계 — 안정화

| 작업 | 내용 | 선행 | 산출물 | 규모 | 요구사항 |
|---|---|---|---|---|---|
| T6-01 | 백업·복원·미참조 정리 | T1-04 | storage::backup, storage::gc | M | REQ-M21-05, REQ-M24-06 |
| T6-02 | 업데이트·제거·재설치 보존 | T1-15 | 설치 시나리오 기록 | S | REQ-M01-04 |
| T6-03 | 접근성 | T1-14 | 점검 기록 | S | REQ-M24-08 |
| T6-04 | 성능 예산·회귀 감시 | T1-15 | 벤치마크 기준 | M | REQ-M24-12 |
| T6-05 | 의존성 감사·고지문 | T1-01 | NOTICE, 감사 보고 | S | REQ-M24-07 |

**종료 조건**: AC-23 통과, 재설치 후 데이터 보존, 백업 복원.

## 4. 1단계 상세: 가져오기부터 내보내기까지

| 순서 | 사용자 동작 | 내부 처리 | 저장되는 것 |
|---|---|---|---|
| 1 | 라이브러리와 프로젝트 생성 | 잠금, 스키마 생성 | `project` |
| 2 | 프리셋 선택 또는 팔레트 가져오기 | 검증 | `style_preset_revision`, 팔레트 에셋 |
| 3 | PNG 선택, 출처 입력 | 판정 → staging → 해시 → 커밋 | `asset`, `blob`, 원본 `revision` |
| 4 | 설정을 바꾸며 미리보기 | 임시 계산 | 없음 |
| 5 | 변환 실행 | 작업 → 노드 실행 → 검사 | `job`, 결과 `revision`, `validation_result` |
| 6 | 비교 후 승인 | 오류 확인, 사유 기록 | `approval` |
| 7 | 권리 확인 | 라이선스 연결 | `license_record` |
| 8 | 내보내기 | 계획 → 확인 → 쓰기 → 해시 | `export_run`, manifest |

## 5. 위험과 대응

| ID | 위험 | 영향 | 대응 | 확인 시점 |
|---|---|---|---|---|
| R-01 | 자동 결과의 픽셀 품질 부족 | 높음 | 비교 화면, Aseprite 왕복, 최빈색·깜빡임 억제 | 2, 3A |
| R-02 | Blender 버전별 동작 차이 | 높음 | 지원 버전 고정, 표식 모델 회귀 시험 | 3A |
| R-03 | 생성 3D의 위상·리깅 품질 부족 | 높음 | 베이스 메시 경로, 사람 검토 | 3B, 3C |
| R-04 | 뷰 불일치로 유료 생성 실패 | 중간 | 호출 전 일관성 검사, 건별 승인 | 3B |
| R-05 | 중복 과금 | 중간 | 승인 1건 = 요청 1회, 자동 재전송 금지 | 3B |
| R-06 | GPL·모델 가중치 조건 위반 | 높음 | 허용 정책, 모델 등록 승인, 스크립트 분리 배포 | 매 단계 |
| R-07 | 파일과 DB 불일치 | 높음 | staging·저널, 실패 주입 시험 | 1 |
| R-08 | 디코더 결함과 악성 파일 | 중간 | 한도, panic 격리 | 1, 2 |
| R-09 | 780M에서 AI 추론이 느림 | 중간 | 작은 모델, CPU 기준, GPU는 측정 후 | 2, 3B |
| R-10 | `ort`가 아직 rc | 낮음 | 버전 고정, 한 모듈에 격리 | 2 |
| R-11 | 갱신이 멈춘 작은 라이브러리(psd, rectangle-pack, xatlas) | 낮음 | 버전 고정, 기준 fixture, 교체 가능한 크기 | 2, 3C |
| R-12 | 범위가 너무 넓음 | 높음 | 단계별 종료 조건, 벤치마크로 기능 제거 | 매 단계 |

## 6. 사용자 결정 사항

### 1단계를 시작하기 전에 필요

| ID | 결정 | 추천 |
|---|---|---|
| D-01 | 설계와 1단계 범위 승인 | 이 문서대로 진행 — **승인(2026-12-25)** |
| D-02 | 앱 이름과 앱 ID | "Asset Studio", `io.github.junk1901.assetstudio` — **승인(2026-12-25)** |
| D-03 | 라이브러리 기본 위치 | `%USERPROFILE%\AssetStudio`, 처음 실행 때 변경 가능 — **승인(2026-12-25)** |
| D-04 | 개발 도구 설치(cargo-deny, `@tauri-apps/cli`) | 승인 — **승인(2026-12-25)** |

### 나중에 필요

| ID | 결정 | 시점 | 추천 |
|---|---|---|---|
| D-05 | 와이어프레임 | T1-14 전 | 승인됨(2026-12-25) |
| D-06 | 배경 제거 모델 다운로드(114~224MB) | T2-08 전 | BiRefNet lite |
| D-07 | Blender 설치와 지원 버전 | T3A-03 전 | 승인됨(2026-12-26). blender.org의 5.2.6 LTS. 5.2 계열만 지원 |
| D-08 | bpy 스크립트를 GPL 호환 조건으로 분리 배포 | T3A-03 전 | 추천대로 진행(2026-12-26). GPL-3.0-or-later로 따로 설치 |
| D-09 | FFmpeg 설치 | T5-08 전 | 승인됨(2026-12-26). winget의 Gyan.FFmpeg.Essentials 9.1 |
| D-10 | 깊이 모델 다운로드(27~99MB) | T3B-04 전 | Depth Anything V2 Small |
| D-11 | 구독할 서비스와 요금제 | T3B-06 전 | Tripo. 상업 이용 조건과 받을 수 있는 파일 형식을 먼저 확인 |
| D-14 | 픽셀 아트 서비스의 시험 예산과 API 키 입력 | T2-13 전 | Retro Diffusion부터. 무료 견적 기능으로 비용을 먼저 확인 |
| D-12 | 신체 베이스 생성기 | T3C-02 전 | MPFB2 |
| D-13 | 대상 게임 엔진과 버전 | T5-06 전 | 실제 프로젝트에 맞춤 |
| D-15 | 화면 전체 정리의 시안, 앱 이름을 ATLAS STUDIO로 바꾸는 시점, 밝은 화면 | T3A-13 전 | 시안을 보고 고른다. 이름은 T3A-13에서 함께 바꾸고 앱 ID는 그대로 둔다 |
