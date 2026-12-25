# 리뷰어와 개발자가 쓰는 단일 점검 명령. 하나라도 실패하면 0이 아닌 코드로 끝난다.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$ui = Join-Path $PWD 'apps/desktop'

# 서로 무관한 단계를 동시에 돌리고, 끝나면 출력을 단계별로 보여 준다.
function Invoke-Steps([System.Collections.Specialized.OrderedDictionary]$Steps) {
    $jobs = foreach ($name in $Steps.Keys) {
        Start-ThreadJob -Name $name -ArgumentList $PWD.Path, $Steps[$name].ToString() -ScriptBlock {
            param($root, $body)
            Set-Location $root
            $global:LASTEXITCODE = 0
            & ([scriptblock]::Create($body)) 2>&1 | ForEach-Object { "$_" }
            if ($LASTEXITCODE -ne 0) { throw "종료 코드 $LASTEXITCODE" }
        }
    }
    $failed = @()
    foreach ($job in $jobs) {
        Wait-Job $job | Out-Null
        Write-Host "== $($job.Name)" -ForegroundColor Cyan
        Receive-Job $job -ErrorAction SilentlyContinue | Out-Host
        if ($job.State -ne 'Completed') { $failed += $job.Name }
    }
    $jobs | Remove-Job -Force
    if ($failed) { Write-Host "실패: $($failed -join ', ')" -ForegroundColor Red; exit 1 }
}

if (-not (Test-Path "$ui/node_modules")) {
    Invoke-Steps ([ordered]@{ 'npm ci' = { npm --prefix apps/desktop ci --no-audit --no-fund } })
}
# UI를 먼저 빌드한다. Tauri 크레이트가 컴파일할 때 dist 폴더를 읽는다.
Invoke-Steps ([ordered]@{
    'cargo fmt' = { cargo fmt --all -- --check }
    'ui build'  = { npm --prefix apps/desktop run build }
})
# clippy와 test는 서로 기다리지 않도록 빌드 폴더를 나누고 CPU를 반씩 쓴다.
$env:CARGO_BUILD_JOBS = [Math]::Max(1, [Environment]::ProcessorCount / 2)
Invoke-Steps ([ordered]@{
    'cargo clippy' = { cargo clippy --workspace --all-targets --locked --target-dir target/clippy -- -D warnings }
    'cargo test'   = { cargo test --workspace --locked }
    'cargo deny'   = { cargo deny check }
    'lint'         = { npm --prefix apps/desktop run lint }
    'ui test'      = { npm --prefix apps/desktop test }
})
# cargo test가 만든 TypeScript 타입이 커밋된 파일과 같은지 확인한다.
Invoke-Steps ([ordered]@{
    'typecheck'          = { npm --prefix apps/desktop run typecheck }
    'bindings up to date' = {
        $diff = git status --porcelain -- apps/desktop/src/bindings
        if ($diff) { $diff; $global:LASTEXITCODE = 1 }
    }
})
Write-Host '모든 점검 통과' -ForegroundColor Green
