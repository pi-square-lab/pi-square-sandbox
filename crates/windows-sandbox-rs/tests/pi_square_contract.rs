#![cfg(windows)]

use std::path::Path;
use std::process::Command;

const HOST: &str = env!("CARGO_BIN_EXE_pi-square-windows-sandbox-host");
const SETUP: &str = env!("CARGO_BIN_EXE_pi-square-windows-sandbox-setup");

fn isolated(binary: &Path, root: &Path) -> Command {
    let mut command = Command::new(binary);
    command
        .env_clear()
        .current_dir(root)
        .env("SystemRoot", std::env::var_os("SystemRoot").unwrap())
        .env("LOCALAPPDATA", root)
        .env("USERPROFILE", root)
        .env("TENGEN_HOME", root.join("legacy"))
        .env("CODEX_HOME", root.join("other"));
    command
}

#[test]
fn passive_probe_distinguishes_missing_helpers() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let probe = |host: &Path| -> anyhow::Result<serde_json::Value> {
        let output = isolated(host, root)
            .args(["--capabilities", "--json"])
            .output()?;
        assert!(output.status.success());
        Ok(serde_json::from_slice(&output.stdout)?)
    };
    let result = probe(Path::new(HOST))?;
    assert_eq!(result["product"], "pi-square");
    assert_eq!(result["probe"], "passive");
    for field in [
        "fullSandbox",
        "explicitRoots",
        "denyRead",
        "denyWrite",
        "tempRoot",
        "networkIsolation",
        "jobObjectKillTree",
        "clearEnv",
    ] {
        assert_eq!(result[field], true, "{field}");
    }
    assert!(std::fs::read_dir(root)?.next().is_none());
    let single = root.join("pi-square-windows-sandbox-host.exe");
    std::fs::copy(HOST, &single)?;
    let result = probe(&single)?;
    assert_eq!(result["fullSandbox"], false);
    assert_eq!(result["limitedReasons"][0], "missing-sibling-helper");
    Ok(())
}

#[test]
fn rejects_legacy_configuration_before_launch() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    for (args, error) in [
        (vec!["--tengen-home", "ignored"], "unknown argument"),
        (
            vec!["--clear-env", "--env", "tEnGeN_home=ignored"],
            "invalid sandbox environment",
        ),
        (
            vec!["--clear-env", "--env", "CODEX_HOME=ignored"],
            "invalid sandbox environment",
        ),
        (
            vec!["--clear-env", "--codex-home", r"C:\.tengen\sandbox-state"],
            "foreign or aliased",
        ),
        (
            vec!["--clear-env", "--state-root", "relative"],
            "must be absolute",
        ),
        (vec![], "require --clear-env"),
    ] {
        let output = isolated(Path::new(HOST), root)
            .args(args)
            .args([
                "--backend",
                "unelevated",
                "--network",
                "none",
                "--",
                "never-run",
            ])
            .output()?;
        assert!(!output.status.success());
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(message.contains(error), "{message}");
    }
    let output = isolated(Path::new(SETUP), root)
        .arg("not-a-payload")
        .output()?;
    assert!(!output.status.success());
    assert!(std::fs::read_dir(root)?.next().is_none());
    Ok(())
}

#[test]
fn explicit_state_alias_cannot_downgrade_offline_policy() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let state = root.join("sandbox-state");
    for option in ["--codex-home", "--state-root"] {
        let output = isolated(Path::new(HOST), root)
            .arg(option)
            .arg(&state)
            .args([
                "--clear-env",
                "--backend",
                "unelevated",
                "--network",
                "none",
                "--",
                "never-run",
            ])
            .output()?;
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("only supported with --backend elevated")
        );
        assert!(state.join(".pi-square-owner").is_file());
        assert!(!root.join("legacy").exists() && !root.join("other").exists());
    }
    Ok(())
}
