# 리뷰어와 개발자가 쓰는 단일 점검 명령. 하나라도 실패하면 0이 아닌 코드로 끝난다.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

function Invoke-Step([string]$Name, [scriptblock]$Body) {
    Write-Host "== $Name" -ForegroundColor Cyan
    & $Body
    if ($LASTEXITCODE -ne 0) { Write-Host "실패: $Name" -ForegroundColor Red; exit 1 }
}

# UI를 먼저 빌드한다. Tauri 크레이트가 컴파일할 때 dist 폴더를 읽는다.
Push-Location apps/desktop
if (-not (Test-Path node_modules)) { Invoke-Step 'npm ci' { npm ci --no-audit --no-fund } }
Invoke-Step 'ui build' { npm run build }
Pop-Location

Invoke-Step 'cargo fmt' { cargo fmt --all -- --check }
Invoke-Step 'cargo clippy' { cargo clippy --workspace --all-targets --locked -- -D warnings }
Invoke-Step 'cargo test' { cargo test --workspace --locked }
Invoke-Step 'cargo deny' { cargo deny check }

# cargo test가 만든 TypeScript 타입이 커밋된 파일과 같은지 확인한다.
Invoke-Step 'bindings up to date' {
    $diff = git status --porcelain -- apps/desktop/src/bindings
    if ($diff) { Write-Host $diff; $global:LASTEXITCODE = 1 } else { $global:LASTEXITCODE = 0 }
}

Push-Location apps/desktop
Invoke-Step 'typecheck' { npm run typecheck }
Invoke-Step 'lint' { npm run lint }
Invoke-Step 'ui test' { npm test }
Pop-Location
Write-Host '모든 점검 통과' -ForegroundColor Green
