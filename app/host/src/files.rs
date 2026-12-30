//! Tiện ích quản lý tệp chia sẻ an toàn trong thư mục Documents\MeRemote
//! (ưu tiên OneDrive\Documents\MeRemote nếu máy dùng OneDrive) hoặc thư mục tùy chỉnh.

use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const MAX_UPLOAD_BYTES: usize = 200 * 1024 * 1024;

#[derive(Serialize)]
pub struct FileEntry {
    pub name: String,
    pub size: u64,
    pub mtime: f64,
}

/// Xác định thư mục Documents mặc định (ưu tiên OneDrive\Documents nếu tồn tại).
pub fn default_download_dir() -> PathBuf {
    let base_home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));

    if let Some(od) = std::env::var_os("OneDrive").map(PathBuf::from) {
        let od_docs = od.join("Documents");
        if od_docs.is_dir() {
            return od_docs.join("MeRemote");
        }
    }
    let home_od_docs = base_home.join("OneDrive").join("Documents");
    if home_od_docs.is_dir() {
        return home_od_docs.join("MeRemote");
    }
    base_home.join("Documents").join("MeRemote")
}

/// Loại bỏ toàn bộ dấu nháy đơn (') và nháy kép (") khỏi đường dẫn thư mục.
pub fn sanitize_dir_path(raw: &str) -> String {
    raw.chars()
        .filter(|&c| c != '"' && c != '\'')
        .collect::<String>()
        .trim()
        .to_string()
}

/// Trả về đường dẫn thư mục truyền tệp thực tế (đã tạo nếu chưa có).
pub fn download_dir(custom: &str) -> PathBuf {
    let cleaned = sanitize_dir_path(custom);
    let dir = if !cleaned.is_empty() {
        PathBuf::from(cleaned)
    } else {
        default_download_dir()
    };
    if fs::create_dir_all(&dir).is_ok() {
        return dir;
    }
    let fallback = default_download_dir();
    let _ = fs::create_dir_all(&fallback);
    fallback
}

pub fn sanitize_filename(raw: &str) -> String {
    let base = Path::new(raw)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("uploaded_file")
        .trim();
    let cleaned: String = base
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (c as u32) < 32 {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == ' ' || c == '.');
    if trimmed.is_empty() {
        "uploaded_file".to_string()
    } else {
        trimmed.chars().take(160).collect()
    }
}

pub fn unique_dest_path(custom: &str, filename: &str) -> PathBuf {
    let dir = download_dir(custom);
    let safe = sanitize_filename(filename);
    let candidate = dir.join(&safe);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(&safe);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    for i in 1..1000 {
        let alt_name = if ext.is_empty() {
            format!("{stem}_{i}")
        } else {
            format!("{stem}_{i}.{ext}")
        };
        let alt = dir.join(alt_name);
        if !alt.exists() {
            return alt;
        }
    }
    dir.join(format!("{stem}_{}", std::process::id()))
}

pub fn list_shared_files(custom: &str) -> Vec<FileEntry> {
    let dir = download_dir(custom);
    let mut items = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                if let Ok(meta) = entry.metadata() {
                    let mtime = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs_f64())
                        .unwrap_or(0.0);
                    items.push(FileEntry {
                        name: entry.file_name().to_string_lossy().to_string(),
                        size: meta.len(),
                        mtime,
                    });
                }
            }
        }
    }
    items.sort_by(|a, b| {
        b.mtime
            .partial_cmp(&a.mtime)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    items.truncate(50);
    items
}

pub fn resolve_shared_file(custom: &str, filename: &str) -> Option<PathBuf> {
    let dir = fs::canonicalize(download_dir(custom)).ok()?;
    let safe = sanitize_filename(filename);
    let target = fs::canonicalize(dir.join(safe)).ok()?;
    if target.parent() == Some(dir.as_path()) && target.is_file() {
        Some(target)
    } else {
        None
    }
}
