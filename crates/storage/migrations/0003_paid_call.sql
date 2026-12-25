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
