use std::{
    fs,
    io::{Cursor, Write},
    path::Path,
};

use base64::Engine;
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;

use crate::error::{AppError, AppResult};

#[derive(Debug, Deserialize)]
pub struct GithubPrRequest {
    pub owner: String,
    pub repo: String,
    pub base_branch: String,
    pub branch_name: String,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Serialize)]
pub struct GithubPrResponse {
    pub pr_number: u64,
    pub html_url: String,
    pub branch_name: String,
}

/// Packages a generated Rust directory into an in-memory ZIP archive.
pub fn build_zip_from_dir(target_dir: &Path) -> AppResult<Vec<u8>> {
    if !target_dir.exists() {
        return Err(AppError::NotFound("Generated workspace does not exist".to_string()));
    }
    let mut buf = Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        for entry in WalkDir::new(target_dir).into_iter().filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                continue;
            }
            let rel = path.strip_prefix(target_dir).unwrap_or(path);
            if rel.components().any(|c| c.as_os_str() == "target") {
                continue;
            }
            let name = rel.to_string_lossy().replace('\\', "/");
            zw.start_file(name, opts)
                .map_err(|e| AppError::Internal(e.into()))?;
            let bytes = fs::read(path).map_err(|e| AppError::Internal(e.into()))?;
            zw.write_all(&bytes).map_err(|e| AppError::Internal(e.into()))?;
        }
        zw.finish().map_err(|e| AppError::Internal(e.into()))?;
    }
    Ok(buf.into_inner())
}

/// Creates a real branch, commits generated Rust files via GitHub Git Data API, and opens a Pull Request.
pub async fn create_github_pull_request(
    http: &reqwest::Client,
    github_token: &str,
    target_dir: &Path,
    req: &GithubPrRequest,
) -> AppResult<GithubPrResponse> {
    let api = "https://api.github.com";
    let auth = format!("Bearer {github_token}");

    // 1. Get base branch SHA
    let ref_resp = http
        .get(format!("{api}/repos/{}/{}/git/ref/heads/{}", req.owner, req.repo, req.base_branch))
        .header("Authorization", &auth)
        .header("User-Agent", "Rustify-Platform/0.1")
        .send()
        .await
        .map_err(|e| AppError::Upstream(format!("GitHub API error: {e}")))?;

    if !ref_resp.status().is_success() {
        let msg = ref_resp.text().await.unwrap_or_default();
        return Err(AppError::Upstream(format!("Failed to read base branch: {msg}")));
    }
    let ref_json: serde_json::Value = ref_resp.json().await.map_err(|e| AppError::Upstream(e.to_string()))?;
    let base_sha = ref_json["object"]["sha"]
        .as_str()
        .ok_or_else(|| AppError::Upstream("Missing base commit SHA from GitHub".to_string()))?
        .to_string();

    // 2. Create blobs & tree items for generated files
    let mut tree_entries = Vec::new();
    for entry in WalkDir::new(target_dir).into_iter().filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            continue;
        }
        let rel = path.strip_prefix(target_dir).unwrap_or(path);
        if rel.components().any(|c| c.as_os_str() == "target") {
            continue;
        }
        let rel_str = format!("rustify-migrated/{}", rel.to_string_lossy().replace('\\', "/"));
        let content_bytes = fs::read(path).map_err(|e| AppError::Internal(e.into()))?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(content_bytes);

        let blob_resp = http
            .post(format!("{api}/repos/{}/{}/git/blobs", req.owner, req.repo))
            .header("Authorization", &auth)
            .header("User-Agent", "Rustify-Platform/0.1")
            .json(&serde_json::json!({ "content": b64, "encoding": "base64" }))
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("GitHub blob upload error: {e}")))?;

        if !blob_resp.status().is_success() {
            let msg = blob_resp.text().await.unwrap_or_default();
            return Err(AppError::Upstream(format!("GitHub blob failed: {msg}")));
        }
        let blob_json: serde_json::Value = blob_resp.json().await.map_err(|e| AppError::Upstream(e.to_string()))?;
        let blob_sha = blob_json["sha"]
            .as_str()
            .ok_or_else(|| AppError::Upstream("Missing blob SHA".to_string()))?;

        tree_entries.push(serde_json::json!({
            "path": rel_str,
            "mode": "100644",
            "type": "blob",
            "sha": blob_sha
        }));
    }

    // 3. Create tree
    let tree_resp = http
        .post(format!("{api}/repos/{}/{}/git/trees", req.owner, req.repo))
        .header("Authorization", &auth)
        .header("User-Agent", "Rustify-Platform/0.1")
        .json(&serde_json::json!({ "base_tree": base_sha, "tree": tree_entries }))
        .send()
        .await
        .map_err(|e| AppError::Upstream(format!("GitHub tree error: {e}")))?;
    if !tree_resp.status().is_success() {
        let msg = tree_resp.text().await.unwrap_or_default();
        return Err(AppError::Upstream(format!("GitHub tree failed: {msg}")));
    }
    let tree_json: serde_json::Value = tree_resp.json().await.map_err(|e| AppError::Upstream(e.to_string()))?;
    let tree_sha = tree_json["sha"].as_str().unwrap_or_default();

    // 4. Create commit
    let commit_resp = http
        .post(format!("{api}/repos/{}/{}/git/commits", req.owner, req.repo))
        .header("Authorization", &auth)
        .header("User-Agent", "Rustify-Platform/0.1")
        .json(&serde_json::json!({
            "message": req.title,
            "tree": tree_sha,
            "parents": [base_sha]
        }))
        .send()
        .await
        .map_err(|e| AppError::Upstream(format!("GitHub commit error: {e}")))?;
    if !commit_resp.status().is_success() {
        let msg = commit_resp.text().await.unwrap_or_default();
        return Err(AppError::Upstream(format!("GitHub commit failed: {msg}")));
    }
    let commit_json: serde_json::Value = commit_resp.json().await.map_err(|e| AppError::Upstream(e.to_string()))?;
    let commit_sha = commit_json["sha"].as_str().unwrap_or_default();

    // 5. Create branch ref
    let create_ref_resp = http
        .post(format!("{api}/repos/{}/{}/git/refs", req.owner, req.repo))
        .header("Authorization", &auth)
        .header("User-Agent", "Rustify-Platform/0.1")
        .json(&serde_json::json!({
            "ref": format!("refs/heads/{}", req.branch_name),
            "sha": commit_sha
        }))
        .send()
        .await
        .map_err(|e| AppError::Upstream(format!("GitHub ref creation error: {e}")))?;
    if !create_ref_resp.status().is_success() {
        let msg = create_ref_resp.text().await.unwrap_or_default();
        return Err(AppError::Upstream(format!("GitHub branch creation failed: {msg}")));
    }

    // 6. Open PR
    let pr_resp = http
        .post(format!("{api}/repos/{}/{}/pulls", req.owner, req.repo))
        .header("Authorization", &auth)
        .header("User-Agent", "Rustify-Platform/0.1")
        .json(&serde_json::json!({
            "title": req.title,
            "body": req.body,
            "head": req.branch_name,
            "base": req.base_branch
        }))
        .send()
        .await
        .map_err(|e| AppError::Upstream(format!("GitHub PR creation error: {e}")))?;

    if !pr_resp.status().is_success() {
        let msg = pr_resp.text().await.unwrap_or_default();
        return Err(AppError::Upstream(format!("GitHub PR failed: {msg}")));
    }
    let pr_json: serde_json::Value = pr_resp.json().await.map_err(|e| AppError::Upstream(e.to_string()))?;

    Ok(GithubPrResponse {
        pr_number: pr_json["number"].as_u64().unwrap_or(0),
        html_url: pr_json["html_url"].as_str().unwrap_or_default().to_string(),
        branch_name: req.branch_name.clone(),
    })
}
