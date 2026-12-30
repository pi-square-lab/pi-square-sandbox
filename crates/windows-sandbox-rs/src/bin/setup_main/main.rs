// Modified for pi-square: independent Windows sandbox identity.
#[cfg(target_os = "windows")]
fn main() -> anyhow::Result<()> {
    codex_windows_sandbox::setup_helper_main()
}

#[cfg(not(target_os = "windows"))]
fn main() {
    panic!("pi-square-windows-sandbox-setup is Windows-only");
}
