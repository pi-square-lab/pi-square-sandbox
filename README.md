# pi-square-sandbox

Windows x64 命令沙盒，**G0，仅本地 QA，不发布**。不是 Windows Sandbox 虚拟机，不能隔离系统安装、HKCU 或 Windows Installer。不要把本目录加入 PATH 或替换日常产品程序。

## 来源与修改

基于 [Tengen Sandbox 的固定提交](https://github.com/tengen-agent/tengen-sandbox/tree/95b234401387c0246bad5ec774551ef83c46cb9f)，上游是 [OpenAI Codex](https://github.com/openai/codex) 的 `windows-sandbox-rs`。保留 Rust crate 名和上游许可证，见 [LICENSE](LICENSE)、[NOTICE](NOTICE)。在独立源码仓编译，没有复用旧程序、签名或发行授权。原自动发布工作流已移除。

- `pi-square-windows-sandbox-host.exe`：兼容 Desktop 的根策略、超时和命令行接口；命令强制 `--clear-env`，拒绝显式传递旧产品环境。`--state-root` 及 Desktop 现有的 `--codex-home` 只接受专属目录名 `sandbox-state` 或 `pi-square-sandbox-state`，不读取旧产品 Home 环境变量。默认使用 `%LOCALAPPDATA%\pi-square-sandbox-state`。首次仅初始化空根；已有状态须有匹配的产品标记。标记不是签名。
- `pi-square-windows-sandbox-setup.exe`：仅供隔离客体使用。分离 `PiSqSandboxOffline`、`PiSqSandboxOnline`、`PiSqSandboxUsers`、服务、注册表、WFP 对象、系统防火墙规则与 IPC 名称。初始化遇同名账户或组拒绝，不重置既有用户。WFP 失败不完成配置。异常中断、旧账户残留或要求重新配置时，可能需要恢复隔离客体快照；未验证自动修复。
- `pi-square-command-runner.exe`：配套运行器，不供直接执行。宿主需要同目录的两个辅助程序。不要混用其他版本的文件。

## 本地 QA

使用全新、普通权限的 Windows x64 构建用户，Rust MSVC（本次 1.99.1）、Windows SDK、Git 和 PowerShell 7。使用独立临时目录及 Cargo 缓存，`cargo fetch` 只访问公开锁定依赖。不运行上游历史烟测脚本，不运行需管理员权限的测试。默认要求干净的独立 Git 工作树。仅本地验收允许显式 `-Staged`，要求所有变更都已暂存且无额外未跟踪文件，清单记录 `sourceTree` 与 `commit: null`。

```powershell
cargo fetch --locked --target x86_64-pc-windows-msvc
if ($LASTEXITCODE) { throw '依赖准备失败' }
pwsh -NoProfile -File scripts/qa.ps1
```

脚本使用离线锁定依赖，运行定向 Rust 合同、Release CLI、PE 清单、非提权受限令牌与子树超时测试。输出 `target/qa-<源码树前12位>/`，不覆盖已有目录。归档含三程序、清单与许可证。外部摘要只识别同一次本地构建，不是独立批准、代码签名或生产信任根。仅可在另行批准后进入客户端候选验证。

```powershell
.\target\release\pi-square-windows-sandbox-host.exe --capabilities --json
```

这是**被动声明**，不是八项能力实测。`unelevated` 是受限令牌路径，不保证显式读根或系统网络隔离。需要这些能力时必须拒绝降级。`auto` 在传入显式根、临时根、禁网等要求时会选择完整后端，可能触发系统初始化。**不要在宿主机直接运行完整后端。**

## 仍需隔离客体验收

使用另行授权的可回收 Windows 客体和空白测试身份。保留初态快照，关闭共享凭据及可写宿主挂载。核实原有产品与本产品账户、组、服务、IPC、ACL、WFP 及防火墙差异。在同一真实宿主链路验证显式读写根、拒读拒写、独立 TEMP、环境清理、网络隔离和取消后的整树回收；同时测试失败后的保护、二次启动及清理。禁网用隔离客体内可控端点和对照，不访问生产服务。没有完整平台证据前不得写入正式制品固定源或启用自动更新。
