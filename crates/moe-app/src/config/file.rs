//! 配置和会话快照共用的本机锁与原子写入。

use std::{
    fs::{self, File},
    io::{self, Write},
    path::Path,
};
use tempfile::NamedTempFile;

/// 缺失的文件与读取失败有不同的处理规则。
pub(crate) fn read(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(source) => Ok(Some(source)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// 持有独立文件锁，调用方可以选择等待或只尝试一次。
pub(crate) fn lock(path: &Path, name: &str, wait: bool) -> io::Result<Option<File>> {
    let directory = parent(path)?;
    fs::create_dir_all(directory)?;
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(directory.join(format!("{name}.lock")))?;
    if wait {
        file.lock()?;
    } else {
        match file.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
            Err(std::fs::TryLockError::Error(error)) => return Err(error),
        }
    }
    Ok(Some(file))
}

/// 首次创建模板，保留并发创建或用户已经保存的内容。
pub(crate) fn initialize(path: &Path, source: &str) -> io::Result<()> {
    if path.try_exists()? {
        return Ok(());
    }
    let temp = prepare(path, source)?;
    match temp.persist_noclobber(path) {
        Ok(_) => Ok(()),
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error.error),
    }
}

/// 在同一目录原子替换目标文件。
pub(crate) fn replace(path: &Path, source: &str) -> io::Result<()> {
    prepare(path, source)?
        .persist(path)
        .map_err(|error| error.error)?;
    Ok(())
}

fn prepare(path: &Path, source: &str) -> io::Result<NamedTempFile> {
    let directory = parent(path)?;
    fs::create_dir_all(directory)?;
    let mut temp = NamedTempFile::new_in(directory)?;
    temp.write_all(source.as_bytes())?;
    temp.as_file().sync_all()?;
    Ok(temp)
}

fn parent(path: &Path) -> io::Result<&Path> {
    path.parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no parent directory"))
}
