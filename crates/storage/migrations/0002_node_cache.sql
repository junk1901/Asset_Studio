-- 노드 캐시: 직접 만든 성공 결과를 캐시 키로 찾는다.
CREATE INDEX node_run_cache_ix ON node_run(cache_key) WHERE state = 'succeeded' AND reused_from IS NULL;

PRAGMA user_version = 2;
