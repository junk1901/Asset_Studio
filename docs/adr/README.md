# 설계 결정 기록 (ADR)

중요한 결정과 버린 대안을 남긴다. 상태가 "제안"인 항목은 사용자 승인 뒤 "승인"으로 바꾼다.

| 번호 | 결정 | 상태 |
|---|---|---|
| [0001](0001-modular-monolith.md) | Tauri 2 단일 앱과 모듈형 모놀리스 | 확정(Tauri 2·Rust) + 승인(크레이트 구성) |
| [0002](0002-frontend-stack.md) | React 19 + TypeScript 7 + Vite 8 + Biome | 승인 |
| [0003](0003-sqlite-rusqlite.md) | SQLite와 rusqlite, user_version 마이그레이션 | 승인 |
| [0004](0004-content-addressed-store.md) | 내용 해시 기반 저장소와 복구 저널 | 승인 |
| [0005](0005-immutable-revisions.md) | 추가만 가능한 리비전과 단일 레시피 형식 | 승인 |
| [0006](0006-pixel-algorithms-in-rust.md) | 픽셀 알고리즘을 Rust로 이식 | 승인 |
| [0007](0007-onnx-cpu-first.md) | ONNX Runtime CPU 우선 | 승인 |
| [0008](0008-blender-job-adapter.md) | Blender는 job.json과 고정 스크립트로 실행 | 제안, D-08 결정 필요 |
| [0009](0009-no-custom-3d-engine.md) | 자체 3D 엔진과 wgpu 렌더러를 만들지 않음 | 승인 |
| [0010](0010-geometry-map-provenance.md) | 깊이·노멀 맵을 만든 방법으로 구분 | 승인 |
| [0011](0011-provider-capability-guard.md) | 공급자 규격 선언과 과금 보호 | 승인. 적용 범위는 0013, 0014 참고 |
| [0012](0012-merge-3d-extension.md) | 추가 3D 기능을 기존 모듈에 통합하고 단계를 나눔 | 승인 |
| [0013](0013-subscription-web-services.md) | 3D 생성 서비스는 웹 구독으로 쓰고 API는 연결하지 않음 | 제안, D-11에서 확정 |
| [0014](0014-pixel-services-api-mcp.md) | PixelLab과 Retro Diffusion은 API와 MCP로 연결 | 승인 |
