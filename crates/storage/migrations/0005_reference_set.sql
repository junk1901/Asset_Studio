-- 같은 대상을 여러 방향에서 본 그림의 묶음. 3D 모델을 만들 때 쓴다.
CREATE TABLE reference_set (
  id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES project(id), name TEXT NOT NULL,
  created_at INTEGER NOT NULL, deleted_at INTEGER
) STRICT;
CREATE INDEX reference_set_project_ix ON reference_set(project_id, id);

-- 방향마다 그림 하나. 원본과 다듬은 그림의 연결은 `revision.parent_id`에 있다.
CREATE TABLE reference_view (
  set_id TEXT NOT NULL REFERENCES reference_set(id),
  azimuth_deg REAL NOT NULL CHECK (azimuth_deg >= 0 AND azimuth_deg < 360),
  revision_id TEXT NOT NULL REFERENCES revision(id),
  PRIMARY KEY (set_id, azimuth_deg)
) STRICT, WITHOUT ROWID;

PRAGMA user_version = 5;
