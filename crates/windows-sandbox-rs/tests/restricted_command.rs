#![cfg(windows)]

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_INVALID_PARAMETER, GetLastError, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};

const HOST: &str = env!("CARGO_BIN_EXE_pi-square-windows-sandbox-host");

fn host(root: &Path, mode: &str) -> Command {
    let workspace = root.join("workspace");
    let temp = root.join("temp");
    let system = std::env::var("SystemRoot").unwrap();
    let mut cmd = Command::new(HOST);
    cmd.env_clear()
        .current_dir(&workspace)
        .env("LOCALAPPDATA", root)
        .env("USERPROFILE", root)
        .env("SystemRoot", &system)
        .env("TEMP", &temp)
        .env("TMP", &temp)
        .env("PI_SQUARE_PARENT_CANARY", "must-not-pass")
        .env("PATH", "parent-path-must-not-pass")
        .args(["--backend", "unelevated", "--policy", mode, "--clear-env"])
        .arg("--env")
        .arg(format!("SystemRoot={system}"))
        .arg("--env")
        .arg(format!("TEMP={}", temp.display()))
        .arg("--env")
        .arg(format!("TMP={}", temp.display()))
        .arg("--env")
        .arg("PI_SQUARE_CHILD=allowed");
    cmd
}

#[test]
fn restricted_token_enforces_writes_and_clears_environment() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let workspace = root.join("workspace");
    let protected = workspace.join("private");
    fs::create_dir_all(&protected)?;
    fs::create_dir(root.join("temp"))?;
    let shell = Path::new(&std::env::var_os("SystemRoot").unwrap())
        .join("System32")
        .join("cmd.exe");
    let run = |policy: &str, line: &str| {
        host(root, policy)
            .arg("--deny-write-path")
            .arg(&protected)
            .args(["--timeout-ms", "5000", "--"])
            .arg(&shell)
            .args(["/d", "/s", "/c", line])
            .output()
    };
    let result = run("workspace-write", "echo %PI_SQUARE_CHILD%>allowed.txt")?;
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        fs::read_to_string(workspace.join("allowed.txt"))?.trim(),
        "allowed"
    );
    let result = run("workspace-write", r#"echo quoted>"two words.txt""#)?;
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        fs::read_to_string(workspace.join("two words.txt"))?.trim(),
        "quoted"
    );
    let result = run("workspace-write", "set")?;
    assert!(result.status.success(), "{result:?}");
    let env = String::from_utf8_lossy(&result.stdout);
    assert!(env.contains("PI_SQUARE_CHILD=allowed"));
    assert!(!env.contains("must-not-pass"));
    for (policy, command, file) in [
        (
            "workspace-write",
            r"echo blocked>private\no.txt",
            protected.join("no.txt"),
        ),
        (
            "workspace-write",
            r"echo blocked>..\outside.txt",
            root.join("outside.txt"),
        ),
        (
            "read-only",
            r"echo blocked>readonly.txt",
            workspace.join("readonly.txt"),
        ),
    ] {
        let result = run(policy, &format!("echo started & {command}"))?;
        assert_eq!(
            String::from_utf8_lossy(&result.stdout).trim(),
            "started",
            "{result:?}"
        );
        assert!(
            !result.status.success() && result.status.code() != Some(192),
            "{result:?}"
        );
        assert!(!file.exists(), "{file:?}");
    }
    let result = run("workspace-write", "exit /b 23")?;
    assert_eq!(result.status.code(), Some(23));
    Ok(())
}

#[test]
fn timeout_reaps_real_descendant() -> anyhow::Result<()> {
    // 在子进程里由同一测试程序创建仅等待的孙进程；PID 从管道传回，不按进程名清理。
    if std::env::var("PI_SQUARE_TIMEOUT_FIXTURE").as_deref() == Ok("child") {
        let mut child = Command::new(std::env::current_exe()?)
            .args(["--exact", "timeout_reaps_real_descendant", "--nocapture"])
            .env("PI_SQUARE_TIMEOUT_FIXTURE", "grandchild")
            .spawn()?;
        println!("descendant={}", child.id());
        child.wait()?;
        return Ok(());
    }
    if std::env::var("PI_SQUARE_TIMEOUT_FIXTURE").as_deref() == Ok("grandchild") {
        println!("descendant-ready");
        std::thread::park_timeout(Duration::from_secs(15));
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::create_dir(root.join("workspace"))?;
    fs::create_dir(root.join("temp"))?;
    let result = host(root, "read-only")
        .args([
            "--env",
            "PI_SQUARE_TIMEOUT_FIXTURE=child",
            "--timeout-ms",
            "3000",
            "--",
        ])
        .arg(std::env::current_exe()?)
        .args(["--exact", "timeout_reaps_real_descendant", "--nocapture"])
        .output()?;
    assert_eq!(result.status.code(), Some(192), "{result:?}");
    let text = String::from_utf8_lossy(&result.stdout);
    assert!(text.contains("descendant-ready"), "{result:?}");
    let pid = text
        .split_once("descendant=")
        .unwrap()
        .1
        .split_whitespace()
        .next()
        .unwrap()
        .parse::<u32>()?;
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            assert_eq!(GetLastError(), ERROR_INVALID_PARAMETER);
        } else {
            let status = WaitForSingleObject(handle, 1000);
            CloseHandle(handle);
            assert_eq!(status, WAIT_OBJECT_0);
        }
    }
    Ok(())
}
