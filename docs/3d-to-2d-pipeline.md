# 3D → 2D 스프라이트 파이프라인 (P03 / F)

- 관련 요구사항: REQ-M10-01~06, REQ-M09-04, REQ-M12-01~03 · 작업: T3A-03~08
- 상태: Blender 실행과 표준 좌표 변환(T3A-03)을 구현했다. 렌더링(T3A-04)부터는 설계안이다.

이 파이프라인은 유료 API나 AI 없이 동작하고 5개 게임 프로젝트에 모두 쓰인다. 그래서 3D 생성보다 먼저 만든다.

## 1. 흐름

```mermaid
flowchart LR
  M[승인된 3D 모델] --> V[메시 검사]
  V --> N[축·단위·바닥 정규화]
  N --> C[카메라·조명]
  C --> R[방향×프레임 렌더]
  R --> D[축소]
  D --> Q[팔레트]
  Q --> K[정리·깜빡임 억제]
  K --> S[시트·JSON]
  S --> X[검수·승인·export]
```

## 2. Blender 실행 계약

### 2.1 버전

5.2 LTS만 쓴다. 시험한 것은 5.2.6이고 공식 페이지에는 2028년 7월까지 지원한다고 나와 있다. 다른 버전은 앱이 찾아도 쓰지 않고 이유를 알린다. 버전을 넓히려면 `crates/adapters/src/blender.rs`와 `crates/workflow/src/model.rs`의 실물 시험을 그 버전으로 통과시킨다.

### 2.2 명령

```text
blender -b --factory-startup --disable-autoexec --offline-mode --python-exit-code 1
        -P <앱 폴더>/blender/run.py -- <work>/job.json
```

- 스크립트는 앱이 배포한 파일만 쓴다. 사용자가 준 Python은 실행하지 않는다.
- 원본은 저장소의 `scripts/blender/run.py`이고, 설치하면 앱 옆의 `blender/run.py`에 놓인다.
- `run.py`는 `job.json`의 `kind`에 따라 정해진 함수만 부른다. 지금은 `convert`(FBX·OBJ·glTF를 GLB로) 하나다. `render_views`, `retopo`, `bake`, `retarget`, `body_generate`는 각 작업에서 더한다.
- 모르는 `schema`, `kind`, 키가 있거나 경로가 작업 폴더 밖을 가리키면 아무것도 하지 않고 거부한다.
- 결과는 `result.json`에 남긴다. 실패하면 `{"error": "이유"}`이고 앱이 그 글을 보여 준다. 종료 코드가 0이어도 `result.json`이 없으면 실패다.
- 한 번에 하나만 실행하고 10분이 지나면 끝낸다.
- 진행률은 아직 받지 않는다. 프레임이 많은 T3A-04에서 표준 출력의 `@@AS {"frame":12,"total":96}` 줄로 받는다.

### 2.3 `render_views` 작업

```json
{
  "schema": "asset-studio/blender-job@1",
  "kind": "render_views",
  "model": "input/model.glb",
  "actions": [{ "name": "Idle", "fps": 12, "frames": null }],
  "directions": [
    { "name": "S", "azimuth_deg": 0 }, { "name": "E", "azimuth_deg": 270 },
    { "name": "N", "azimuth_deg": 180 }, { "name": "W", "azimuth_deg": 90 }
  ],
  "camera": { "projection": "orthographic", "elevation_deg": 35.264, "pixels_per_meter": 64 },
  "frame": { "width": 128, "height": 128, "supersample": 4, "anchor": [64, 116] },
  "light": { "preset": "top_left_soft", "fixed_to": "camera" },
  "render": { "engine": "EEVEE", "samples": 1, "filter_px": 0.01, "view_transform": "Standard", "transparent": true },
  "passes": ["color"],
  "output": "output/"
}
```

## 3. 카메라와 조명

- **직교 투영**만 기본으로 제공한다. 원근은 방향마다 크기가 달라져 스프라이트에 맞지 않는다.
- `pixels_per_meter`로 배율을 고정한다. 모델마다 화면에 맞추면 캐릭터 사이의 키 차이가 사라진다. 프레임 밖으로 나가면 자동으로 줄이지 않고 필요한 크기를 알려 준다.
- 고도각 프리셋: 정측면 0도, 낮은 3/4 시점 30도, 2:1 아이소메트릭 30도, 진짜 아이소메트릭 35.264도, 탑다운 60도, 완전 위 90도. 프로젝트 프리셋에서 고른다.
- 카메라는 고정하고 **대상을 회전**시킨다. 조명이 카메라에 고정되어 모든 방향에서 빛이 화면 왼쪽 위에서 온다. 건물처럼 세계 기준 조명이 필요하면 `fixed_to: "world"`를 쓴다.
- `view_transform`은 Standard다. 기본 톤 변환을 쓰면 팔레트에 맞춘 색이 달라진다.

## 4. 앵커

모델의 바닥 중심(정규화된 원점)을 카메라 행렬로 투영한 화면 좌표가 앵커다. 그림의 여백에서 추정하지 않는다.

- 모든 방향과 프레임의 앵커가 같은 픽셀에 오도록 카메라 이동량을 `1 / pixels_per_meter` 단위로 맞춘다.
- 점프처럼 몸이 뜨는 동작도 앵커는 바닥에 남는다.
- 루트 이동이 있는 클립은 기본적으로 제자리로 고정하고 이동량을 메타데이터에 남긴다.

## 5. 축소와 픽셀화

| 방식 | 처리 | 쓰는 곳 |
|---|---|---|
| 1배 렌더링, 안티앨리어싱 없음 | 바로 팔레트로 | 단순한 소품 |
| **4배 렌더링 후 최빈색**(기본) | 블록에서 가장 많은 색, 절반 이상 덮이면 불투명 | 캐릭터 |
| 4배 렌더링 후 대비 보존 | M06 `contrast` | 얇은 선이 많은 대상 |

- 팔레트는 OKLab 최근접이다. 방향과 프레임 전체가 같은 팔레트를 쓴다.
- **깜빡임 억제**: 이전 프레임의 색이 현재 블록의 25% 이상을 여전히 차지하면 유지한다. 실제로 움직인 픽셀은 바뀌고 경계의 잡음만 줄어든다. pseudo-pixel(MIT)의 아이디어를 참고해 Rust로 새로 구현하고 출처를 적는다.
- 외곽선은 알파 경계 또는 물체 번호 패스로 1픽셀을 그린다. 기본은 꺼짐이다.

렌더링만으로 손으로 찍은 도트의 품질이 나오지는 않는다. 32~48픽셀의 작은 얼굴은 특히 수정이 필요하다. Aseprite로 열어 고친 결과를 새 리비전으로 받는 경로를 함께 제공한다.

## 6. 출력

- 시트 배치: 행 = 방향, 열 = 프레임. 동작별로 시트를 나눈다.
- JSON: Aseprite 배열 형식. `frames[].frame`, `duration`, `meta.frameTags`, `meta.slices`(앵커를 pivot으로)를 쓴다. 엔진 플러그인들이 이 형식을 읽는다.
- 자체 정보(방향, 원본 3D 리비전, 렌더 설정)는 manifest에 넣는다.
- 다시 렌더링하면 같은 모델 리비전과 `job.json`에서 규격과 앵커가 같다. 픽셀까지 같은지는 Blender 버전과 GPU 드라이버에 따라 다를 수 있어 보장하지 않는다. 그래서 캐시 키에 Blender 버전을 넣는다.

## 7. 결과 검사

| 규칙 | 조건 |
|---|---|
| `RENDER_COUNT` | 방향 수 × 프레임 수와 파일 수가 같음 |
| `RENDER_SIZE` | 모든 프레임 크기가 같음 |
| `RENDER_EMPTY` | 완전히 투명한 프레임 없음 |
| `RENDER_CLIPPED` | 가장자리에 불투명 픽셀이 닿지 않음 |
| `RENDER_ANCHOR` | 고정된 발의 최저점 편차 1픽셀 이하 |
| `RENDER_PALETTE` | 팔레트 밖의 색 없음 |
| `RENDER_DIRECTION` | 표식 모델에서 방향표와 일치(회귀 테스트용) |

## 8. 성능 계획

측정 전이므로 시간을 약속하지 않는다. 예상되는 병목은 Blender 시작과 모델 불러오기다. 그래서 작업 하나에서 모든 방향과 프레임을 렌더링하고 프로세스를 다시 띄우지 않는다. 8방향 × 3동작 × 12프레임 = 288프레임을 기준 부하로 삼아 780M에서 EEVEE와 Workbench의 시간을 잰다.

배경 실행에서 EEVEE가 GPU를 쓸 수 없는 환경이면 Workbench 또는 Cycles CPU로 바꾸도록 안내한다.

## 9. 난이도와 위험

| 항목 | 난이도 | 위험과 대응 |
|---|---|---|
| 어댑터 기본 | 중간 | Blender API 변경 → 지원 버전 고정, 버전별 시험 |
| 정적 방향 렌더 | 낮음 | - |
| 애니메이션·앵커 | 중간 | 루트 이동 처리 → 기준 클립으로 회귀 테스트 |
| 픽셀 품질 | 높음 | 자동 결과가 부족 → 수동 편집 경로 |
| FBX 입력 | 중간 | 단위·축·리그 차이 → 정규화 후 보고서 |
