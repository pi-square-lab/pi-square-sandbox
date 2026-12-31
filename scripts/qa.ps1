# Modified for pi-square: G0 only. No tag, release, signing or upload.
#requires -Version 7.0
param([ValidateSet('Local','Check','CiBuild')][string]$Mode='Local', [switch]$Staged)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'qa-common.ps1')
if (!$IsWindows -or [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture -ne 'X64') { throw '需要 Windows x64。' }
$principal = [Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()
$elevated = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
Write-Host "G0: mode=$Mode elevated=$elevated"
if ($Mode -eq 'Local' -and ($elevated -or $env:GITHUB_ACTIONS)) { throw '本地 QA 需要非提权的本地测试用户。' }
if ($Staged -and $Mode -ne 'Local') { throw '-Staged 仅允许本地诊断。' }
Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    $source = Get-QaSource -Staged:$Staged
    if ($Mode -eq 'CiBuild') { Assert-QaDispatch $source.commit }
    $compiler = rustc -vV
    if ($LASTEXITCODE -or $compiler -cnotcontains "host: $qaTarget" -or $compiler -cnotcontains 'release: 1.99.1') {
        throw '需要 Rust 1.99.1 x64 MSVC 工具链。'
    }
    $metadata = & cargo metadata --format-version 1 --no-deps --locked --offline
    if ($LASTEXITCODE) { throw '无法读取锁定依赖元数据。' }
    $crate = @((ConvertFrom-Json $metadata).packages | Where-Object name -CEQ 'codex-windows-sandbox')
    if ($crate.Count -ne 1 -or $crate[0].version -cnotmatch '^\d+\.\d+\.\d+$') { throw '无法确认沙盒版本。' }
    if ($Mode -eq 'CiBuild') { Assert-QaDispatch $source.commit $crate[0].version }
    $target = Join-Path $PWD 'target'
    if ((Test-Path -LiteralPath $target) -and (Get-Item -LiteralPath $target).LinkType) { throw '目标目录不得为链接。' }
    $out = Join-Path $target ('qa-' + $source.sourceTree.Substring(0,12))
    if ($Mode -ne 'Check' -and (Test-Path -LiteralPath $out)) { throw '已有本次源码树的输出，拒绝覆盖。' }
    if ($env:CARGO_BUILD_TARGET) { throw '不允许覆盖本机编译目标。' }
    $common = @('--locked','--offline','--target-dir',$target,'-p','codex-windows-sandbox')
    $checks = @('product_state::','setup::tests::','rejects_foreign_sandbox_accounts_at_the_same_schema_version',
        'setup_provisioning::tests::payload_', 'runtime_paths_include_desktop_parent','primary_runtime_path_does_not_depend',
        'service_identity::tests::','wrapper::tests::','environment_transport::tests::','elevated::ipc_framed::tests::',
        'no_reparse_dir::tests::','wfp::tests::','helper_materialization::','identity::tests::','resolved_permissions::tests::',
        'desktop::tests::private_desktop_rejects','cmd_script::tests::')
    $verification = [ordered]@{
        contracts='not_run'; release='not_run'; passive='not_run'; fullSandbox='not_run'
        reason='完整账户后端及系统网络隔离须在获准的可还原 Windows 客体中另行验证。'
    }
    if ($elevated) {
        & cargo test @common --lib --no-run
        if ($LASTEXITCODE) { throw '合同测试编译失败。' }
        Write-Warning '提权上下文只编译和静态检查，原生测试未执行，不生成候选。'
    } else {
        Invoke-QaTests ($common + @('--lib','--') + $checks + '--test-threads=1') 1 100
        $verification.contracts = 'passed'
    }
    if ($Mode -eq 'Check') {
        Assert-QaSource $source (Get-QaSource)
        Write-Host "G0: contracts=$($verification.contracts); release=not_run; passive=not_run; check only"
        return
    }

    # 先编译集成测试绑定的三程序，测试前后核对同一批字节，禁止另行重建再封装。
    $release = $common + @('--release','--test','helper_manifest','--test','pi_square_contract','--test','restricted_command')
    & cargo test @release --no-run
    if ($LASTEXITCODE) { throw 'Release 程序或测试编译失败。' }
    $releaseDir = Join-Path $target 'release'
    $entries = @(foreach ($name in $qaNames) { Get-QaBinary (Join-Path $releaseDir $name) })
    if ($elevated) {
        Assert-QaSource $source (Get-QaSource)
        Write-Host 'G0: x64 PE checked; contracts=not_run; release=not_run; passive=not_run; diagnostic only'
        if ($env:GITHUB_EVENT_NAME -cne 'push') { return }
        $null = New-Item -ItemType Directory -Path $out
        $pending = Write-QaDiagnostic $releaseDir $source $crate[0].version $compiler[0] $entries $out
        $outputName = 'diagnostic'
    } else {
        Invoke-QaTests ($release + @('--','--test-threads=1')) 3 6
        Assert-QaCopies $releaseDir $entries -CargoOutput
        $verification.release = 'passed'
        Assert-QaSource $source (Get-QaSource -Staged:$Staged)
        $null = New-Item -ItemType Directory -Path $out
        $stage = (New-Item -ItemType Directory -Path (Join-Path $out 'stage')).FullName
        foreach ($name in $qaNames) { [IO.File]::Copy((Join-Path $releaseDir $name), (Join-Path $stage $name), $false) }
        Assert-QaCopies $stage $entries
        $json = & (Join-Path $stage $qaNames[0]) --capabilities --json
        if ($LASTEXITCODE) { throw '被动探针失败。' }
        $caps = $json | ConvertFrom-Json
        Assert-QaCapabilities $caps
        $verification.passive = 'passed'
        $pending = Write-QaArchive $stage $source $crate[0].version $compiler[0] $entries $caps $verification
        $outputName = 'archive'
    }
    Assert-QaSource $source (Get-QaSource -Staged:$Staged)
    $digest = (Get-FileHash -LiteralPath $pending -Algorithm SHA256).Hash.ToLowerInvariant()
    $zip = Join-Path $out ([IO.Path]::GetFileNameWithoutExtension($pending))
    "$digest  $([IO.Path]::GetFileName($zip))" | Set-Content -LiteralPath "$zip.sha256" -Encoding ascii
    [IO.File]::Move($pending, $zip)
    Write-Host "G0: $zip SHA256=$digest"
    if ($Mode -eq 'CiBuild') { "$outputName=$zip" >> $env:GITHUB_OUTPUT }
} finally {
    Pop-Location
}
