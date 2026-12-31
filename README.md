# pi-square-sandbox

Windows x64 命令沙盒，**G0，仅限 QA，不发布**。不是 Windows Sandbox 虚拟机，不能隔离系统安装、HKCU 或 Windows Installer。不要把本目录加入 PATH 或替换日常产品程序。

## 来源与修改

基于 [Tengen Sandbox 的固定提交](https://github.com/tengen-agent/tengen-sandbox/tree/95b234401387c0246bad5ec774551ef83c46cb9f)，上游是 [OpenAI Codex](https://github.com/openai/codex) 的 `windows-sandbox-rs`。保留 Rust crate 名和上游许可证，见 [LICENSE](LICENSE)、[NOTICE](NOTICE)。在独立源码仓编译，没有复用旧程序、签名或发行授权。原自动发布工作流已移除。

- `pi-square-windows-sandbox-host.exe`：兼容 Desktop 的根策略、超时和命令行接口；命令强制 `--clear-env`，拒绝显式传递旧产品环境。`--state-root` 及 Desktop 现有的 `--codex-home` 只接受专属目录名 `sandbox-state` 或 `pi-square-sandbox-state`，不读取旧产品 Home 环境变量。默认使用 `%LOCALAPPDATA%\pi-square-sandbox-state`。首次仅初始化空根；已有状态须有匹配的产品标记。标记不是签名。
- `pi-square-windows-sandbox-setup.exe`：仅供隔离客体使用。分离 `PiSqSandboxOffline`、`PiSqSandboxOnline`、`PiSqSandboxUsers`、服务、注册表、WFP 对象、系统防火墙规则与 IPC 名称。初始化遇同名账户或组拒绝，不重置既有用户。WFP 失败不完成配置。异常中断、旧账户残留或要求重新配置时，可能需要恢复隔离客体快照；未验证自动修复。
- `pi-square-command-runner.exe`：配套运行器，不供直接执行。宿主需要同目录的两个辅助程序。不要混用其他版本的文件。

## 本地 QA

使用全新、普通权限的 Windows x64 构建用户，Rust 1.99.1 MSVC、Windows SDK、Git 和 PowerShell 7。使用独立临时目录及空白 Cargo 缓存，`cargo fetch` 只访问公开锁定依赖。不要指定 `CARGO_BUILD_TARGET`、自定义 Runner 或跨目标构建。默认要求干净的独立 Git 工作树。仅本地诊断允许显式 `-Staged`，要求所有变更都已暂存且无额外未跟踪文件，清单记录 `sourceTree` 与 `commit: null`；该包不得进入跨仓构建。

```powershell
pwsh -NoProfile -File scripts/qa.test.ps1
if ($LASTEXITCODE) { throw '脚本合同检查失败' }
cargo fetch --locked --target x86_64-pc-windows-msvc
if ($LASTEXITCODE) { throw '依赖准备失败' }
pwsh -NoProfile -File scripts/qa.ps1
```

第一步只检查脚本合同和临时 ZIP 格式，不编译或执行原生程序。`scripts/qa.ps1` 使用离线锁定依赖，运行定向 Rust 合同、Release CLI、PE 清单、非提权受限令牌与子树超时测试。测试前后核对同一批 x64 PE、系统 `NotSigned` 状态和摘要，复制后运行被动探针，封装前后复核源码身份。输出 `target/qa-<源码树前12位>/pi-square-windows-sandbox-x86_64-pc-windows-msvc-qa.zip` 和相邻的 `.sha256`，不覆盖已有目录。失败时保留诊断材料，`.partial` 不可交付；复测请使用新的独立工作区。

ZIP 仅包含三程序、`manifest.json`、`LICENSE`、`NOTICE`、`README.md`。清单版本 `schemaVersion=2`，记录仓库、crate 版本、提交、树、目标、编译器、逐件长度和 SHA-256。`verification` 的 `contracts`、`release`、`passive` 均须为 `passed`；`fullSandbox` 固定为 `not_run` 并写明 `reason`。摘要只识别同一次构建，不是独立批准、代码签名或生产信任根。客户端须另行核准来源、提交和摘要。

```powershell
.\target\release\pi-square-windows-sandbox-host.exe --capabilities --json
```

这是**被动声明**，不是八项能力实测。`unelevated` 是受限令牌路径，不保证显式读根或系统网络隔离。需要这些能力时必须拒绝降级。`auto` 在传入显式根、临时根、禁网等要求时会选择完整后端，可能触发系统初始化。**不要在宿主机直接运行完整后端。**

## GitHub Actions：版本标签自动构建

[构建工作流](.github/workflows/sandbox-build.yml)使用 GitHub 托管的 `windows-2025`，不需要自托管 Runner。**普通分支推送（包括 `main`）不触发构建或检查**。创建版本标签前，先确保目标提交已合入远端 `main`，且该提交包含本工作流。仅推送形如 `v0.1.0` 的新标签，版本号须与 `codex-windows-sandbox` 继承的工作区版本一致。不要移动或重用标签。工作流只读源码，不创建标签、Release 或更新源。

- 标签不属于某个分支。GitHub 先按三段数字标签筛选事件，再检出完整历史，确认标签解引用后的提交与事件 SHA 一致，且是 `origin/main` 的祖先或其当前提交。未合入的标签可能产生一条拒绝记录，但不会执行 Rust 构建或上传。删除、强推更新、预发布后缀和普通标签不触发自动构建。版本不符在 Rust 编译之前拒绝。
- 当前公开仓的标签流程默认启用；若要暂停，将 `PI_SQUARE_SANDBOX_QA_ENABLED` 设为 `false`。只有明确设为 `true` 才启用 [PR 检查](.github/workflows/sandbox-check.yml)和原有手动入口（选择 `main`，输入当前完整小写提交 SHA）。PR 只检查，不打包。手动模式下提权 Runner 仍只做诊断，不上传。
- 使用临时目录准备固定的 Rust 1.99.1 MSVC 和 Cargo 缓存。仅申请 `contents: read`，不持久化检出凭据。公开仓的 Artifact 不是私密存储。不要在未核准费用和制品公开范围的环境中启用。

在 GitHub **Actions → sandbox-build → 对应运行 → Artifacts** 下载，保留 3 天。一个 Artifact 只含一个内层 ZIP，内层摘要见构建日志。区分以下两种结果：

| 标签构建环境 | Artifact | 验证边界 |
| --- | --- | --- |
| 提权（GitHub 托管 Windows 通常如此） | `sandbox-diagnostic-<标签>-<完整提交>` | 锁定依赖编译、x64 PE 和未签名状态检查。只含三程序、`diagnostic.json`、许可及说明；原生测试和探针未执行，`qaVerified=false`，不得用于客户端 QA 或正式发布 |
| 普通权限且原生测试、被动探针均通过 | `sandbox-qa-<完整提交>` | 沿用上述 G0 清单。检查失败则停止，不能降级上传诊断包 |

自动上传不代表客户端已准入。客户端的 Actions 下载器目前仅接受独立批准的 `main` 手动运行，还须固定运行 ID、制品 ID、提交及两层摘要。标签包不自动替换客户端锁。没有符合条件的普通权限 Runner 时，继续使用本地普通用户 QA；不要为此变更系统权限或创建账户。

## 仍需隔离客体验收

使用另行授权的可回收 Windows 客体和空白测试身份。保留初态快照，关闭共享凭据及可写宿主挂载。核实原有产品与本产品账户、组、服务、IPC、ACL、WFP 及防火墙差异。在同一真实宿主链路验证显式读写根、拒读拒写、独立 TEMP、环境清理、网络隔离和取消后的整树回收；同时测试失败后的保护、二次启动及清理。禁网用隔离客体内可控端点和对照，不访问生产服务。没有完整平台证据前不得写入正式制品固定源或启用自动更新。
