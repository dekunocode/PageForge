use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

/// 出力先と同じフォルダに一時ファイルを作成し、書き込み完了後に置換する。
pub fn write_atomic<F>(output_path: &Path, write_fn: F) -> io::Result<()>
where
    F: FnOnce(&Path) -> io::Result<()>,
{
    let full_path = if output_path.is_absolute() {
        output_path.to_path_buf()
    } else {
        std::env::current_dir()?.join(output_path)
    };

    let parent = full_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "保存先フォルダーを取得できません。"))?;

    fs::create_dir_all(parent)?;

    let file_name = full_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("output");
    let unique = format!(
        ".{}.{}.{}.tmp",
        file_name,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let temp_path: PathBuf = parent.join(unique);

    struct TempGuard<'a>(&'a Path);
    impl Drop for TempGuard<'_> {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0);
        }
    }
    let _guard = TempGuard(&temp_path);

    write_fn(&temp_path)?;
    if !temp_path.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "一時ファイルが作成されませんでした。",
        ));
    }

    // Windows では既存ファイルを上書きするため削除→リネーム、または File::rename
    #[cfg(windows)]
    if full_path.exists() {
        // 同一ボリューム上の置換。Windows の std::fs::rename は MoveFileExW(MOVEFILE_REPLACE_EXISTING) を呼ぶ。
        fs::rename(&temp_path, &full_path)?;
    } else {
        fs::rename(&temp_path, &full_path)?;
    }

    #[cfg(not(windows))]
    fs::rename(&temp_path, &full_path)?;

    Ok(())
}

/// バイト列を原子的に書き込むヘルパー。
pub fn write_bytes_atomic(output_path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_atomic(output_path, |tmp| {
        use std::io::Write;
        let mut f = File::create(tmp)?;
        f.write_all(bytes)?;
        f.sync_all()
    })
}
