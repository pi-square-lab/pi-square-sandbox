#requires -Version 7.0
param([Parameter(Mandatory)][ValidateSet('Check','CiBuild')][string]$Mode)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'qa-common.ps1')
if ($env:GITHUB_ACTIONS -cne 'true' -or !$env:RUNNER_TEMP -or $env:GITHUB_REPOSITORY -cne $qaRepository) {
    throw '仅供独立沙盒仓的 GitHub Actions 使用。'
}
$principal = [Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()
Write-Host "G0: runner elevated=$($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator))"
Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    if ($Mode -eq 'CiBuild') { Assert-QaDispatch (Get-QaSource).commit }
    & ./scripts/qa.test.ps1
    $env:CARGO_HOME = Join-Path $env:RUNNER_TEMP 'sandbox-cargo'
    $env:RUSTUP_HOME = Join-Path $env:RUNNER_TEMP 'sandbox-rustup'
    $env:RUSTUP_TOOLCHAIN = "1.99.1-$qaTarget"
    & rustup toolchain install $env:RUSTUP_TOOLCHAIN --profile minimal --no-self-update
    if ($LASTEXITCODE) { throw '固定 Rust 工具链准备失败。' }
    & cargo fetch --locked --target $qaTarget
    if ($LASTEXITCODE) { throw '锁定依赖准备失败。' }
    & ./scripts/qa.ps1 -Mode $Mode
} finally {
    Pop-Location
}
