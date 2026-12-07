//! The daemon's command line, run as a process.

use std::process::Command;

/// 002-register/SR-011: without sign-in, `serve` refuses any address but loopback, from the
/// flag or the environment, before it reads a database setting or connects to anything.
#[test]
fn serve_refuses_an_address_that_is_not_loopback() {
    for (flag, env) in [(Some("0.0.0.0:8080"), None), (None, Some("0.0.0.0:8080")), (Some("[::]:8080"), None)]
    {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_nameplated"));
        cmd.arg("serve").env_remove("NAMEPLATE_HTTP_BIND").env_remove("NAMEPLATE_DATABASE_URL");
        if let Some(addr) = flag {
            cmd.args(["--bind", addr]);
        }
        if let Some(addr) = env {
            cmd.env("NAMEPLATE_HTTP_BIND", addr);
        }
        let out = cmd.output().expect("nameplated runs");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{flag:?} {env:?}: {stderr}");
        assert!(stderr.contains("nur auf dieser Maschine"), "{stderr}");
    }
}
