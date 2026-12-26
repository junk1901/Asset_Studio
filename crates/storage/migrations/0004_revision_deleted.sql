-- 결과 하나만 지운다. 행과 파일은 그대로 두고 화면에서만 뺀다.
ALTER TABLE revision ADD COLUMN deleted_at INTEGER;

PRAGMA user_version = 4;
