# PixelLab·Retro Diffusion을 MCP로 쓰기

Claude Code나 Codex 같은 AI 도구에서 두 서비스를 직접 부르고, 만든 파일을 Asset Studio로 가져오는 방법이다. 2026-12-25에 공식 문서를 읽고 적었다. **실제로 연결하거나 그림을 만들어 보지는 않았다.**

## 먼저 알아둘 것

- **요금이 든다.** 이 방법은 앱을 거치지 않으므로, 앱의 견적과 승인이 적용되지 않는다. 앱은 얼마를 썼는지도 모른다. 비용을 앱에서 확인하며 만들려면 앱의 "그림 생성"을 쓴다.
- AI 도구가 한 번의 부탁에 여러 장을 만들 수 있다. 아래의 "비용 막기"를 먼저 설정한다.
- 키를 저장소의 파일, 대화, 명령에 직접 적지 않는다.

## Retro Diffusion

브라우저로 로그인하는 방식이라 키가 필요 없다. 연결은 [개발자 도구](https://retrodiffusion.ai/app/devtools)에서 언제든 끊을 수 있다.

Claude Code:

```powershell
claude mcp add --transport http --scope user retro-diffusion https://mcp.retrodiffusion.ai/mcp
```

Codex:

```powershell
codex mcp add retro-diffusion --url https://mcp.retrodiffusion.ai/mcp
```

처음 쓸 때 브라우저가 열린다. Claude Code에서 열리지 않으면 `/mcp`에서 로그인한다.

## PixelLab

키가 필요하다. [설정 페이지](https://www.pixellab.ai/mcp)에 로그인하면 키가 보인다. 키를 Windows 사용자 환경 변수에 넣고, AI 도구에는 변수의 이름만 적는다.

```powershell
[Environment]::SetEnvironmentVariable('PIXELLAB_API_KEY', (Read-Host 'PixelLab 키' -MaskInput), 'User')
```

넣은 뒤에는 터미널과 AI 도구를 다시 켠다. 환경 변수는 암호화되지 않고, 이 Windows 계정으로 실행하는 프로그램이 모두 읽을 수 있다. 그만 쓸 때는 값을 지우고 PixelLab에서도 키를 새로 만든다.

Claude Code. 작은따옴표를 그대로 써야 키 대신 변수의 이름이 저장된다:

```powershell
claude mcp add --transport http --scope user pixellab https://api.pixellab.ai/mcp --header 'Authorization: Bearer ${PIXELLAB_API_KEY}'
```

Codex. `~/.codex/config.toml`에 적는다:

```toml
[mcp_servers.pixellab]
url = "https://api.pixellab.ai/mcp"
bearer_token_env_var = "PIXELLAB_API_KEY"
default_tools_approval_mode = "prompt"
```

## 비용 막기

- **매번 묻게 둔다.** Claude Code는 처음 쓰는 도구마다 허락을 묻는다. 그림을 만드는 도구에는 "항상 허용"을 고르지 않는다. Codex는 위처럼 `default_tools_approval_mode = "prompt"`를 적는다. Retro Diffusion에도 같은 줄을 넣는다.
- **적은 금액만 충전한다.** Retro Diffusion은 미리 충전한 만큼만 쓴다. 자동 충전이 있으면 끈다.
- **부탁할 때 장수를 정한다.** 예: "한 장만 만들고, 만들기 전에 비용을 알려 줘."
- 대답이 오지 않아도 바로 다시 부탁하지 않는다. 서비스의 사용 내역에서 만들어졌는지 먼저 본다.

## 만든 파일을 가져오기

1. AI 도구에 "PNG로 `C:\Users\<이름>\Pictures\pixel` 폴더에 저장해 줘"처럼 저장할 곳을 정해 준다. 저장소 밖의 폴더가 좋다. Retro Diffusion의 결과는 24시간 뒤에 서비스에서 지워진다.
2. Asset Studio에서 "가져오기"를 누르고 파일이나 폴더를 고른다.
3. **PixelLab에서 만든 그림**이나 **Retro Diffusion에서 만든 그림**을 누르면 아래 칸이 채워진다. 모델이나 버전만 직접 적는다.

   | 칸 | 적을 것 | 예 |
   |---|---|---|
   | 얻은 방법 | AI 생성 | |
   | 서비스나 도구 이름 | 서비스 이름 | `Retro Diffusion` |
   | 모델이나 버전 | AI 도구가 부른 도구나 모델 이름 | `rd_pro__default (MCP)` |
   | 출처 주소 | 서비스 주소 | `https://retrodiffusion.ai` |

4. 가져온 뒤 에셋 화면의 "출처와 권리"에서 적은 내용을 확인한다.
5. 상업용으로 쓰려면 만든 날의 약관 사본을 증빙으로 연결한다.
   1. 브라우저에서 [Retro Diffusion 약관](https://retrodiffusion.ai/terms)이나 [PixelLab 약관](https://www.pixellab.ai/termsofservice)을 열고 `Ctrl+P`로 PDF를 저장한다.
   2. 에셋 화면의 "출처와 권리"에서 "고치기"를 누르고, "라이선스 추가"에서 "새 라이선스 입력"을 고른 뒤 "PixelLab 약관으로 채우기"를 누른다.
   3. "증빙 파일 고르기"로 PDF를 넣고 저장한다. 다음 그림부터는 목록에서 같은 라이선스를 고른다. 약관이 바뀌면 새로 등록한다.

프롬프트와 비용은 자동으로 기록되지 않는다. 남기려면 태그나 파일 이름에 적는다.

## 약관에서 확인한 것

2026-12-25 기준이고 법률 검토는 아니다. 자세한 내용은 [ADR-0014](adr/0014-pixel-services-api-mcp.md)에 있다.

- 두 곳 모두 만든 그림은 사용자의 것이고, 그 그림으로 AI를 학습시키는 것은 금지한다.
- Retro Diffusion은 환불받거나 결제를 취소하면 그 그림의 권리가 사라진다고 적었다. 무료로 만든 그림은 공개될 수 있다.
- PixelLab은 프로그램으로 쓰는 것을 공식 API로만 허용한다. MCP도 PixelLab이 공식으로 제공하는 방법이다.

## 출처

- [Retro Diffusion MCP 안내](https://github.com/Retro-Diffusion/retro-diffusion-mcp), [PixelLab MCP 설정](https://www.pixellab.ai/mcp), [PixelLab 도구 목록](https://api.pixellab.ai/mcp/docs)
- [Claude Code MCP 문서](https://code.claude.com/docs/en/mcp), [Codex MCP 문서](https://developers.openai.com/codex/mcp)
