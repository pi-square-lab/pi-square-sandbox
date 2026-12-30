#requires -Version 7.0
$qaTarget = 'x86_64-pc-windows-msvc'
$qaRepository = 'pi-square-lab/pi-square-sandbox'
$qaNames = @('pi-square-windows-sandbox-host.exe','pi-square-windows-sandbox-setup.exe','pi-square-command-runner.exe')

function Get-QaSource([switch]$Staged) {
    $changes = git --no-optional-locks status --porcelain --untracked-files=normal
    if ($LASTEXITCODE -or ($changes -and !$Staged) -or ($changes | Where-Object { $_[1] -ne ' ' })) {
        throw '工作树不干净；仅 -Staged 允许全部已暂存的本地候选。'
    }
    $commit = $null
    if ($Staged) {
        $tree = git write-tree
    } else {
        $commit = git rev-parse --verify HEAD
        if ($LASTEXITCODE -or $commit -cnotmatch '^[a-f0-9]{40}$') { throw '无法确认源码提交。' }
        $tree = git rev-parse --verify "$commit^{tree}"
    }
    if ($LASTEXITCODE -or $tree -cnotmatch '^[a-f0-9]{40}$') { throw '无法确认源码树。' }
    return @{ commit=$commit; sourceTree=$tree }
}

function Assert-QaSource($Before, $After) {
    if ($Before.commit -cne $After.commit -or $Before.sourceTree -cne $After.sourceTree) {
        throw '构建期间源码提交或树已改变。'
    }
}

function Assert-QaDispatch($Commit) {
    if ($env:GITHUB_REPOSITORY -cne $qaRepository -or $env:GITHUB_EVENT_NAME -cne 'workflow_dispatch' -or
        $env:GITHUB_REF -cne 'refs/heads/main' -or $Commit -cnotmatch '^[a-f0-9]{40}$' -or
        $env:GITHUB_SHA -cne $Commit -or $env:QA_COMMIT -cne $Commit) {
        throw '手动构建要求独立仓 main、指定完整提交和检出提交一致。'
    }
}

function Assert-QaResults([string[]]$Lines, [int]$Groups, [int]$Minimum) {
    # Cargo 在没有命中测试时也返回 0；所有目标必须有实际执行且未忽略的测试。
    $summaries = @($Lines -cmatch '^test result: ok\. [1-9][0-9]* passed; 0 failed; 0 ignored;')
    $count = 0
    foreach ($line in $summaries) { $count += [int]($line.Split(' ')[3]) }
    if ($summaries.Count -ne $Groups -or $count -lt $Minimum) { throw '原生测试组缺失或通过数不足。' }
}

function Invoke-QaTests([string[]]$Arguments, [int]$Groups, [int]$Minimum) {
    $lines = & cargo test @Arguments --color never  # 调用方在 -- 之后传入 libtest 参数
    $lines | Out-Host
    if ($LASTEXITCODE) { throw '原生 QA 测试失败。' }
    Assert-QaResults $lines $Groups $Minimum
}

function Get-QaBinary($Path) {
    $file = Get-Item -LiteralPath $Path
    if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw '程序不是实体文件。' }
    $stream = [IO.BinaryReader]::new($file.OpenRead())
    try {
        if ($stream.ReadUInt16() -ne 0x5a4d) { throw '程序缺少 MZ 文件头。' }
        $stream.BaseStream.Position = 0x3c
        $stream.BaseStream.Position = $stream.ReadUInt32()
        if ($stream.ReadUInt32() -ne 0x4550 -or $stream.ReadUInt16() -ne 0x8664) { throw '需要 x64 PE 程序。' }
    } finally { $stream.Dispose() }
    if ((Get-AuthenticodeSignature -LiteralPath $Path).Status -ne 'NotSigned') { throw 'G0 仅接受系统确认的未签名程序。' }
    return [ordered]@{ name=$file.Name; bytes=$file.Length; sha256=(Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() }
}

function Assert-QaCapabilities($Caps) {
    if ($Caps.product -cne 'pi-square' -or $Caps.probe -cne 'passive' -or $Caps.version -isnot [long] -or
        $Caps.version -ne 1 -or $Caps.limitedReasons -isnot [array] -or $Caps.limitedReasons.Count) { throw '能力声明不匹配。' }
    foreach ($key in 'fullSandbox','explicitRoots','denyRead','denyWrite','tempRoot','networkIsolation','jobObjectKillTree','clearEnv') {
        if ($Caps.$key -isnot [bool] -or !$Caps.$key) { throw "缺少能力声明：$key" }
    }
}

function Assert-QaCopies($Directory, $Entries, [switch]$CargoOutput) {
    foreach ($item in $Entries) {
        $file = Get-Item -LiteralPath (Join-Path $Directory $item.name)
        # Cargo 的 release 与 deps 允许硬链接，但暂存的交付副本不允许。
        if (($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or (!$CargoOutput -and $file.LinkType) -or
            $file.Length -ne $item.bytes -or (Get-FileHash -LiteralPath $file.FullName).Hash -ne $item.sha256) {
            throw "程序不是独立副本或内容已改变：$($item.name)"
        }
    }
}

function Write-QaArchive($Stage, $Source, $Version, $Compiler, $Entries, $Caps, $Verification) {
    if ($Verification.contracts -cne 'passed' -or $Verification.release -cne 'passed' -or $Verification.passive -cne 'passed' -or
        $Verification.fullSandbox -cne 'not_run' -or [string]::IsNullOrWhiteSpace($Verification.reason)) { throw '缺少必需的 G0 验证结果。' }
    if ($Entries.Count -ne 3 -or ($Entries.name -join ',') -cne ($qaNames -join ',')) { throw '沙盒三件套不完整。' }
    Assert-QaCapabilities $Caps
    Assert-QaCopies $Stage $Entries
    $manifest = [ordered]@{
        schemaVersion=2; product='pi-square'; repository=$qaRepository; version=$Version
        commit=$Source.commit; sourceTree=$Source.sourceTree; target=$qaTarget; rustc=$Compiler
        gate='G0'; signed=$false; fullSandboxVerified=$false; capabilities=$Caps; binaries=$Entries
        verification=$Verification
    }
    $manifest | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $Stage 'manifest.json') -Encoding utf8NoBOM
    $zip = Join-Path (Split-Path $Stage -Parent) "pi-square-windows-sandbox-$qaTarget-qa.zip.partial"
    $archive = [IO.Compression.ZipFile]::Open($zip, [IO.Compression.ZipArchiveMode]::Create)
    try {
        # 只封装明列文件，不收集暂存目录中的其它内容。
        foreach ($name in $qaNames + @('manifest.json','LICENSE','NOTICE','README.md')) {
            $path = if ($name -in $qaNames -or $name -eq 'manifest.json') { Join-Path $Stage $name } else { Join-Path $PWD $name }
            $file = Get-Item -LiteralPath $path
            if (!$file.Length -or $file.LinkType) { throw "无效的归档输入：$name" }
            $null = [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $path, $name)
        }
    } finally { $archive.Dispose() }
    return $zip
}
