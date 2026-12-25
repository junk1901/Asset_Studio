# ADR-0003: SQLite와 rusqlite, user_version 마이그레이션

- 날짜: 2026-12-25
- 상태: 승인

## 배경

로컬 단일 사용자 앱이다. 쓰기는 직렬화해도 충분하다. `rusqlite_migration 2.9.0`은 `rusqlite 0.44.0`과 의존성이 충돌했다.

## 결정

rusqlite(bundled)를 쓰고 WAL과 STRICT 테이블을 사용한다. 쓰기 스레드는 하나다. SQL 파일을 순서대로 적용하고 `PRAGMA user_version`에 번호를 남긴다. 한글 검색은 `LIKE`를 쓴다.

## 검토한 대안

- sqlx: 비동기 풀과 컴파일 때 DB 검사의 이점이 이 구조에서 작다.
- FTS5 trigram: 2글자 검색어를 찾지 못한다(실측).
- 파일 기반 JSON: 참조 무결성과 복구를 직접 만들어야 한다.

## 결과와 주의점

SQL 오타는 컴파일이 아니라 테스트에서 드러난다. 모든 쿼리를 통합 테스트로 지나가게 한다.
