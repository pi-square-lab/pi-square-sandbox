// Modified for pi-square: independent Windows sandbox identity.
#[cfg(target_os = "windows")]
fn main() -> anyhow::Result<()> {
    use codex_protocol::models::PermissionProfile;
    use codex_protocol::permissions::NetworkSandboxPolicy;
    use codex_protocol::protocol::SandboxPolicy;
    use codex_utils_absolute_path::AbsolutePathBuf;
    use codex_windows_sandbox::ElevatedSandboxProfileCaptureRequest;
    use codex_windows_sandbox::run_windows_sandbox_capture_for_permission_profile_elevated;
    use codex_windows_sandbox::run_windows_sandbox_capture_with_filesystem_overrides;
    use codex_windows_sandbox::sandbox_setup_is_complete;
    use std::collections::HashMap;
    use std::io::Write;
    use std::path::{Path, PathBuf};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Backend {
        Auto,
        Elevated,
        Unelevated,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum NetworkMode {
        Default,
        None,
    }

    fn path_eq(left: &Path, right: &Path) -> bool {
        left.to_string_lossy()
            .eq_ignore_ascii_case(right.to_string_lossy().as_ref())
    }

    fn to_absolute_path(path: &Path, base: &Path) -> anyhow::Result<AbsolutePathBuf> {
        let joined = if path.is_absolute() {
            path.to_path_buf()
        } else {
            base.join(path)
        };
        let normalized = dunce::canonicalize(&joined).unwrap_or(joined);
        AbsolutePathBuf::from_absolute_path(&normalized)
            .map_err(|err| anyhow::anyhow!("invalid absolute path {}: {err}", normalized.display()))
    }

    fn parse_host_policy(
        raw: &str,
        policy_cwd: &Path,
        network_mode: NetworkMode,
    ) -> anyhow::Result<PermissionProfile> {
        let mut profile = match raw {
            "read-only" => PermissionProfile::read_only(),
            "workspace-write" => PermissionProfile::workspace_write(),
            other => {
                let parsed: SandboxPolicy = serde_json::from_str(other)
                    .map_err(|err| anyhow::anyhow!("invalid --policy JSON: {err}"))?;
                match parsed {
                    SandboxPolicy::DangerFullAccess => {
                        anyhow::bail!("danger-full-access is not supported by sandbox host");
                    }
                    SandboxPolicy::ExternalSandbox { .. } => {
                        anyhow::bail!("external-sandbox is not supported by sandbox host");
                    }
                    _ => PermissionProfile::from_legacy_sandbox_policy_for_cwd(&parsed, policy_cwd),
                }
            }
        };

        if matches!(network_mode, NetworkMode::None) {
            if let PermissionProfile::Managed {
                ref mut network, ..
            } = profile
            {
                *network = NetworkSandboxPolicy::Restricted;
            }
        }
        Ok(profile)
    }

    let mut args = std::env::args().skip(1);
    let mut policy = String::from("read-only");
    let mut backend = Backend::Auto;
    let mut policy_cwd: Option<PathBuf> = None;
    let mut cwd: Option<PathBuf> = None;
    let mut home_dir: Option<PathBuf> = None;
    let mut timeout_ms: Option<u64> = None;
    let mut cleared = false;
    let mut proxy_enforced = false;
    let mut network_mode = NetworkMode::Default;
    let mut read_roots: Vec<PathBuf> = Vec::new();
    let mut write_roots: Vec<PathBuf> = Vec::new();
    let mut deny_read_paths: Vec<PathBuf> = Vec::new();
    let mut deny_write_paths: Vec<PathBuf> = Vec::new();
    let mut temp_root: Option<PathBuf> = None;
    let mut env_map: HashMap<String, String> = HashMap::new();
    let mut command: Vec<String> = Vec::new();
    let mut print_capabilities_json = false;
    let mut print_probe_json = false;

    const HELP_TEXT: &str = "\
pi-square-windows-sandbox-host - run a command through the pi-square Windows sandbox

Usage:
  pi-square-windows-sandbox-host [OPTIONS] -- <COMMAND> [ARGS...]

Options:
  -h, --help                         Show this help text.
  --capabilities --json              Print passive host capability JSON and exit.
  --probe --json                     Print host capability JSON and exit.
  --policy <read-only|workspace-write|JSON>
                                     Sandbox policy preset or SandboxPolicy JSON (default: read-only).
  --backend <auto|elevated|unelevated>
                                     Select Windows sandbox backend (default: auto).
  --policy-cwd <PATH>                Base directory for policy-relative paths.
  --cwd <PATH>                       Working directory of child command.
  --state-root <PATH>                Local pi-square sandbox-state directory.
  --codex-home <PATH>                Desktop wire alias for --state-root (no CODEX_HOME lookup).
  --timeout-ms <U64>                 Timeout in milliseconds (exits with 192 on timeout).
  --proxy-enforced                   Force offline network identity path.
  --network <none|default>           Control outbound network behavior.
  --read-root <PATH>                 Explicit readable root override (repeatable).
  --write-root <PATH>                Explicit writable root override (repeatable).
  --deny-read-path <PATH>            Explicit deny-read path (repeatable).
  --deny-write-path <PATH>           Explicit deny-write path (repeatable).
  --temp-root <PATH>                 Isolated child TEMP/TMP directory.
  --env <KEY=VALUE>                  Set or override child environment variable (repeatable).
  --clear-env                        Required for commands. Pass only explicit child variables.
";

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--" => {
                command.extend(args);
                break;
            }
            "-h" | "--help" => {
                println!("{HELP_TEXT}");
                return Ok(());
            }
            "--capabilities" => {
                print_capabilities_json = true;
            }
            "--probe" => {
                print_probe_json = true;
            }
            "--json" => {}
            "--policy" => {
                policy = args
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("missing value for --policy"))?;
            }
            "--backend" => {
                let value = args
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("missing value for --backend"))?;
                backend = match value.as_str() {
                    "auto" => Backend::Auto,
                    "elevated" => Backend::Elevated,
                    "unelevated" => Backend::Unelevated,
                    _ => {
                        return Err(anyhow::anyhow!(
                            "invalid --backend: {value}. Expected auto|elevated|unelevated"
                        ));
                    }
                };
            }
            "--policy-cwd" => {
                policy_cwd =
                    Some(PathBuf::from(args.next().ok_or_else(|| {
                        anyhow::anyhow!("missing value for --policy-cwd")
                    })?));
            }
            "--cwd" => {
                cwd = Some(PathBuf::from(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("missing value for --cwd"))?,
                ));
            }
            "--state-root" | "--codex-home" => {
                anyhow::ensure!(home_dir.is_none(), "duplicate sandbox state root");
                home_dir = Some(PathBuf::from(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("missing value for {arg}"))?,
                ));
            }
            "--timeout-ms" => {
                timeout_ms = Some(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("missing value for --timeout-ms"))?
                        .parse::<u64>()
                        .map_err(|err| anyhow::anyhow!("invalid --timeout-ms: {err}"))?,
                );
            }
            "--proxy-enforced" => {
                proxy_enforced = true;
            }
            "--network" => {
                let value = args
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("missing value for --network"))?;
                network_mode = match value.as_str() {
                    "default" => NetworkMode::Default,
                    "none" => NetworkMode::None,
                    _ => {
                        return Err(anyhow::anyhow!(
                            "invalid --network: {value}. Expected none|default"
                        ));
                    }
                };
            }
            "--read-root" => {
                read_roots
                    .push(PathBuf::from(args.next().ok_or_else(|| {
                        anyhow::anyhow!("missing value for --read-root")
                    })?));
            }
            "--write-root" => {
                write_roots
                    .push(PathBuf::from(args.next().ok_or_else(|| {
                        anyhow::anyhow!("missing value for --write-root")
                    })?));
            }
            "--deny-read-path" => {
                deny_read_paths
                    .push(PathBuf::from(args.next().ok_or_else(|| {
                        anyhow::anyhow!("missing value for --deny-read-path")
                    })?));
            }
            "--deny-write-path" => {
                deny_write_paths
                    .push(PathBuf::from(args.next().ok_or_else(|| {
                        anyhow::anyhow!("missing value for --deny-write-path")
                    })?));
            }
            "--temp-root" => {
                temp_root =
                    Some(PathBuf::from(args.next().ok_or_else(|| {
                        anyhow::anyhow!("missing value for --temp-root")
                    })?));
            }
            "--env" => {
                let kv = args
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("missing value for --env"))?;
                let (key, value) = kv
                    .split_once('=')
                    .ok_or_else(|| anyhow::anyhow!("--env expects KEY=VALUE, got {kv}"))?;
                let upper = key.to_ascii_uppercase();
                anyhow::ensure!(
                    cleared
                        && !key.is_empty()
                        && !["TENGEN_", "TENGEN2_", "CODEX_"]
                            .iter()
                            .any(|prefix| upper.starts_with(prefix)),
                    "invalid sandbox environment"
                );
                env_map.retain(|name, _| !name.eq_ignore_ascii_case(key));
                env_map.insert(upper, value.to_string());
            }
            "--clear-env" => {
                env_map.clear();
                cleared = true;
            }
            _ => {
                return Err(anyhow::anyhow!(
                    "unknown argument: {arg}. Use --help for usage."
                ));
            }
        }
    }

    let executable = std::env::current_exe()?;
    let directory = executable
        .parent()
        .ok_or_else(|| anyhow::anyhow!("missing host directory"))?;
    let complete = [
        "pi-square-command-runner.exe",
        "pi-square-windows-sandbox-setup.exe",
    ]
    .iter()
    .all(|name| {
        std::fs::symlink_metadata(directory.join(name))
            .is_ok_and(|entry| entry.is_file() && entry.len() > 0)
    });
    if print_capabilities_json || print_probe_json {
        let reasons = if complete {
            vec![]
        } else {
            vec!["missing-sibling-helper"]
        };
        println!(
            "{}",
            serde_json::json!({
                "version": 1, "backend": "auto", "product": "pi-square", "probe": "passive",
                "fullSandbox": complete, "explicitRoots": complete, "denyRead": complete,
                "denyWrite": complete, "tempRoot": complete, "networkIsolation": complete,
                "jobObjectKillTree": complete, "clearEnv": true, "limitedReasons": reasons
            })
        );
        return Ok(());
    }

    if command.is_empty() {
        return Err(anyhow::anyhow!(
            "missing command. Use -- <COMMAND> [ARGS...]"
        ));
    }

    anyhow::ensure!(complete, "missing pi-square sandbox helper");
    anyhow::ensure!(cleared, "pi-square commands require --clear-env");
    // 下层兼容代码会回填父进程的 PATH / PATHEXT，不允许由此重新继承环境。
    env_map.entry("PATH".into()).or_default();
    env_map
        .entry("PATHEXT".into())
        .or_insert_with(|| ".COM;.EXE;.BAT;.CMD".into());
    let home_dir = codex_windows_sandbox::product_state::root(
        home_dir,
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
    )?;
    let cwd = cwd.unwrap_or(std::env::current_dir()?);
    let cwd = dunce::canonicalize(&cwd).unwrap_or(cwd);
    let policy_cwd = policy_cwd.unwrap_or_else(|| cwd.clone());
    let policy_cwd = dunce::canonicalize(&policy_cwd).unwrap_or(policy_cwd);

    let permission_profile =
        parse_host_policy(policy.as_str(), policy_cwd.as_path(), network_mode)?;
    let workspace_root = to_absolute_path(policy_cwd.as_path(), cwd.as_path())?;
    let workspace_roots = vec![workspace_root];
    let _state_guard = codex_windows_sandbox::product_state::open(&home_dir, true)?;

    if let Some(temp_root) = temp_root.as_ref() {
        std::fs::create_dir_all(temp_root)?;
        let temp_root = dunce::canonicalize(temp_root).unwrap_or_else(|_| temp_root.clone());
        env_map.insert("TEMP".to_string(), temp_root.to_string_lossy().to_string());
        env_map.insert("TMP".to_string(), temp_root.to_string_lossy().to_string());
        if !write_roots
            .iter()
            .any(|root| path_eq(root.as_path(), temp_root.as_path()))
        {
            write_roots.push(temp_root);
        }
    }

    let read_roots_override = if read_roots.is_empty() {
        None
    } else {
        Some(read_roots.as_slice())
    };
    let write_roots_override = if write_roots.is_empty() {
        None
    } else {
        Some(write_roots.as_slice())
    };
    let abs_deny_read: Vec<AbsolutePathBuf> = deny_read_paths
        .iter()
        .map(|p| to_absolute_path(p, policy_cwd.as_path()))
        .collect::<anyhow::Result<_>>()?;
    let abs_deny_write: Vec<AbsolutePathBuf> = deny_write_paths
        .iter()
        .map(|p| to_absolute_path(p, policy_cwd.as_path()))
        .collect::<anyhow::Result<_>>()?;

    let fs_policy = permission_profile.file_system_sandbox_policy();
    let selected_backend = match backend {
        Backend::Elevated => Backend::Elevated,
        Backend::Unelevated => Backend::Unelevated,
        Backend::Auto => {
            let needs_elevated = proxy_enforced
                || read_roots_override.is_some()
                || write_roots_override.is_some()
                || !abs_deny_read.is_empty()
                || !abs_deny_write.is_empty()
                || temp_root.is_some()
                || matches!(network_mode, NetworkMode::None)
                || !fs_policy.has_full_disk_read_access();
            if needs_elevated || sandbox_setup_is_complete(home_dir.as_path()) {
                Backend::Elevated
            } else {
                Backend::Unelevated
            }
        }
    };

    let res = match selected_backend {
        Backend::Elevated => run_windows_sandbox_capture_for_permission_profile_elevated(
            ElevatedSandboxProfileCaptureRequest {
                permission_profile: &permission_profile,
                workspace_roots: &workspace_roots,
                codex_home: home_dir.as_path(),
                command,
                cwd: cwd.as_path(),
                env_map,
                timeout_ms,
                cancellation: None,
                proxy_enforced: proxy_enforced || matches!(network_mode, NetworkMode::None),
                network_proxy_restricting_sid: None,
                read_roots_override,
                read_roots_include_platform_defaults: false,
                write_roots_override,
                deny_read_paths_override: abs_deny_read.as_slice(),
                deny_write_paths_override: abs_deny_write.as_slice(),
            },
        )?,
        Backend::Unelevated => {
            if proxy_enforced {
                return Err(anyhow::anyhow!(
                    "--proxy-enforced is only supported with --backend elevated (or auto)"
                ));
            }
            if read_roots_override.is_some()
                || write_roots_override.is_some()
                || !abs_deny_read.is_empty()
                || temp_root.is_some()
                || matches!(network_mode, NetworkMode::None)
            {
                return Err(anyhow::anyhow!(
                    "--read-root/--write-root/--deny-read-path/--temp-root/--network none are only supported with --backend elevated (or auto)"
                ));
            }
            run_windows_sandbox_capture_with_filesystem_overrides(
                &permission_profile,
                &workspace_roots,
                home_dir.as_path(),
                command,
                cwd.as_path(),
                env_map,
                timeout_ms,
                None,
                abs_deny_read.as_slice(),
                abs_deny_write.as_slice(),
            )?
        }
        Backend::Auto => unreachable!(),
    };

    if !res.stdout.is_empty() {
        std::io::stdout().write_all(&res.stdout)?;
        std::io::stdout().flush()?;
    }
    if !res.stderr.is_empty() {
        std::io::stderr().write_all(&res.stderr)?;
        std::io::stderr().flush()?;
    }

    if res.timed_out {
        eprintln!("sandbox command timed out");
        std::process::exit(192);
    }

    std::process::exit(res.exit_code);
}

#[cfg(not(target_os = "windows"))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("pi-square-windows-sandbox-host is only supported on Windows");
}
