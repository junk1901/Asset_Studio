# 데이터 모델

- 기준일: 2026-12-25 · 상태: 승인됨(2026-12-25), 1단계 구현 중
- 관련 결정: [ADR-0003](adr/0003-sqlite-rusqlite.md), [ADR-0004](adr/0004-content-addressed-store.md), [ADR-0010](adr/0010-geometry-map-provenance.md)
- 이 문서의 SQL 블록은 SQLite에서 실행해 문법과 불변성 트리거를 확인했다. 결과는 [acceptance.md](acceptance.md#phase-0에서-실제로-실행한-검증)에 있다.

## 1. 원칙

1. **SQLite가 상태의 기준**이고 파일은 내용 해시로 찾는다. 파일 이름이나 위치에 의미를 담지 않는다.
2. **원본과 리비전은 바꾸지 않는다.** 바뀌는 것은 상태 열과 새 행뿐이다.
3. **유형별 메타데이터는 JSON 한 열**에 두되 Rust `enum`(serde tag)으로 검증한다. 검색에 쓰는 값만 열로 뺀다.
4. ID는 UUID v7 문자열, 시각은 UTC 밀리초 정수, 해시는 BLAKE3 소문자 16진수 64자다.
5. 3단계 이후 테이블은 그 단계에서 만든다. 1단계 마이그레이션에는 1단계 테이블만 넣는다.

## 2. 라이브러리 폴더

```text
<사용자가 고른 라이브러리>/        기본값: %USERPROFILE%\AssetStudio
├─ catalog.db  (-wal, -shm)
├─ library.lock                    동시 실행 방지
├─ blobs/ab/cd/<해시 64자>         확장자 없음, 읽기 전용 속성
├─ staging/<journal id>/           커밋 전 파일
├─ work/<job id>/                  외부 도구 작업 폴더, 끝나면 삭제
├─ thumbs/                         지워도 되는 캐시
├─ models/<해시>/                  승인한 ONNX 모델
├─ logs/
└─ backups/
```

- 앱 데이터 폴더(`%LOCALAPPDATA%\<앱 ID>`)에는 `settings.json`, 앱 로그(`logs/asset-studio.log`), WebView2 데이터만 둔다. 라이브러리를 열지 못할 때도 로그를 남겨야 하므로 앱 로그는 라이브러리 밖에 있다. 설치 프로그램이 앱 데이터를 지워도 에셋은 남는다.
- `settings.json`은 `{ schema_version, library, tools: { aseprite: "경로" }, limits: { threads, memory_gb } }`다. 비운 값은 PC에 맞춰 정하고, 읽을 수 없으면 기본값으로 시작한다.
- 외부 도구에는 blob 경로를 직접 주지 않는다. `work/`에 올바른 확장자로 **복사**해서 준다. 도구가 원본을 바꾸는 사고를 막기 위해서다.

## 3. 개체 관계

```mermaid
erDiagram
  PROJECT ||--o{ PROJECT_ASSET : has
  ASSET ||--o{ PROJECT_ASSET : used_by
  ASSET ||--|| ASSET_SOURCE : from
  ASSET ||--o{ REVISION : has
  REVISION ||--o{ REVISION_FILE : contains
  BLOB ||--o{ REVISION_FILE : stores
  REVISION ||--o{ REVISION_INPUT : consumes
  JOB ||--o{ NODE_RUN : runs
  NODE_RUN ||--o{ JOB_ATTEMPT : tries
  NODE_RUN ||--o{ REVISION : produces
  REVISION ||--o{ VALIDATION_RESULT : checked_by
  REVISION ||--o{ APPROVAL : decided_by
  ASSET ||--o{ ASSET_LICENSE : covered_by
  LICENSE_RECORD ||--o{ ASSET_LICENSE : grants
  EXPORT_RUN ||--o{ EXPORT_ITEM : writes
  REVISION ||--o{ EXPORT_ITEM : source
  STYLE_PRESET ||--o{ STYLE_PRESET_REVISION : versions
  WORKFLOW ||--o{ WORKFLOW_REVISION : versions
```

## 4. 1단계 스키마 (`0001_init.sql`)

```sql
PRAGMA foreign_keys = ON;

CREATE TABLE blob (
  hash        TEXT PRIMARY KEY CHECK (length(hash) = 64),
  size        INTEGER NOT NULL CHECK (size >= 0),
  format      TEXT NOT NULL,                 -- 시그니처로 판정한 형식: 'png', 'glb', ...
  created_at  INTEGER NOT NULL,
  verified_at INTEGER
) STRICT;

CREATE TABLE media_meta (                    -- blob 내용에서 다시 계산할 수 있는 값
  blob_hash    TEXT PRIMARY KEY REFERENCES blob(hash) ON DELETE CASCADE,
  kind         TEXT NOT NULL,                -- image, sheet, model, audio, video, palette, document, other
  width        INTEGER, height INTEGER, frame_count INTEGER,
  meta_json    TEXT NOT NULL CHECK (json_valid(meta_json)),
  probe_version INTEGER NOT NULL
) STRICT;

CREATE TABLE style_preset (
  id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE, created_at INTEGER NOT NULL
) STRICT;
CREATE TABLE style_preset_revision (
  id TEXT PRIMARY KEY,
  preset_id TEXT NOT NULL REFERENCES style_preset(id),
  seq INTEGER NOT NULL,
  spec_json TEXT NOT NULL CHECK (json_valid(spec_json)),
  created_at INTEGER NOT NULL,
  UNIQUE (preset_id, seq)
) STRICT;

CREATE TABLE export_profile (
  id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE,
  target TEXT NOT NULL,                      -- generic, godot, unity
  spec_json TEXT NOT NULL CHECK (json_valid(spec_json))
) STRICT;

CREATE TABLE project (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
  preset_revision_id TEXT REFERENCES style_preset_revision(id),
  export_profile_id  TEXT REFERENCES export_profile(id),
  created_at INTEGER NOT NULL, archived_at INTEGER
) STRICT;

CREATE TABLE asset (
  id TEXT PRIMARY KEY,
  category TEXT NOT NULL,                    -- character, prop, building, tile, ui, vfx, audio, palette, reference, base_mesh, other
  display_name TEXT NOT NULL,
  rights_state TEXT NOT NULL DEFAULT 'unknown'
    CHECK (rights_state IN ('unknown','review_required','cleared','restricted')),
  created_at INTEGER NOT NULL, deleted_at INTEGER
) STRICT;
CREATE INDEX asset_list_ix ON asset(deleted_at, created_at DESC, id);

CREATE TABLE asset_source (
  asset_id TEXT PRIMARY KEY REFERENCES asset(id),
  origin TEXT NOT NULL CHECK (origin IN ('self_made','store','editor','ai_generated','derived','unknown')),
  original_path TEXT, url TEXT, creator TEXT, tool TEXT, tool_version TEXT,
  detail_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(detail_json)),
  imported_at INTEGER NOT NULL
) STRICT;

CREATE TABLE tag (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE) STRICT;
CREATE TABLE asset_tag (
  asset_id TEXT NOT NULL REFERENCES asset(id), tag_id INTEGER NOT NULL REFERENCES tag(id),
  PRIMARY KEY (asset_id, tag_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE job (
  id TEXT PRIMARY KEY, project_id TEXT REFERENCES project(id),
  kind TEXT NOT NULL,                        -- import, pipeline, export, maintenance
  graph_json TEXT NOT NULL CHECK (json_valid(graph_json)),   -- 실행 시점의 그래프 사본
  state TEXT NOT NULL CHECK (state IN
    ('queued','running','awaiting_review','succeeded','failed','cancelled','interrupted')),
  created_at INTEGER NOT NULL, finished_at INTEGER
) STRICT;
CREATE INDEX job_state_ix ON job(state, created_at);

CREATE TABLE node_run (
  id TEXT PRIMARY KEY, job_id TEXT NOT NULL REFERENCES job(id),
  node_key TEXT NOT NULL, node_type TEXT NOT NULL, node_version INTEGER NOT NULL,
  state TEXT NOT NULL CHECK (state IN
    ('pending','running','awaiting_review','succeeded','failed','cancelled','skipped')),
  cache_key TEXT, reused_from TEXT REFERENCES node_run(id),
  output_json TEXT CHECK (output_json IS NULL OR json_valid(output_json)),  -- 성공한 결과의 요약
  UNIQUE (job_id, node_key)
) STRICT;

CREATE TABLE job_attempt (
  id TEXT PRIMARY KEY, node_run_id TEXT NOT NULL REFERENCES node_run(id),
  seq INTEGER NOT NULL, started_at INTEGER NOT NULL, ended_at INTEGER,
  outcome TEXT CHECK (outcome IN ('succeeded','failed','cancelled','interrupted')),
  error_code TEXT, error_json TEXT CHECK (error_json IS NULL OR json_valid(error_json)),
  log_path TEXT, peak_rss INTEGER,
  UNIQUE (node_run_id, seq)
) STRICT;

CREATE TABLE revision (
  id TEXT PRIMARY KEY, asset_id TEXT NOT NULL REFERENCES asset(id),
  seq INTEGER NOT NULL, parent_id TEXT REFERENCES revision(id),
  origin TEXT NOT NULL CHECK (origin IN ('original','derived','external_edit')),
  state TEXT NOT NULL DEFAULT 'draft'
    CHECK (state IN ('draft','in_review','approved','rejected','superseded')),
  recipe_json TEXT CHECK (recipe_json IS NULL OR json_valid(recipe_json)),
  node_run_id TEXT REFERENCES node_run(id),
  created_at INTEGER NOT NULL,
  UNIQUE (asset_id, seq),
  CHECK (origin <> 'derived' OR (recipe_json IS NOT NULL AND node_run_id IS NOT NULL))
) STRICT;
CREATE INDEX revision_parent_ix ON revision(parent_id);

CREATE TABLE project_asset (
  project_id TEXT NOT NULL REFERENCES project(id), asset_id TEXT NOT NULL REFERENCES asset(id),
  pinned_revision_id TEXT REFERENCES revision(id), added_at INTEGER NOT NULL,
  PRIMARY KEY (project_id, asset_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE revision_file (
  revision_id TEXT NOT NULL REFERENCES revision(id),
  role TEXT NOT NULL,                        -- primary, sidecar, frame, mask, sheet_json, tex_base_color, tex_normal, ...
  rel_path TEXT NOT NULL,                    -- 묶음 안의 상대 경로, 구분자는 '/'
  blob_hash TEXT NOT NULL REFERENCES blob(hash),
  meta_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(meta_json)),
  PRIMARY KEY (revision_id, rel_path)
) STRICT, WITHOUT ROWID;
CREATE INDEX revision_file_blob_ix ON revision_file(blob_hash);

CREATE TABLE revision_input (
  revision_id TEXT NOT NULL REFERENCES revision(id),
  input_revision_id TEXT NOT NULL REFERENCES revision(id),
  port TEXT NOT NULL,
  PRIMARY KEY (revision_id, port, input_revision_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX revision_input_rev_ix ON revision_input(input_revision_id);

CREATE TABLE validation_result (
  id TEXT PRIMARY KEY, revision_id TEXT NOT NULL REFERENCES revision(id),
  rule_id TEXT NOT NULL, rule_version INTEGER NOT NULL,
  severity TEXT NOT NULL CHECK (severity IN ('error','warn','info')),
  evidence_json TEXT NOT NULL CHECK (json_valid(evidence_json)),
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX validation_rev_ix ON validation_result(revision_id);

CREATE TABLE approval (
  id TEXT PRIMARY KEY, revision_id TEXT NOT NULL REFERENCES revision(id),
  decision TEXT NOT NULL CHECK (decision IN ('approved','rejected','revoked')),
  note TEXT NOT NULL DEFAULT '',
  waived_rules_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(waived_rules_json)),
  decided_at INTEGER NOT NULL,
  CHECK (waived_rules_json = '[]' OR length(trim(note)) > 0)   -- 예외 승인에는 사유 필수
) STRICT;

CREATE TABLE license_record (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, spdx TEXT, source_url TEXT, creator TEXT,
  commercial_use TEXT NOT NULL CHECK (commercial_use IN ('yes','no','unknown')),
  modification   TEXT NOT NULL CHECK (modification   IN ('yes','no','unknown')),
  attribution_text TEXT, share_alike INTEGER NOT NULL DEFAULT 0 CHECK (share_alike IN (0,1)),
  proof_blob TEXT REFERENCES blob(hash),     -- 영수증, 캡처, 약관 사본
  terms_captured_at INTEGER, created_at INTEGER NOT NULL
) STRICT;
CREATE TABLE asset_license (
  asset_id TEXT NOT NULL REFERENCES asset(id), license_id TEXT NOT NULL REFERENCES license_record(id),
  PRIMARY KEY (asset_id, license_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE export_run (
  id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES project(id),
  profile_json TEXT NOT NULL CHECK (json_valid(profile_json)),
  target_dir TEXT NOT NULL, manifest_blob TEXT REFERENCES blob(hash),
  state TEXT NOT NULL CHECK (state IN ('running','succeeded','failed')), created_at INTEGER NOT NULL
) STRICT;
CREATE TABLE export_item (
  export_id TEXT NOT NULL REFERENCES export_run(id), revision_id TEXT NOT NULL REFERENCES revision(id),
  out_path TEXT NOT NULL, blob_hash TEXT NOT NULL,
  PRIMARY KEY (export_id, out_path)
) STRICT, WITHOUT ROWID;

CREATE TABLE import_journal (                -- 파일과 DB 사이의 장애 복구
  id TEXT PRIMARY KEY, job_id TEXT REFERENCES job(id),
  phase TEXT NOT NULL CHECK (phase IN ('staging','hashed','moved','committed')),
  files_json TEXT NOT NULL CHECK (json_valid(files_json)), created_at INTEGER NOT NULL
) STRICT;

-- 불변성
CREATE TRIGGER revision_no_update BEFORE UPDATE OF
  id, asset_id, seq, parent_id, origin, recipe_json, node_run_id, created_at ON revision
BEGIN SELECT RAISE(ABORT, 'revision is immutable'); END;
CREATE TRIGGER revision_no_delete BEFORE DELETE ON revision
BEGIN SELECT RAISE(ABORT, 'revision is immutable'); END;
CREATE TRIGGER revision_file_no_update BEFORE UPDATE ON revision_file
BEGIN SELECT RAISE(ABORT, 'revision file is immutable'); END;
CREATE TRIGGER revision_file_no_delete BEFORE DELETE ON revision_file
BEGIN SELECT RAISE(ABORT, 'revision file is immutable'); END;
CREATE TRIGGER preset_revision_no_update BEFORE UPDATE ON style_preset_revision
BEGIN SELECT RAISE(ABORT, 'preset revision is immutable'); END;

PRAGMA user_version = 1;
```

에셋을 삭제하면 `asset.deleted_at`만 채운다. 실제 파일은 [6절](#6-장애-복구와-정리)의 정리 절차로만 지운다.

`asset.category`에는 T3A-11에서 `background`(배경)를 더했다. 값은 앱이 검사하므로 스키마는 바뀌지 않는다. 위 SQL은 이미 쓰인 마이그레이션이라 고치지 않는다.

## 5. 이후 단계 스키마

### 5.1 2단계 — 노드 캐시와 유료 요청

`0002_node_cache.sql`로 구현했다. 캐시 전용 테이블은 두지 않는다. `node_run`에 이미 키, 상태, 결과가 있어서 따로 두면 두 기록이 어긋날 수 있다.

```sql
-- 노드 캐시: 직접 만든 성공 결과를 캐시 키로 찾는다.
CREATE INDEX node_run_cache_ix ON node_run(cache_key) WHERE state = 'succeeded' AND reused_from IS NULL;

PRAGMA user_version = 2;
```

- 직접 만든 결과만 찾는다. 다시 쓴 노드는 `reused_from`으로 원래 실행을 가리키고 시도 기록이 없다.
- 결과 파일이 없거나 손상되었으면 캐시가 없는 것으로 보고 다시 만든다.
- 그래프 노드의 `output_json`은 `{ "kind": "node", "outputs": { "image": { "type": "image", "hash": "…" } } }`다.

`0003_paid_call.sql`은 유료 서비스에 보낸 요청의 기록이다.

```sql
-- 유료 요청. 사용자가 승인할 때 한 줄을 만들고, 한 줄로 생성 요청을 한 번만 보낸다.
CREATE TABLE paid_call (
  id TEXT PRIMARY KEY,
  node_run_id TEXT NOT NULL UNIQUE REFERENCES node_run(id),
  service TEXT NOT NULL,
  request_json TEXT NOT NULL CHECK (json_valid(request_json)),
  state TEXT NOT NULL CHECK (state IN ('approved','submitting','unknown','running','succeeded','failed')),
  approved_micros INTEGER NOT NULL CHECK (approved_micros >= 0),  -- 100만분의 1달러
  spent_micros INTEGER,
  remote_id TEXT,
  model TEXT,
  asset_id TEXT REFERENCES asset(id),
  approved_at INTEGER NOT NULL,
  submitted_at INTEGER,
  ended_at INTEGER
) STRICT;
CREATE INDEX paid_call_asset_ix ON paid_call(asset_id) WHERE asset_id IS NOT NULL;

PRAGMA user_version = 3;
```

- 처음 설계의 `consent`, `provider_task`, `cost_entry`를 하나로 합쳤다. 셋이 늘 한 줄씩 짝지어 생긴다.
- `node_run_id`가 `UNIQUE`이고, 상태를 바꿀 때 지금 상태를 함께 확인한다. 그래서 승인 한 건으로 요청을 두 번 보낼 수 없다.
- 보내기 전에 `submitting`을 저장한다. 앱을 다시 켰을 때 이 상태이면 `unknown`으로 바꾼다.
- 금액은 100만분의 1달러 단위 정수다. 서비스가 실제 금액을 알려 주지 않으면 `spent_micros`를 비워 둔다.

아래는 아직 만들지 않은 2단계 이후 테이블이다.

```sql
CREATE TABLE workflow (id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE, created_at INTEGER NOT NULL) STRICT;
CREATE TABLE workflow_revision (
  id TEXT PRIMARY KEY, workflow_id TEXT NOT NULL REFERENCES workflow(id), seq INTEGER NOT NULL,
  graph_json TEXT NOT NULL CHECK (json_valid(graph_json)), created_at INTEGER NOT NULL,
  UNIQUE (workflow_id, seq)
) STRICT;
```

### 5.2 3B단계 — 레퍼런스·지오메트리 맵·턴테이블

```sql
CREATE TABLE reference_set (
  id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES project(id), name TEXT NOT NULL,
  subject_kind TEXT NOT NULL,                -- character, animal, prop, part
  part_of TEXT REFERENCES reference_set(id), -- 몸·머리·의상처럼 나눈 세트의 상위 세트
  created_at INTEGER NOT NULL
) STRICT;
CREATE TABLE reference_view (
  id TEXT PRIMARY KEY, set_id TEXT NOT NULL REFERENCES reference_set(id),
  revision_id TEXT NOT NULL REFERENCES revision(id),
  source_view_id TEXT REFERENCES reference_view(id),        -- 어떤 뷰에서 파생했는지
  style TEXT NOT NULL CHECK (style IN ('color','clay','silhouette')),
  azimuth_deg REAL CHECK (azimuth_deg >= 0 AND azimuth_deg < 360),
  elevation_deg REAL NOT NULL DEFAULT 0,
  angle_source TEXT NOT NULL CHECK (angle_source IN ('user','estimated','rendered')),
  angle_error_deg REAL,
  view_origin TEXT NOT NULL CHECK (view_origin IN ('drawn','ai_generated','photo','video_frame','rendered')),
  active INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0,1))
) STRICT;
CREATE TABLE geometry_map (
  id TEXT PRIMARY KEY, view_id TEXT NOT NULL REFERENCES reference_view(id),
  revision_id TEXT NOT NULL REFERENCES revision(id),
  kind TEXT NOT NULL CHECK (kind IN ('depth','normal')),
  provenance TEXT NOT NULL CHECK (provenance IN ('generated_image','estimated','rendered')),
  depth_scale TEXT CHECK (depth_scale IN ('relative','metric')),
  unit_scale REAL, camera_json TEXT CHECK (camera_json IS NULL OR json_valid(camera_json)),
  normal_space TEXT CHECK (normal_space IN ('camera','world','tangent')),
  normal_y TEXT CHECK (normal_y IN ('opengl','directx')),
  model_hash TEXT,                           -- 쓴 모델 파일의 SHA-256. 목록은 코드에 있다
  CHECK (provenance = 'rendered' OR depth_scale IS NOT 'metric'),   -- 실제 렌더링만 실측 단위를 가진다
  CHECK (provenance <> 'rendered'  OR camera_json IS NOT NULL),
  CHECK (provenance <> 'estimated' OR model_id IS NOT NULL),
  CHECK (kind <> 'normal' OR (normal_space IS NOT NULL AND normal_y IS NOT NULL)),
  CHECK (kind <> 'depth'  OR depth_scale IS NOT NULL)
) STRICT;
CREATE TABLE turntable_frame (
  video_revision_id TEXT NOT NULL REFERENCES revision(id), frame_index INTEGER NOT NULL,
  time_ms INTEGER NOT NULL, azimuth_deg REAL,
  verdict TEXT NOT NULL CHECK (verdict IN ('selected','duplicate','blurred','distorted','unused')),
  scores_json TEXT NOT NULL CHECK (json_valid(scores_json)),
  view_id TEXT REFERENCES reference_view(id),
  PRIMARY KEY (video_revision_id, frame_index)
) STRICT, WITHOUT ROWID;
CREATE TABLE quality_score (
  id TEXT PRIMARY KEY, view_id TEXT REFERENCES reference_view(id), set_id TEXT REFERENCES reference_set(id),
  metric TEXT NOT NULL, value REAL NOT NULL, detail_json TEXT NOT NULL CHECK (json_valid(detail_json)),
  metric_version INTEGER NOT NULL, created_at INTEGER NOT NULL,
  CHECK ((view_id IS NULL) <> (set_id IS NULL))
) STRICT;
```

### 5.3 3A·3C단계 — 메시·베이스 메시·재질·골격

메시의 정보는 `media_meta`에, 검사 결과는 `validation_result`에 둔다. 따로 표를 만들지 않았다(T3A-02).

```sql
CREATE TABLE rig_profile (
  id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE, kind TEXT NOT NULL,   -- humanoid, quadruped, custom
  bone_map_json TEXT NOT NULL CHECK (json_valid(bone_map_json))         -- 공통 본 이름 → 원본 본 이름
) STRICT;
CREATE TABLE base_mesh (
  asset_id TEXT PRIMARY KEY REFERENCES asset(id),
  category TEXT NOT NULL CHECK (category IN ('body','head','hand','animal','object','garment','hair','equipment')),
  generator TEXT, generator_version TEXT,    -- mpfb2, anny, mhr, gnm, user
  topology_id TEXT NOT NULL,                 -- 정점 수·면 연결의 해시. 같은 값끼리만 모프와 가중치를 공유
  rig_profile_id TEXT REFERENCES rig_profile(id)
) STRICT;
CREATE TABLE base_mesh_params (
  revision_id TEXT PRIMARY KEY REFERENCES revision(id),
  params_json TEXT NOT NULL CHECK (json_valid(params_json)), seed INTEGER
) STRICT;
CREATE TABLE attachment (
  id TEXT PRIMARY KEY, host_revision_id TEXT NOT NULL REFERENCES revision(id),
  item_revision_id TEXT NOT NULL REFERENCES revision(id), slot TEXT NOT NULL, bone TEXT NOT NULL,
  transform_json TEXT NOT NULL CHECK (json_valid(transform_json)),
  fit_mode TEXT NOT NULL CHECK (fit_mode IN ('rigid','skinned'))
) STRICT;
CREATE TABLE material_binding (              -- 메시와 텍스처를 분리해 두고 여기서 묶는다
  id TEXT PRIMARY KEY, mesh_revision_id TEXT NOT NULL REFERENCES revision(id),
  texture_revision_id TEXT NOT NULL REFERENCES revision(id),
  uv_hash TEXT NOT NULL,                     -- UV가 바뀌면 텍스처를 다시 확인해야 함
  slot TEXT NOT NULL, created_at INTEGER NOT NULL
) STRICT;
CREATE TABLE benchmark_record (
  id TEXT PRIMARY KEY, subject TEXT NOT NULL, method INTEGER NOT NULL CHECK (method BETWEEN 1 AND 6),
  engine TEXT NOT NULL, repeat_no INTEGER NOT NULL, result_revision_id TEXT REFERENCES revision(id),
  metrics_json TEXT NOT NULL CHECK (json_valid(metrics_json)), created_at INTEGER NOT NULL,
  UNIQUE (subject, method, engine, repeat_no)
) STRICT;
```

### 5.4 지운 결과 (`0004_revision_deleted.sql`)

```sql
-- 결과 하나만 지운다. 행과 파일은 그대로 두고 화면에서만 뺀다.
ALTER TABLE revision ADD COLUMN deleted_at INTEGER;

PRAGMA user_version = 4;
```

리비전은 지울 수 없는 행이라 표시만 한다. 에셋의 첫 리비전과, 지우지 않은 결과가 바탕으로 쓰는 리비전은 지울 수 없다. 번호는 다시 쓰지 않는다. 지운 에셋도 상세 화면은 열린다. 그것으로 만든 그림의 출처를 고치러 가야 할 수 있기 때문이다.

## 6. 장애 복구와 정리

### 6.1 파일 커밋 순서

| 단계 | 동작 | 여기서 중단되면 |
|---|---|---|
| `staging` | 저널 행 생성, staging으로 복사하며 해시 계산, `FlushFileBuffers` | 재시작 때 staging 폴더와 저널 삭제 |
| `hashed` | staging 파일을 다시 읽어 해시 대조 | 위와 같음 |
| (이동) | `blobs/`로 이동. 이미 있으면 해시를 확인하고 staging본 삭제. 복구 방법이 `hashed`와 같아 저널 단계를 따로 쓰지 않는다 | blob은 남고 DB에는 없음 → 미참조 파일 정리 대상(T6-01) |
| `committed` | 한 트랜잭션에서 blob·asset·revision 기록과 저널 완료 처리 | 완료 상태 |

DB에 등록된 blob은 반드시 파일로 존재한다. 반대로 파일만 있고 DB에 없는 상태는 해가 없는 찌꺼기다.

### 6.2 작업 복구

앱을 시작할 때 `queued`와 `running` 작업을 `interrupted`로 바꾸고, 열린 시도를 `interrupted`로 닫는다. 앱을 켜자마자 지난 작업이 저절로 돌지 않게 하기 위해서다. 다시 실행하면 성공하지 못한 항목만 처리한다. 결과 등록과 성공 기록은 한 트랜잭션이라 두 번 등록되지 않는다. 유료 요청(`paid_call`)이 `submitting`이면 `unknown`으로 바꾸고 자동으로 다시 보내지 않는다.

### 6.3 미참조 파일 정리

1. `revision_file`, `license_record`, `export_run`, `node_run.output_json`(그래프 중간 결과), 열린 저널에서 참조하지 않는 blob을 찾는다. 중간 결과를 지우면 캐시는 저절로 다시 만들지만, 끝나지 않은 작업은 이어 할 수 없다.
2. 파일을 다시 해시해 정체를 확인하고 목록과 용량을 보여 준다.
3. 사용자가 승인하면 휴지통으로 보낸다. 바로 완전 삭제하지 않는다.

## 7. JSON 규격

모든 JSON은 `schema_version`을 가지며 Rust에서 `deny_unknown_fields`로 읽는다.

### 7.1 스타일 프리셋

```json
{
  "schema_version": 1,
  "canvas": { "width": 128, "height": 128 },
  "pixel_size": 1,
  "palette_revision_id": "0194…",
  "alpha": { "threshold": 128, "mode": "binary" },
  "scale": { "method": "nearest" },
  "camera": { "projection": "orthographic", "elevation_deg": 35.264, "pixels_per_meter": 64 },
  "directions": ["S", "SE", "E", "NE", "N", "NW", "W", "SW"],
  "anchor": { "kind": "ground_center", "x": 64, "y": 116 },
  "animation": { "fps": 12, "name_pattern": "{asset}_{action}_{dir}_{frame:02}" },
  "max_triangles": null
}
```

`directions`에는 16방향의 이름을 쓸 수 있다: S, SSE, SE, ESE, E, ENE, NE, NNE, N, NNW, NW, WNW, W, WSW, SW, SSW.

### 7.2 레시피

```json
{
  "schema_version": 1,
  "preset_revision_id": "0194…",
  "nodes": [
    { "key": "alpha",   "type": "alpha_clean",  "version": 1, "params": { "threshold": 128, "mode": "binary" }, "inputs": { "image": "$input" } },
    { "key": "trim",    "type": "crop_trim",    "version": 1, "params": {}, "inputs": { "image": "alpha.image" } },
    { "key": "scale",   "type": "pixel_resize", "version": 1, "params": { "method": "nearest", "width": 128, "height": 116, "fit": "contain", "align": "bottom" }, "inputs": { "image": "trim.image" } },
    { "key": "pad",     "type": "pad",          "version": 1, "params": { "left": 0, "top": 0, "right": 0, "bottom": 12 }, "inputs": { "image": "scale.image" } },
    { "key": "palette", "type": "palette_map",  "version": 1, "params": { "space": "oklab", "palette_revision_id": "0194…" }, "inputs": { "image": "pad.image" } }
  ],
  "tools": [{ "kind": "native", "version": "0.1.0" }]
}
```

3D 모델을 그린 시트는 첫 처리가 `model_render`다. 카메라, 조명, 렌더러, Blender 버전, 기준점이 여기에 남는다.

```json
{ "key": "render", "type": "model_render", "version": 1, "inputs": { "image": "$input" }, "params": {
  "directions": ["S", "E", "N", "W"], "elevation_deg": 35.264, "pixels_per_meter": 64, "width": 128, "height": 128,
  "anchor": [64, 116], "supersample": 4, "light": "top_left_soft", "engine": "eevee", "blender": "5.2.6 LTS",
  "clip": { "index": 0, "name": "walk", "frames": 12, "seconds": 1.0, "looped": true, "moved_m": [0, 1.3] } } }
```

`clip`은 그린 동작이다. 멈춘 자세면 `null`이다. `moved_m`은 제자리에서 그리려고 되돌린 거리(모델의 왼쪽, 앞쪽)이고, 되풀이하지 않는 동작이면 `null`이다.

2단계 그래프도 같은 노드 형식을 쓴다. 갈래를 만들 수 있고, 밖에서 넣는 값을 `inputs`에 적는다.

```json
{
  "schema_version": 1,
  "inputs": { "$input": { "type": "image", "hash": "…" } },
  "nodes": [],
  "stop_on_first_failure": false
}
```

팔레트 리비전은 레시피에 직접 적는다. 프리셋을 따라가지 않아도 같은 결과를 다시 만들 수 있고, 팔레트도 계보에 들어가 권리 검사를 받는다. 레시피는 노드가 한 줄로 이어진 것만 허용한다.

### 7.3 Export manifest

형식은 [manifest-1.schema.json](schemas/manifest-1.schema.json)으로 고정한다. 폴더에 이 파일이 있으면 내보내기가 끝난 것이다.

```json
{
  "schema": "asset-studio/manifest@1",
  "export_id": "0194…", "created_at": "2026-12-25T09:00:00Z",
  "project": { "id": "0194…", "name": "Star Player" },
  "usage": "commercial",
  "items": [{
    "path": "character/투수.png",
    "asset_id": "0194…", "revision_id": "0194…",
    "blake3": "…", "sha256": "…", "size": 1234,
    "image": { "width": 128, "height": 128, "color_space": "srgb", "alpha": "straight" },
    "anchor": { "x": 64, "y": 116 },
    "waived_rules": [],
    "rights": { "state": "cleared", "license_ids": ["0194…"], "problems": [] }
  }],
  "notices": ["third-party-notices.txt"],
  "tools": [{ "kind": "asset-studio", "version": "0.1.0" }]
}
```

- SHA-256을 함께 넣는 이유는 BLAKE3 도구가 없는 환경에서도 검증할 수 있게 하기 위해서다. [verify_export.py](../scripts/verify_export.py)가 앱 코드 없이 다시 계산한다.
- `anchor`는 이미지 크기가 프리셋과 같을 때만 있고, 아니면 `null`이다.
- 비상업용으로 내보내면 `rights.problems`에 권리가 확인되지 않은 에셋과 빠진 항목이 남는다.
- 이미지는 sRGB 8비트 RGBA PNG로 나간다. 모델에서 잰 깊이와 노멀만 16비트 값 그대로(`"color_space": "linear"`) 나가고, 모델에서 그린 참고 그림에는 `"geometry": { "provenance": "rendered", "view": { … } }`가 있다. 소리는 OGG(Vorbis)만 나가고, `image` 대신 `"audio": { "duration_ms": 1200, "channels": 2, "sample_rate": 44100 }`이 있다.

### 7.4 좌표와 방향 규약

- 표준 좌표계는 glTF와 같다. 오른손, +Y 위, **대상은 +Z를 바라봄**, 단위 미터. 대상의 왼쪽은 +X다.
- 카메라 방위각은 +Z에서 +X 쪽으로 잰다. 0도=정면, 90도=대상의 왼쪽, 180도=뒤, 270도=대상의 오른쪽.
- 스프라이트 방향 이름은 **화면에서 대상이 바라보는 방향**이다.

| 이름 | S | SE | E | NE | N | NW | W | SW |
|---|---|---|---|---|---|---|---|---|
| 카메라 방위각 | 0 | 315 | 270 | 225 | 180 | 135 | 90 | 45 |

화면 오른쪽을 보는 캐릭터(E)는 오른쪽 몸이 보인다. 이 표는 벡터 계산으로 확인했다.
