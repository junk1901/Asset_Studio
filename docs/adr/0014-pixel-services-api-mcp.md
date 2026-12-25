# ADR-0014: PixelLab과 Retro Diffusion은 API와 MCP로 연결

- 날짜: 2026-12-25
- 상태: 승인. 사용자 결정: "PixelLab, Retro Diffusion 얘네는 API랑 MCP 넣을게". 아래의 역할 나누기는 제안이며 T2-13을 시작할 때 확정한다

## 배경

3D 생성 서비스는 웹 구독으로 쓰기로 했다([ADR-0013](0013-subscription-web-services.md)). 픽셀 아트 서비스는 한 장씩 자주 만들고 결과를 바로 규격에 맞춰야 해서 자동 연결의 이득이 크다.

## 결정

| 방법 | 쓰는 곳 | 비용 통제 |
|---|---|---|
| API | 앱 안에서 생성. 결과가 바로 리비전이 되고 프롬프트, 모델, 비용이 기록된다 | 앱이 견적을 보여 주고 건별로 승인받는다. 보류했던 T3B-07(견적·승인·키·중복 방지)을 되살려 먼저 만든다 |
| MCP | Claude Code나 Codex 같은 AI 도구가 서비스의 공식 MCP 서버를 직접 쓴다. 만든 파일은 앱의 가져오기로 등록한다 | 앱을 거치지 않으므로 앱이 막거나 기록할 수 없다. 서비스 쪽 한도와 AI 도구의 승인 설정으로 통제한다 |

앱 안에 MCP 클라이언트를 넣지는 않는다. 앱에는 도구를 고르는 AI가 없어 API와 하는 일이 같고 비용 견적과 중복 방지만 어려워진다.

키는 앱에서는 Windows 자격 증명에만 둔다. MCP용 키는 각 AI 도구의 설정에 사용자가 직접 넣고 저장소에 커밋하지 않는다.

## 조사한 것 (2026-12-25, 웹 검색. 실제 호출은 하지 않음)

| 항목 | PixelLab | Retro Diffusion |
|---|---|---|
| API | [공식 API 안내](https://pixellab.ai/pixellab-api). `POST /v2/create-image-pixflux` 확인 | [공식 예제](https://github.com/Retro-Diffusion/api-examples). `/v1/inferences` |
| MCP | `https://api.pixellab.ai/mcp`, Bearer 키 ([목록 사이트](https://mcpservers.org/servers/pixellab-code/pixellab-mcp) 기준) | `https://mcp.retrodiffusion.ai/mcp`, Bearer 키 |
| 견적 | 확인 못 함 | `check_cost`로 무료 견적 가능 |
| 가격 | 확인 못 함 | 선불. 정확한 표는 확인 못 함 |
| 약관 | [약관](https://www.pixellab.ai/termsofservice): 만든 내용의 소유권은 사용자에게 있음. 결과로 자체 모델을 학습하는 것은 제한. 상업 이용 문구는 전체를 다시 읽어야 함 | 공식 약관을 찾지 못함 |

## 결과와 주의점

- 되살림: REQ-M18-04~06, T3B-07, AC-21, AC-27. 3B단계가 아니라 2단계에서 한다.
- 추가: REQ-M18-11, REQ-M18-12, T2-13~T2-15.
- 결과도 가짜 도트일 수 있으므로 격자 정렬(T2-03)과 팔레트 변환을 그대로 거친다.
- 시작 전에 가격, 약관, 요청 한도를 공식 문서로 확인하고 시험 예산을 승인받는다. 유료 호출은 그 전까지 하지 않는다.
