# Build / test / package study-assistant-rs (Rust core of the two auto-study userscripts).
# Usage:  pwsh -NoProfile -File .\build.ps1
#         pwsh -NoProfile -File .\build.ps1 -Node "D:\tools\node24\node-v24.21.0-win-x64\node.exe"
param(
  [string]$Node = "node"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

$cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
if (Test-Path $cargoBin) { $env:PATH = "$cargoBin;$env:PATH" }
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
  throw "cargo not found. Install Rust: https://rustup.rs (then: rustup target add wasm32-unknown-unknown)"
}
# crates.io / rustup go direct on this machine; an idle local proxy would make cargo hang.
Remove-Item Env:\HTTP_PROXY, Env:\HTTPS_PROXY, Env:\ALL_PROXY, Env:\http_proxy, Env:\https_proxy -ErrorAction SilentlyContinue
$env:NO_PROXY = "*"

Write-Host "==> cargo test -p study-core"
cargo test -p study-core --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> cargo build -p study-wasm (wasm32-unknown-unknown)"
cargo build --release -p study-wasm --target wasm32-unknown-unknown
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> cargo build -p study-cli"
cargo build --release -p study-cli
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

New-Item -ItemType Directory -Force -Path (Join-Path $root "dist") | Out-Null
Copy-Item (Join-Path $root "target\wasm32-unknown-unknown\release\study_core_wasm.wasm") (Join-Path $root "dist\study_core_wasm.wasm") -Force
Copy-Item (Join-Path $root "target\release\study-core.exe") (Join-Path $root "dist\study-core.exe") -Force
Copy-Item (Join-Path $root "js\study-core.js") (Join-Path $root "dist\study-core.js") -Force

Write-Host "==> embed wasm -> dist/study-core.embedded.js"
& $Node (Join-Path $root "tools\embed.cjs")
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> wasm parity tests"
& $Node (Join-Path $root "tests\wasm-parity.cjs")
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> done. dist/"
Get-ChildItem (Join-Path $root "dist") | Select-Object Name, Length | Format-Table -AutoSize
