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

## 조사한 것 (2026-12-25, 공식 문서와 약관. 실제 호출은 하지 않음)

| 항목 | PixelLab | Retro Diffusion |
|---|---|---|
| API | `https://api.pixellab.ai/v2`, `Authorization: Bearer`. [문서](https://www.pixellab.ai/llms.txt) | `https://api.retrodiffusion.ai/v2`, `X-RD-Token`. [문서](https://github.com/Retro-Diffusion/api-examples) |
| MCP | `https://api.pixellab.ai/mcp`, Bearer 키. [설정](https://www.pixellab.ai/mcp) | `https://mcp.retrodiffusion.ai/mcp`, 브라우저 로그인 또는 키. [안내](https://github.com/Retro-Diffusion/retro-diffusion-mcp) |
| 견적 | 일반 생성에는 없음. API 안내의 가격표뿐이다 | `check_cost: true`가 무료로 금액과 잔액을 알려 준다 |
| 중복 방지 | 없음 | `Idempotency-Key`. 같은 이름과 내용이면 요금을 다시 받지 않고 처음 작업을 돌려준다 |
| 가격 | 장당 약 0.008~0.013달러(pixflux). 구독 중이면 구독 횟수를 먼저 쓴다 | 장당 Fast 0.03, Lite 0.05, Plus 0.06, Core 0.10, Pro 0.18(256픽셀까지)·0.26달러. 미리 충전 |
| 결과 보관 | 문서에서 찾지 못함 | 24시간 |
| 소유권 | 사용자. 상업 이용 가능 | 사용자. 환불받거나 결제를 취소하면 권리가 사라진다 |
| 제한 | 결과로 AI 학습 금지. 공식 API는 "vibe coding과 게임 안 실시간 생성"용이고 다른 용도는 문의하라고 적었다 | 결과로 AI 학습 금지. 무료로 만든 그림은 공개될 수 있고, 입력과 결과를 익명으로 바꿔 학습에 쓸 수 있다 |
| 약관 | [2026-10-30판](https://www.pixellab.ai/termsofservice) | [2026-12-22판](https://retrodiffusion.ai/terms) |

개인용 도구인 이 앱에서 PixelLab API를 쓰는 것이 허용된 용도인지는 문구가 분명하지 않다. 쓰기 전에 PixelLab에 물어보는 것이 안전하다. 약관을 읽은 내용이며 법률 검토는 아니다.

## 결과와 주의점

- 되살림: REQ-M18-04~06, T3B-07, AC-21, AC-27. 3B단계가 아니라 2단계에서 한다.
- 추가: REQ-M18-11, REQ-M18-12, T2-13~T2-15.
- 결과도 가짜 도트일 수 있으므로 격자 정렬(T2-03)과 팔레트 변환을 그대로 거친다.
- MCP 연결 방법은 [mcp-pixel-services.md](../mcp-pixel-services.md)에 있다.
- 시작 전에 시험 예산을 승인받는다. 유료 호출은 그 전까지 하지 않는다.
