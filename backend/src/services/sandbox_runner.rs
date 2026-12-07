use std::path::Path;
use serde::{Deserialize, Serialize};
use tokio::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CargoCommandResult {
    pub command: String,
    pub passed: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeterministicValidationOutput {
    pub tools_available: bool,
    pub cargo_check_passed: bool,
    pub cargo_clippy_passed: bool,
    pub cargo_fmt_passed: bool,
    pub cargo_test_passed: bool,
    pub overall_passed: bool,
    pub compiler_diagnostics: Vec<serde_json::Value>,
    pub raw_output: String,
}

/// Executes real deterministic Cargo validation commands (`cargo check`, `cargo clippy`,
/// `cargo fmt --check`, `cargo test`) inside an isolated target directory.
/// Never mocks or fakes a passing build when `cargo` is unavailable or fails.
pub async fn run_cargo_validation(target_dir: &Path, timeout_secs: u64) -> DeterministicValidationOutput {
    let cargo_exists = Command::new("cargo")
        .arg("--version")
        .output()
        .await
        .map(|o| o.status.success())
        .unwrap_or(false);

    if !cargo_exists {
        return DeterministicValidationOutput {
            tools_available: false,
            cargo_check_passed: false,
            cargo_clippy_passed: false,
            cargo_fmt_passed: false,
            cargo_test_passed: false,
            overall_passed: false,
            compiler_diagnostics: vec![serde_json::json!({
                "level": "error",
                "message": "cargo toolchain is not installed or not on PATH in this environment"
            })],
            raw_output: "cargo binary unavailable on host".to_string(),
        };
    }

    let check = run_step(target_dir, &["check", "--message-format=json"], timeout_secs).await;
    let diagnostics = parse_cargo_json_diagnostics(&check.stdout);

    let clippy = run_step(target_dir, &["clippy", "--all-targets", "--", "-D", "warnings"], timeout_secs).await;
    let fmt = run_step(target_dir, &["fmt", "--check"], timeout_secs).await;
    let test = if check.passed {
        run_step(target_dir, &["test"], timeout_secs).await
    } else {
        CargoCommandResult {
            command: "cargo test".to_string(),
            passed: false,
            exit_code: None,
            stdout: String::new(),
            stderr: "Skipped cargo test because cargo check failed".to_string(),
        }
    };

    let raw_output = format!(
        "=== {} ===\n{}\n{}\n\n=== {} ===\n{}\n{}\n\n=== {} ===\n{}\n{}\n\n=== {} ===\n{}\n{}",
        check.command,
        check.stdout,
        check.stderr,
        clippy.command,
        clippy.stdout,
        clippy.stderr,
        fmt.command,
        fmt.stdout,
        fmt.stderr,
        test.command,
        test.stdout,
        test.stderr
    );

    let overall_passed = check.passed && clippy.passed && fmt.passed && test.passed;

    DeterministicValidationOutput {
        tools_available: true,
        cargo_check_passed: check.passed,
        cargo_clippy_passed: clippy.passed,
        cargo_fmt_passed: fmt.passed,
        cargo_test_passed: test.passed,
        overall_passed,
        compiler_diagnostics: diagnostics,
        raw_output,
    }
}

async fn run_step(target_dir: &Path, args: &[&str], timeout_secs: u64) -> CargoCommandResult {
    let command = format!("cargo {}", args.join(" "));
    let mut cmd = Command::new("cargo");
    cmd.args(args)
        .current_dir(target_dir)
        .env("CARGO_TERM_COLOR", "never");

    match tokio::time::timeout(std::time::Duration::from_secs(timeout_secs), cmd.output()).await {
        Ok(Ok(out)) => CargoCommandResult {
            command,
            passed: out.status.success(),
            exit_code: out.status.code(),
            stdout: truncate_output(&String::from_utf8_lossy(&out.stdout), 64_000),
            stderr: truncate_output(&String::from_utf8_lossy(&out.stderr), 64_000),
        },
        Ok(Err(e)) => CargoCommandResult {
            command,
            passed: false,
            exit_code: None,
            stdout: String::new(),
            stderr: format!("Process execution error: {e}"),
        },
        Err(_) => CargoCommandResult {
            command,
            passed: false,
            exit_code: None,
            stdout: String::new(),
            stderr: format!("Command timed out after {timeout_secs}s"),
        },
    }
}

fn parse_cargo_json_diagnostics(stdout: &str) -> Vec<serde_json::Value> {
    stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|val| val.get("reason").and_then(|r| r.as_str()) == Some("compiler-message"))
        .filter_map(|val| val.get("message").cloned())
        .take(50)
        .collect()
}

fn truncate_output(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        s.to_string()
    } else {
        let mut end = max_bytes;
        while !s.is_char_boundary(end) && end > 0 {
            end -= 1;
        }
        format!("{}...[truncated]", &s[..end])
    }
}
