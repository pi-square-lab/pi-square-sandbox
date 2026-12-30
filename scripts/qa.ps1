# Modified for pi-square: local QA only. No tag, release, signing or upload.
#requires -Version 7.0
param([switch]$Staged)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (!$IsWindows -or [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture -ne 'X64') {
    throw '需要 Windows x64。'
}
$principal = [Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()
if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw '请使用非提权测试用户。' }
Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    function SourceTree {
        $changes = git status --porcelain --untracked-files=normal
        if ($LASTEXITCODE -or ($changes -and !$Staged) -or ($changes | Where-Object { $_[1] -ne ' ' })) {
            throw '工作树不干净；仅 -Staged 允许全部已暂存的本地候选。'
        }
        $tree = git write-tree
        if ($LASTEXITCODE -or $tree -cnotmatch '^[a-f0-9]{40}$') { throw '无法确认源码树。' }
        return $tree
    }
    $sourceTree = SourceTree
    $commit = $null
    if (!$Staged) {
        $commit = git rev-parse HEAD
        if ($LASTEXITCODE -or $commit -cnotmatch '^[a-f0-9]{40}$') { throw '无法确认源码提交。' }
    }
    $compiler = rustc -vV
    if ($LASTEXITCODE -or $compiler -cnotcontains 'host: x86_64-pc-windows-msvc') { throw '需要 x64 MSVC 工具链。' }
    $target = Join-Path $PWD 'target'
    $common = @('--locked','--offline','--target-dir',$target,'-p','codex-windows-sandbox')
    $bins = @('pi-square-windows-sandbox-host','pi-square-windows-sandbox-setup','pi-square-command-runner')
    $checks = @('product_state::','setup::tests::','rejects_foreign_sandbox_accounts_at_the_same_schema_version',
        'setup_provisioning::tests::payload_', 'runtime_paths_include_desktop_parent','primary_runtime_path_does_not_depend',
        'service_identity::tests::','wrapper::tests::','environment_transport::tests::','elevated::ipc_framed::tests::',
        'no_reparse_dir::tests::','wfp::tests::','helper_materialization::','identity::tests::','resolved_permissions::tests::',
        'desktop::tests::private_desktop_rejects','cmd_script::tests::')
    & cargo test @common --lib -- @checks --test-threads=1
    if ($LASTEXITCODE) { throw '定向合同测试失败。' }
    # 集成测试的 CARGO_BIN_EXE 绑定本次 Release 构建，不能在测试后重建另一份程序。
    & cargo test @common --release --test helper_manifest --test pi_square_contract --test restricted_command -- --test-threads=1
    if ($LASTEXITCODE) { throw '非提权程序实测失败。' }
    if ((SourceTree) -cne $sourceTree) { throw '构建期间源码已改变。' }
    $out = Join-Path $target ('qa-' + $sourceTree.Substring(0,12))
    $null = New-Item -ItemType Directory -Path $out
    $stage = (New-Item -ItemType Directory -Path (Join-Path $out 'stage')).FullName
    $entries = foreach ($bin in $bins) {
        $name = "$bin.exe"
        $source = Get-Item -LiteralPath (Join-Path $target "release/$name")
        # Cargo 在 release 与 release/deps 之间共享硬链接。先复制字节，再检查交付目标。
        if (!$source.Length -or ($source.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "程序缺失或被重定向：$name" }
        $dest = Join-Path $stage $name
        [IO.File]::Copy($source.FullName, $dest, $false)
        if ((Get-Item -LiteralPath $dest).LinkType -or (Get-FileHash -LiteralPath $source.FullName).Hash -cne (Get-FileHash -LiteralPath $dest).Hash) {
            throw "程序不是独立副本或内容已改变：$name"
        }
        [ordered]@{ name=$name; bytes=$source.Length; sha256=(Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash.ToLowerInvariant() }
    }
    $json = & (Join-Path $stage 'pi-square-windows-sandbox-host.exe') --capabilities --json
    if ($LASTEXITCODE) { throw '被动探针失败。' }
    $caps = $json | ConvertFrom-Json
    if ($caps.product -cne 'pi-square' -or $caps.probe -cne 'passive' -or $caps.version -ne 1 -or $caps.limitedReasons.Count) { throw '能力声明不匹配。' }
    foreach ($key in 'fullSandbox','explicitRoots','denyRead','denyWrite','tempRoot','networkIsolation','jobObjectKillTree','clearEnv') {
        if ($caps.$key -isnot [bool] -or !$caps.$key) { throw "缺少能力声明：$key" }
    }
    $manifest = [ordered]@{
        schemaVersion=1; product='pi-square'; commit=$commit; sourceTree=$sourceTree
        target='x86_64-pc-windows-msvc'; rustc=$compiler[0]
        gate='G0'; signed=$false; fullSandboxVerified=$false; capabilities=$caps; binaries=$entries
    }
    $manifest | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $stage 'manifest.json') -Encoding utf8NoBOM
    Copy-Item -LiteralPath 'LICENSE','NOTICE','README.md' -Destination $stage
    $zip = Join-Path $out 'pi-square-windows-sandbox-x86_64-pc-windows-msvc-qa.zip'
    [IO.Compression.ZipFile]::CreateFromDirectory($stage, $zip)
    $digest = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    "$digest  $([IO.Path]::GetFileName($zip))" | Set-Content -LiteralPath "$zip.sha256" -Encoding ascii
    Write-Output "G0: $zip SHA256=$digest"
} finally {
    Pop-Location
}
