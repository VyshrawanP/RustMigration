use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Cursor, Read, Seek},
    path::{Component, Path, PathBuf},
};

use tokio::process::Command;
use walkdir::WalkDir;
use zip::ZipArchive;

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone)]
pub struct ImportSummary {
    pub workspace_path: PathBuf,
    pub commit_sha: Option<String>,
    pub file_count: i32,
    pub total_bytes: i64,
    pub detected_languages: BTreeMap<String, i32>,
    pub unsupported_languages: Vec<String>,
}

/// Validates and clones a Git repository safely without executing any hooks or repo scripts.
pub async fn clone_git_repository(
    provider: &str,
    repo_url: &str,
    branch: Option<&str>,
    dest_dir: &Path,
) -> AppResult<ImportSummary> {
    validate_git_url(provider, repo_url)?;

    if dest_dir.exists() {
        fs::remove_dir_all(dest_dir).map_err(|e| AppError::Internal(e.into()))?;
    }
    fs::create_dir_all(dest_dir).map_err(|e| AppError::Internal(e.into()))?;

    let mut cmd = Command::new("git");
    cmd.arg("clone")
        .arg("--depth")
        .arg("1")
        .arg("-c")
        .arg("core.hooksPath=/dev/null")
        .arg("-c")
        .arg("submodule.recurse=false");

    if let Some(b) = branch.filter(|s| !s.trim().is_empty()) {
        cmd.arg("--branch").arg(b.trim());
    }

    cmd.arg(repo_url.trim()).arg(dest_dir);

    let output = tokio::time::timeout(std::time::Duration::from_secs(60), cmd.output())
        .await
        .map_err(|_| AppError::Upstream("Git clone timed out after 60s".to_string()))?
        .map_err(|e| AppError::Upstream(format!("Failed to invoke git: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AppError::BadRequest(format!("Git clone failed: {stderr}")));
    }

    // Remove .git directory to ensure clean static-only workspace
    let git_dir = dest_dir.join(".git");
    let commit_sha = read_git_head_sha(dest_dir).await;
    if git_dir.exists() {
        let _ = fs::remove_dir_all(&git_dir);
    }

    let mut summary = scan_workspace_languages(dest_dir)?;
    summary.commit_sha = commit_sha;
    Ok(summary)
}

async fn read_git_head_sha(dest_dir: &Path) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dest_dir)
        .arg("rev-parse")
        .arg("HEAD")
        .output()
        .await
        .ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        None
    }
}

/// Extracts a ZIP archive from raw bytes safely into `dest_dir`.
pub fn extract_zip_safely(bytes: &[u8], dest_dir: &Path, max_total_bytes: u64) -> AppResult<ImportSummary> {
    extract_zip_reader(Cursor::new(bytes), dest_dir, max_total_bytes)
}

/// Extracts a ZIP archive from an on-disk file safely into `dest_dir` without buffering the whole archive in RAM.
pub fn extract_zip_from_file(zip_path: &Path, dest_dir: &Path, max_total_bytes: u64) -> AppResult<ImportSummary> {
    let file = fs::File::open(zip_path).map_err(|e| AppError::Internal(e.into()))?;
    extract_zip_reader(file, dest_dir, max_total_bytes)
}

fn extract_zip_reader<R: Read + Seek>(
    reader: R,
    dest_dir: &Path,
    max_total_bytes: u64,
) -> AppResult<ImportSummary> {
    if dest_dir.exists() {
        fs::remove_dir_all(dest_dir).map_err(|e| AppError::Internal(e.into()))?;
    }
    fs::create_dir_all(dest_dir).map_err(|e| AppError::Internal(e.into()))?;

    let mut archive =
        ZipArchive::new(reader).map_err(|e| AppError::BadRequest(format!("Invalid ZIP archive: {e}")))?;

    let mut accumulated_bytes: u64 = 0;

    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| AppError::BadRequest(format!("Corrupt ZIP entry: {e}")))?;

        if file.is_symlink() {
            return Err(AppError::BadRequest(
                "ZIP archives containing symlinks are rejected for security".to_string(),
            ));
        }

        let rel_path = sanitize_zip_rel_path(file.name())?;
        if rel_path.as_os_str().is_empty() {
            continue;
        }
        if rel_path.components().any(|c| {
            matches!(
                c.as_os_str().to_str(),
                Some("node_modules" | ".venv" | "venv" | "__pycache__" | "target" | ".git" | ".next")
            )
        }) {
            continue;
        }

        let target = dest_dir.join(&rel_path);
        if file.is_dir() {
            fs::create_dir_all(&target).map_err(|e| AppError::Internal(e.into()))?;
            continue;
        }

        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| AppError::Internal(e.into()))?;
        }

        accumulated_bytes = accumulated_bytes.saturating_add(file.size());
        if accumulated_bytes > max_total_bytes {
            return Err(AppError::BadRequest(format!(
                "Extracted archive exceeds maximum allowed size ({max_total_bytes} bytes)"
            )));
        }

        let mut out_file = fs::File::create(&target).map_err(|e| AppError::Internal(e.into()))?;
        std::io::copy(&mut file, &mut out_file)
            .map_err(|e| AppError::BadRequest(format!("Failed reading ZIP entry: {e}")))?;
    }

    scan_workspace_languages(dest_dir)
}

pub fn validate_git_url(provider: &str, url: &str) -> AppResult<()> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") {
        return Err(AppError::BadRequest(
            "Only HTTPS repository URLs are permitted".to_string(),
        ));
    }
    let expected_host = match provider {
        "github" => "github.com",
        "gitlab" => "gitlab.com",
        "bitbucket" => "bitbucket.org",
        _ => return Err(AppError::BadRequest("Unsupported git provider".to_string())),
    };
    let rest = trimmed.strip_prefix("https://").unwrap_or("");
    let host = rest.split('/').next().unwrap_or("").to_lowercase();
    if host != expected_host && !host.ends_with(&format!(".{expected_host}")) {
        return Err(AppError::BadRequest(format!(
            "Repository URL host '{host}' does not match provider '{provider}'"
        )));
    }
    Ok(())
}

pub fn sanitize_zip_rel_path(raw: &str) -> AppResult<PathBuf> {
    let path = Path::new(raw);
    let mut clean = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(p) => clean.push(p),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(AppError::BadRequest(format!(
                    "Unsafe path inside ZIP archive: {raw}"
                )));
            }
        }
    }
    Ok(clean)
}

pub fn scan_workspace_languages(root: &Path) -> AppResult<ImportSummary> {
    let mut file_count: i32 = 0;
    let mut total_bytes: i64 = 0;
    let mut detected: BTreeMap<String, i32> = BTreeMap::new();
    let mut unsupported: BTreeSet<String> = BTreeSet::new();

    for entry in WalkDir::new(root).into_iter().filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            continue;
        }
        let rel = path.strip_prefix(root).unwrap_or(path);
        if rel.components().any(|c| {
            matches!(
                c.as_os_str().to_str(),
                Some("node_modules" | ".venv" | "venv" | "__pycache__" | "target" | ".git")
            )
        }) {
            continue;
        }

        let meta = entry.metadata().map_err(|e| AppError::Internal(e.into()))?;
        file_count += 1;
        total_bytes += meta.len() as i64;

        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        match ext.as_str() {
            "py" => *detected.entry("python".to_string()).or_insert(0) += 1,
            "js" | "mjs" | "cjs" | "jsx" => *detected.entry("javascript".to_string()).or_insert(0) += 1,
            "ts" | "tsx" | "mts" | "cts" => *detected.entry("typescript".to_string()).or_insert(0) += 1,
            "java" => {
                unsupported.insert("java".to_string());
            }
            "go" => {
                unsupported.insert("go".to_string());
            }
            "cs" => {
                unsupported.insert("csharp".to_string());
            }
            "php" => {
                unsupported.insert("php".to_string());
            }
            "rb" => {
                unsupported.insert("ruby".to_string());
            }
            "cpp" | "cc" | "cxx" | "hpp" => {
                unsupported.insert("cpp".to_string());
            }
            "kt" | "kts" => {
                unsupported.insert("kotlin".to_string());
            }
            "swift" => {
                unsupported.insert("swift".to_string());
            }
            _ => {}
        }
    }

    Ok(ImportSummary {
        workspace_path: root.to_path_buf(),
        commit_sha: None,
        file_count,
        total_bytes,
        detected_languages: detected,
        unsupported_languages: unsupported.into_iter().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn rejects_zip_slip() {
        let mut buf = Vec::new();
        {
            let mut zw = zip::ZipWriter::new(Cursor::new(&mut buf));
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("../../etc/passwd", opts).unwrap();
            zw.write_all(b"evil").unwrap();
            zw.finish().unwrap();
        }
        let tmp = tempfile::tempdir().unwrap();
        let err = extract_zip_safely(&buf, &tmp.path().join("out"), 1024 * 1024).unwrap_err();
        assert!(matches!(err, AppError::BadRequest(_)));
    }

    #[test]
    fn extracts_valid_zip_and_detects_languages() {
        let mut buf = Vec::new();
        {
            let mut zw = zip::ZipWriter::new(Cursor::new(&mut buf));
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("app/main.py", opts).unwrap();
            zw.write_all(b"print('hello')").unwrap();
            zw.start_file("web/index.ts", opts).unwrap();
            zw.write_all(b"export const x = 1;").unwrap();
            zw.start_file("legacy/Main.java", opts).unwrap();
            zw.write_all(b"class Main {}").unwrap();
            zw.finish().unwrap();
        }
        let tmp = tempfile::tempdir().unwrap();
        let summary = extract_zip_safely(&buf, &tmp.path().join("repo"), 1024 * 1024).unwrap();
        assert_eq!(summary.file_count, 3);
        assert_eq!(summary.detected_languages.get("python"), Some(&1));
        assert_eq!(summary.detected_languages.get("typescript"), Some(&1));
        assert_eq!(summary.unsupported_languages, vec!["java".to_string()]);
    }

    #[test]
    fn validates_git_urls() {
        assert!(validate_git_url("github", "https://github.com/org/repo").is_ok());
        assert!(validate_git_url("github", "file:///etc/passwd").is_err());
        assert!(validate_git_url("github", "https://evil.com/org/repo").is_err());
    }
}
