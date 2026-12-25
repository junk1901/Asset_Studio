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
