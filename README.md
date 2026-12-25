# Asset Studio

게임 에셋을 만들고 변환하고 관리하는 개인용 Windows 데스크톱 앱입니다. Rust와 Tauri 2로 만들며 모든 데이터는 로컬에 저장합니다.

- 현재 상태: 1단계(PNG 가져오기 → 도트 변환 → 승인 → 내보내기) 완료. 2단계(대량 처리와 픽셀 품질) 코드 완료. 유료 생성 서비스는 실물로 아직 확인하지 않음
- 검증 결과: [1단계](docs/verification/phase1.md) · [2단계](docs/verification/phase2.md) · [3단계](docs/verification/phase3.md) · [5단계](docs/verification/phase5.md)
- [구현 계획](docs/implementation-plan.md) · [아키텍처](docs/architecture.md) · [기능 명세](docs/feature-specification.md) · [수용 기준](docs/acceptance.md) · [ADR](docs/adr/README.md)
- [PixelLab·Retro Diffusion을 MCP로 쓰기](docs/mcp-pixel-services.md)

## 개발

필요한 것: Rust(버전은 `rust-toolchain.toml`), Node 24, VS Build Tools 2022, `cargo install cargo-deny --locked`

```powershell
./scripts/check.ps1
```
