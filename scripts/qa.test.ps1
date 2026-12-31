#requires -Version 7.0
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'qa-common.ps1')
function Assert-That([bool]$Condition, $Message) { if (!$Condition) { throw $Message } }
function Assert-Rejected([scriptblock]$Operation, $Pattern) {
    try { & $Operation } catch {
        if ($_.Exception.Message -notmatch $Pattern) { throw }
        return
    }
    throw "应当拒绝：$Pattern"
}

$source = @{ commit='a' * 40; sourceTree='b' * 40 }
Assert-QaSource $source $source
Assert-Rejected { Assert-QaSource $source @{commit='c' * 40; sourceTree=$source.sourceTree} } '源码提交'
Assert-Rejected { Assert-QaSource $source @{commit=$source.commit; sourceTree='c' * 40} } '源码提交'
$success = 'test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s'
Assert-QaResults (@($success) * 3) 3 6
Assert-Rejected { Assert-QaResults @($success) 3 6 } '原生测试组'
Assert-Rejected { Assert-QaResults @($success.Replace('2 passed','0 passed')) 1 1 } '原生测试组'
Assert-Rejected { Assert-QaResults @($success.Replace('0 ignored','1 ignored')) 1 1 } '原生测试组'

# 不依赖真实 GitHub 上下文，且在交回 CI 入口之前恢复本进程环境。
$dispatch = @{ GITHUB_REPOSITORY=$qaRepository; GITHUB_EVENT_NAME='workflow_dispatch'; GITHUB_REF='refs/heads/main'; GITHUB_SHA=$source.commit; QA_COMMIT=$source.commit }
$saved = @{}
try {
    foreach ($key in $dispatch.Keys) {
        $saved[$key] = [Environment]::GetEnvironmentVariable($key)
        [Environment]::SetEnvironmentVariable($key, $dispatch[$key])
    }
    Assert-QaDispatch $source.commit
    foreach ($key in $dispatch.Keys) {
        [Environment]::SetEnvironmentVariable($key, 'unexpected')
        Assert-Rejected { Assert-QaDispatch $source.commit } '构建'
        [Environment]::SetEnvironmentVariable($key, $dispatch[$key])
    }
    $env:GITHUB_EVENT_NAME = 'push'
    $env:QA_COMMIT = ''
    $env:GITHUB_REF = 'refs/tags/v0.1.0'
    Assert-QaDispatch $source.commit '0.1.0'
    Assert-Rejected { Assert-QaDispatch $source.commit '0.1.1' } '版本'
    Assert-Rejected { Assert-QaDispatch ('c' * 40) '0.1.0' } '构建'
    foreach ($ref in 'heads/main','heads/v0.1.0','tags/0.1.0','tags/v01.2.3','tags/v1.2','tags/v1.2.3-rc.1','tags/v1.2.3/other','tags/V0.1.0') {
        $env:GITHUB_REF = "refs/$ref"
        Assert-Rejected { Assert-QaDispatch $source.commit } '构建'
    }
    $env:GITHUB_REF = 'refs/tags/v0.1.0'
    $env:GITHUB_EVENT_NAME = 'pull_request'
    Assert-Rejected { Assert-QaDispatch $source.commit } '构建'
} finally {
    foreach ($key in $saved.Keys) { [Environment]::SetEnvironmentVariable($key, $saved[$key]) }
}

Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    foreach ($mode in 'build','check') {
        $yaml = Get-Content -LiteralPath ".github/workflows/sandbox-$mode.yml" -Raw
        foreach ($guard in 'permissions:\s+contents: read\s+concurrency:', 'persist-credentials: false', 'timeout-minutes: \d+', 'PI_SQUARE_SANDBOX_QA_ENABLED') {
            Assert-That ($yaml -cmatch $guard) "缺少 CI 限制：$guard"
        }
        Assert-That ($yaml -notmatch 'secrets\.|pull_request_target|: write|gh release|git push') '不得使用签发权限或发布'
        foreach ($action in [regex]::Matches($yaml, 'uses:\s+(\S+)')) {
            Assert-That ($action.Groups[1].Value -cmatch '^actions/(checkout|upload-artifact)@[0-9a-f]{40}$') 'Action 必须受限且固定提交'
        }
        if ($mode -eq 'check') {
            Assert-That ($yaml -notmatch '(?m)^  push:|upload-artifact|CiBuild') '检查流程不得随普通推送运行或上传制品'
            Assert-That ($yaml -cmatch '(?m)^  pull_request:') '保留 PR 检查入口'
        } else {
            foreach ($literal in 'workflow_dispatch:', "github.ref == 'refs/heads/main'", 'inputs.commit == github.sha',
                'sandbox-qa-${{ github.sha }}', 'path: ${{ steps.qa.outputs.archive }}', "steps.qa.outputs.archive != ''", 'retention-days: 3') {
                Assert-That ($yaml.Contains($literal)) "缺少受控构建条件：$literal"
            }
            Assert-That ($yaml -cmatch '(?m)^  push:\s+tags: \[''v\[0-9\]\+\.\[0-9\]\+\.\[0-9\]\+''\]\s+workflow_dispatch:') '只接受三段版本标签'
            Assert-That ($yaml -notmatch '(?m)^\s+(branches|pull_request|schedule|workflow_call):|self-hosted') '不得按分支或定时构建'
            foreach ($literal in 'runs-on: windows-2025', 'fetch-depth: 0', 'github.event.created', '!github.event.deleted', '!github.event.forced',
                'git merge-base --is-ancestor', 'refs/remotes/origin/main', 'path: ${{ steps.qa.outputs.diagnostic }}', 'sandbox-diagnostic-',
                "github.event_name == 'push'", "github.ref_type == 'tag'", 'if-no-files-found: error') {
                Assert-That ($yaml.Contains($literal)) "缺少标签构建限制：$literal"
            }
        }
    }
    $caps = '{"product":"pi-square","probe":"passive","version":1,"limitedReasons":[],"fullSandbox":true,"explicitRoots":true,"denyRead":true,"denyWrite":true,"tempRoot":true,"networkIsolation":true,"jobObjectKillTree":true,"clearEnv":true}' | ConvertFrom-Json
    Assert-QaCapabilities $caps
    $caps.clearEnv = 'true'
    Assert-Rejected { Assert-QaCapabilities $caps } '缺少能力声明'
    $caps.clearEnv = $true
    $result = [ordered]@{contracts='passed'; release='passed'; passive='passed'; fullSandbox='not_run'; reason='合同夹具'}
    # 仅使用不可执行的短文本，临时包没有最终 ZIP 文件名，也不写入真实 QA 输出。
    $target = Join-Path $PWD 'target'
    if ((Test-Path -LiteralPath $target) -and (Get-Item -LiteralPath $target).LinkType) { throw '拒绝重定向临时目录。' }
    $tmp = (New-Item -ItemType Directory -Path (Join-Path $target "contract-$([guid]::NewGuid())")).FullName
    try {
        $stage = (New-Item -ItemType Directory -Path (Join-Path $tmp 'stage')).FullName
        $entries = @(foreach ($name in $qaNames) {
            $path = Join-Path $stage $name
            [IO.File]::WriteAllText($path,'test fixture')
            [ordered]@{name=$name; bytes=12; sha256=(Get-FileHash $path).Hash.ToLowerInvariant()}
        })
        Assert-Rejected { Get-QaBinary (Join-Path $stage $qaNames[0]) } 'MZ'
        [IO.File]::WriteAllText((Join-Path $stage 'ignored.txt'),'not shipped')
        foreach ($group in 'contracts','release','passive') {
            $result[$group] = 'not_run'
            Assert-Rejected { Write-QaArchive $stage $source '0.1.0' 'test' $entries $caps $result } '必需的 G0'
            $result[$group] = 'passed'
        }
        Assert-Rejected { Write-QaArchive $stage $source '0.1.0' 'test' $entries[0..1] $caps $result } '三件套'
        $pending = Write-QaArchive $stage $source '0.1.0' 'test' $entries $caps $result
        $archive = [IO.Compression.ZipFile]::OpenRead($pending)
        try {
            $expected = $qaNames + @('manifest.json','LICENSE','NOTICE','README.md')
            Assert-That (($archive.Entries.FullName -join ',') -ceq ($expected -join ',')) '归档条目不符'
            $reader = [IO.StreamReader]::new($archive.GetEntry('manifest.json').Open())
            try { $manifest = ConvertFrom-Json ($reader.ReadToEnd()) } finally { $reader.Dispose() }
            Assert-That ($manifest.schemaVersion -eq 2 -and $manifest.repository -ceq $qaRepository -and $manifest.product -ceq 'pi-square' -and
                $manifest.version -ceq '0.1.0' -and $manifest.commit -ceq $source.commit -and $manifest.sourceTree -ceq $source.sourceTree -and
                $manifest.target -ceq $qaTarget -and $manifest.gate -ceq 'G0' -and !$manifest.signed -and !$manifest.fullSandboxVerified) '候选标识不符'
            foreach ($key in $result.Keys) { Assert-That ($manifest.verification.$key -ceq $result[$key]) "验证状态错误：$key" }
            foreach ($i in 0..2) { Assert-That ($manifest.binaries[$i].sha256 -ceq $entries[$i].sha256) '程序摘要不符' }
        } finally { $archive.Dispose() }
        Assert-Rejected { Write-QaDiagnostic $stage $source '0.1.0' 'test' $entries[0..1] $tmp } '三件套'
        $diagnostic = Write-QaDiagnostic $stage $source '0.1.0' 'test' $entries $tmp
        $archive = [IO.Compression.ZipFile]::OpenRead($diagnostic)
        try {
            Assert-That (($archive.Entries.FullName -join ',') -ceq (($qaNames + @('diagnostic.json','LICENSE','NOTICE','README.md')) -join ',')) '诊断包不得混入 QA 清单或其他文件'
            $reader = [IO.StreamReader]::new($archive.GetEntry('diagnostic.json').Open())
            try { $info = ConvertFrom-Json ($reader.ReadToEnd()) } finally { $reader.Dispose() }
            Assert-That ($info.commit -ceq $source.commit -and $info.version -ceq '0.1.0' -and $info.nativeTests -ceq 'not_run' -and !$info.qaVerified) '诊断包必须明确未验证状态'
        } finally { $archive.Dispose() }
        [IO.File]::WriteAllText((Join-Path $stage $qaNames[1]),'altered data')
        Assert-Rejected { Assert-QaCopies $stage $entries } '内容已改变'
    } finally { Remove-Item -LiteralPath $tmp -Recurse -Force }
} finally { Pop-Location }
Write-Host 'G0: PowerShell contracts passed (no native QA or installation)'
