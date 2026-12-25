//! 升级到 v0.7.3 后在后台清理应用数据目录中遗留的旧版视觉识别文件与数据库表。

use crate::debug_log::emit_debug_log;
use crate::storage::Storage;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 应用数据目录下需要删除的旧版视觉目录（固定清单，不做前缀匹配）
const LEGACY_VISION_DIRS: [&str; 3] = [
    "face-reference-uploads",
    "face-reference-library",
    "vision-models",
];

/// 应用数据目录下需要删除的旧版整库备份及其 SQLite 附属文件（固定清单）
const LEGACY_VISION_FILES: [&str; 4] = [
    "lanchat.vision-v5-backup.sqlite3",
    "lanchat.vision-v5-backup.sqlite3-wal",
    "lanchat.vision-v5-backup.sqlite3-shm",
    "lanchat.vision-v5-backup.sqlite3-journal",
];

/// 仅在清理出现失败或跳过时写入应用数据目录下的日志文件
pub const LEGACY_VISION_CLEANUP_LOG_FILE: &str = "legacy-vision-cleanup.log";

/// 清理日志文件体积上限（64 KB），超限时保留最新记录，避免长期重试把磁盘写满
const MAX_CLEANUP_LOG_BYTES: usize = 64 * 1024;

/// 记录单次应用数据目录旧视觉文件清理结果，便于调用方输出脱敏日志。
#[derive(Debug, Default)]
pub struct LegacyFileCleanupReport {
    pub removed: Vec<PathBuf>,
    pub skipped: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, String)>,
}

/// 仅在存在失败或跳过项时追加写入应用数据目录下的小日志文件（限 64 KB）。
///
/// 写日志失败静默忽略，不影响应用启动；调用方只传入固定顶层目标路径与错误原因，不记录人员姓名和单张照片路径。
pub fn append_cleanup_issues_log(app_dir: &Path, lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    let log_path = app_dir.join(LEGACY_VISION_CLEANUP_LOG_FILE);
    let timestamp = chrono::Utc::now().to_rfc3339();
    let mut combined = std::fs::read_to_string(&log_path).unwrap_or_default();
    for line in lines {
        combined.push_str(&format!("{timestamp} {line}\n"));
    }

    // 超出体积上限时从头按行截断，保证保留最新日志且不破坏 UTF-8 字符边界
    if combined.len() > MAX_CLEANUP_LOG_BYTES {
        let mut cut = combined.len() - MAX_CLEANUP_LOG_BYTES;
        while cut < combined.len() && !combined.is_char_boundary(cut) {
            cut += 1;
        }
        if let Some(newline_offset) = combined[cut..].find('\n') {
            cut += newline_offset + 1;
        }
        combined = combined[cut..].to_string();
    }

    let _ = std::fs::write(&log_path, combined);
}

/// 按固定清单删除应用数据目录下的旧版视觉目录与整库备份文件，不读取数据库 `photo_url` 以防误删用户原图。
///
/// 使用 `symlink_metadata` + `is_symlink()` 识别符号链接与 Windows junction，不跟随、记入 `skipped` 供用户手动处理；
/// 单项失败不中断，记录后供下次启动重试。
pub fn remove_legacy_vision_files(app_dir: &Path) -> LegacyFileCleanupReport {
    let mut report = LegacyFileCleanupReport::default();

    for dir_name in LEGACY_VISION_DIRS {
        let target = app_dir.join(dir_name);
        match std::fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                report.skipped.push(target);
            }
            Ok(metadata) if metadata.file_type().is_dir() => {
                match std::fs::remove_dir_all(&target) {
                    Ok(()) => report.removed.push(target),
                    Err(error) => report.failed.push((target, error.to_string())),
                }
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => report.failed.push((target, error.to_string())),
        }
    }

    for file_name in LEGACY_VISION_FILES {
        let target = app_dir.join(file_name);
        match std::fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                report.skipped.push(target);
            }
            Ok(metadata) if metadata.file_type().is_file() => match std::fs::remove_file(&target) {
                Ok(()) => report.removed.push(target),
                Err(error) => report.failed.push((target, error.to_string())),
            },
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => report.failed.push((target, error.to_string())),
        }
    }

    report
}

/// 在后台线程中依次清理应用数据目录中的旧视觉文件与数据库旧表，不阻塞应用启动。
///
/// 文件清理与数据库清理互不影响；失败和跳过记录写入 `<app_dir>/legacy-vision-cleanup.log`（仅在有异常时写入），
/// 不记录人员姓名和单张照片路径。
pub fn spawn_legacy_vision_data_cleanup(
    app: tauri::AppHandle,
    storage: Arc<Storage>,
    app_dir: PathBuf,
) {
    std::thread::spawn(move || {
        let mut issue_lines = Vec::new();

        // 1. 先按固定清单清理旧版视觉目录和整库备份文件
        let report = remove_legacy_vision_files(&app_dir);
        if !report.removed.is_empty() {
            let detail = report
                .removed
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(", ");
            emit_debug_log(
                &app,
                "info",
                "cleanup",
                "已清理旧版视觉数据文件",
                Some(detail),
            );
        }
        for path in report.skipped {
            let path_text = path.to_string_lossy().into_owned();
            issue_lines.push(format!(
                "[warn] 检测到旧版视觉路径为符号链接或目录联接，已跳过，需手动处理：{path_text}"
            ));
            emit_debug_log(
                &app,
                "warn",
                "cleanup",
                "检测到旧版视觉路径为符号链接或目录联接，已跳过，需手动处理",
                Some(path_text),
            );
        }
        for (path, error) in report.failed {
            let detail = format!("{}: {error}", path.to_string_lossy());
            issue_lines.push(format!(
                "[warn] 清理旧版视觉数据文件失败，将在下次启动重试：{detail}"
            ));
            emit_debug_log(
                &app,
                "warn",
                "cleanup",
                "清理旧版视觉数据文件失败，将在下次启动重试",
                Some(detail),
            );
        }

        // 2. 再清理数据库中的 18 张旧视觉表并执行 VACUUM
        match storage.purge_legacy_vision_data() {
            Ok(true) => {
                emit_debug_log(
                    &app,
                    "info",
                    "cleanup",
                    "已清理旧版视觉数据库表并压缩数据库",
                    None,
                );
            }
            Ok(false) => {}
            Err(error) => {
                issue_lines.push(format!(
                    "[warn] 清理旧版视觉数据库失败，将在下次启动重试：{error}"
                ));
                emit_debug_log(
                    &app,
                    "warn",
                    "cleanup",
                    "清理旧版视觉数据库失败，将在下次启动重试",
                    Some(error),
                );
            }
        }

        // 3. 仅在存在失败或跳过项时落盘到应用数据目录的小日志文件
        append_cleanup_issues_log(&app_dir, &issue_lines);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_legacy_vision_files_removes_only_listed_items() {
        let root = tempfile::tempdir().expect("create temp root");
        let app_dir = root.path().join("app-data");
        let external_photos = root.path().join("user-photos");
        std::fs::create_dir_all(&app_dir).expect("create app_dir");
        std::fs::create_dir_all(&external_photos).expect("create external_photos");

        // 构造待清理的 3 个视觉目录和 4 个旧整库备份相关文件
        let legacy_dirs = [
            app_dir.join("face-reference-uploads"),
            app_dir.join("face-reference-library"),
            app_dir.join("vision-models"),
        ];
        for dir in &legacy_dirs {
            std::fs::create_dir_all(dir).expect("create legacy dir");
            std::fs::write(dir.join("sample.bin"), b"legacy").expect("write legacy dir file");
        }
        let legacy_files = [
            app_dir.join("lanchat.vision-v5-backup.sqlite3"),
            app_dir.join("lanchat.vision-v5-backup.sqlite3-wal"),
            app_dir.join("lanchat.vision-v5-backup.sqlite3-shm"),
            app_dir.join("lanchat.vision-v5-backup.sqlite3-journal"),
        ];
        for file in &legacy_files {
            std::fs::write(file, b"backup").expect("write legacy backup file");
        }

        // 构造必须完整保留的应用文件与应用目录外的用户原图
        let main_db = app_dir.join("lanchat.sqlite3");
        let pets_dir = app_dir.join("desktop-pets").join("frog-buddy");
        let pet_settings = app_dir.join("desktop-pet-settings.json");
        let user_original = external_photos.join("origin.jpg");
        std::fs::write(&main_db, b"sqlite").expect("write main db");
        std::fs::create_dir_all(&pets_dir).expect("create pets dir");
        std::fs::write(pets_dir.join("manifest.json"), b"{}").expect("write pet manifest");
        std::fs::write(&pet_settings, b"{}").expect("write pet settings");
        std::fs::write(&user_original, b"user-photo").expect("write external user photo");

        let first = remove_legacy_vision_files(&app_dir);
        assert_eq!(first.removed.len(), 7);
        assert!(first.skipped.is_empty(), "unexpected skipped: {:?}", first.skipped);
        assert!(first.failed.is_empty(), "unexpected failures: {:?}", first.failed);
        for dir in &legacy_dirs {
            assert!(!dir.exists(), "legacy dir should be removed: {:?}", dir);
        }
        for file in &legacy_files {
            assert!(!file.exists(), "legacy file should be removed: {:?}", file);
        }
        assert!(main_db.exists());
        assert!(pets_dir.join("manifest.json").exists());
        assert!(pet_settings.exists());
        assert!(user_original.exists());

        // 幂等性：再次执行无删除、无跳过、无失败
        let second = remove_legacy_vision_files(&app_dir);
        assert!(second.removed.is_empty());
        assert!(second.skipped.is_empty());
        assert!(second.failed.is_empty());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn remove_legacy_vision_files_continues_after_failure() {
        use std::os::windows::fs::OpenOptionsExt;

        let root = tempfile::tempdir().expect("create temp root");
        let app_dir = root.path().join("app-data");
        let uploads_dir = app_dir.join("face-reference-uploads");
        let library_dir = app_dir.join("face-reference-library");
        let models_dir = app_dir.join("vision-models");
        std::fs::create_dir_all(&uploads_dir).expect("create uploads dir");
        std::fs::create_dir_all(&library_dir).expect("create library dir");
        std::fs::create_dir_all(&models_dir).expect("create models dir");

        let locked_file = uploads_dir.join("locked.jpg");
        std::fs::write(&locked_file, b"in-use").expect("write locked file");
        std::fs::write(library_dir.join("a.jpg"), b"lib").expect("write library file");
        std::fs::write(models_dir.join("m.onnx"), b"model").expect("write model file");
        let backup = app_dir.join("lanchat.vision-v5-backup.sqlite3");
        std::fs::write(&backup, b"backup").expect("write backup");

        // 独占打开锁定 face-reference-uploads 内文件，模拟文件被外部进程占用
        let lock_handle = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&locked_file)
            .expect("lock file with share_mode(0)");

        let first = remove_legacy_vision_files(&app_dir);
        assert_eq!(
            first.failed.len(),
            1,
            "only locked dir should fail, got: {:?}",
            first.failed
        );
        assert_eq!(first.failed[0].0, uploads_dir);
        assert!(!library_dir.exists(), "other legacy dirs should still be removed");
        assert!(!models_dir.exists(), "other legacy dirs should still be removed");
        assert!(!backup.exists(), "legacy backup should still be removed");

        // 释放占用后再次清理应成功
        drop(lock_handle);
        let second = remove_legacy_vision_files(&app_dir);
        assert_eq!(second.removed, vec![uploads_dir.clone()]);
        assert!(second.failed.is_empty(), "retry should succeed: {:?}", second.failed);
        assert!(!uploads_dir.exists());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn remove_legacy_vision_files_skips_junction_and_keeps_external_files() {
        let root = tempfile::tempdir().expect("create temp root");
        let app_dir = root.path().join("app-data");
        let external_dir = root.path().join("external-user-dir");
        std::fs::create_dir_all(&app_dir).expect("create app_dir");
        std::fs::create_dir_all(&external_dir).expect("create external_dir");

        let external_file = external_dir.join("important.jpg");
        std::fs::write(&external_file, b"do-not-delete").expect("write external file");

        let junction_path = app_dir.join("face-reference-uploads");
        let output = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction_path)
            .arg(&external_dir)
            .output()
            .expect("invoke mklink /J");
        assert!(output.status.success(), "mklink /J must succeed");

        // 同时放一个普通的旧备份文件，验证遇到 junction 跳过时不影响其他合法项清理
        let backup = app_dir.join("lanchat.vision-v5-backup.sqlite3");
        std::fs::write(&backup, b"backup").expect("write backup");

        let report = remove_legacy_vision_files(&app_dir);
        assert_eq!(report.skipped, vec![junction_path.clone()]);
        assert_eq!(report.removed, vec![backup.clone()]);
        assert!(report.failed.is_empty(), "unexpected failures: {:?}", report.failed);
        assert!(
            std::fs::symlink_metadata(&junction_path).is_ok(),
            "junction itself should be skipped rather than deleted"
        );
        assert_eq!(
            std::fs::read(&external_file).expect("external file must remain readable"),
            b"do-not-delete"
        );
        assert!(!backup.exists());

        // 测试结束前先拆掉 junction 本身，避免 tempdir 删除时异常
        let _ = std::fs::remove_dir(&junction_path);
    }

    #[test]
    fn cleanup_issue_log_is_not_created_when_empty() {
        let root = tempfile::tempdir().expect("create temp root");
        append_cleanup_issues_log(root.path(), &[]);
        assert!(!root.path().join(LEGACY_VISION_CLEANUP_LOG_FILE).exists());
    }

    #[test]
    fn cleanup_issue_log_writes_and_caps_size() {
        let root = tempfile::tempdir().expect("create temp root");
        let log_path = root.path().join(LEGACY_VISION_CLEANUP_LOG_FILE);

        append_cleanup_issues_log(
            root.path(),
            &[
                "[warn] 已跳过，需手动处理：face-reference-uploads".to_string(),
                "[warn] 清理失败：vision-models: permission denied".to_string(),
            ],
        );
        let first_text = std::fs::read_to_string(&log_path).expect("read cleanup log");
        assert!(first_text.contains("已跳过，需手动处理"));
        assert!(first_text.contains("vision-models: permission denied"));

        // 连续写入超过上限的日志，验证文件大小受限且保留最新记录
        let big_line = format!("[warn] 重复失败记录 {}", "x".repeat(400));
        let many_lines = (0..220)
            .map(|i| format!("{big_line} #{i}"))
            .collect::<Vec<_>>();
        append_cleanup_issues_log(root.path(), &many_lines);

        let capped = std::fs::read_to_string(&log_path).expect("read capped cleanup log");
        assert!(capped.len() <= MAX_CLEANUP_LOG_BYTES);
        assert!(capped.contains("#219"));
    }
}
