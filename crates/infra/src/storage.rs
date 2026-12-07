//! Local file system: real preallocation and positional writes, so there is no merge step.

use std::{
    fs::{self, File},
    path::Path,
    sync::Arc,
};

use fs4::FileExt as _;
use hizir_core::{
    domain::StorageError,
    ports::{FileSink, Storage},
};

#[derive(Debug, Default, Clone, Copy)]
pub struct LocalStorage;

impl Storage for LocalStorage {
    fn create(&self, path: &Path, size: Option<u64>) -> Result<Arc<dyn FileSink>, StorageError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)?;
        preallocate(&file, size)?;
        Ok(Arc::new(PositionalFile { file }))
    }

    fn create_new(
        &self,
        path: &Path,
        size: Option<u64>,
    ) -> Result<Option<Arc<dyn FileSink>>, StorageError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = match File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path)
        {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        if let Err(error) = preallocate(&file, size) {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(error);
        }
        Ok(Some(Arc::new(PositionalFile { file })))
    }

    fn open(&self, path: &Path) -> Result<Arc<dyn FileSink>, StorageError> {
        let file = File::options().read(true).write(true).open(path)?;
        Ok(Arc::new(PositionalFile { file }))
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), StorageError> {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(from, to)?;
        Ok(())
    }

    fn available_space(&self, directory: &Path) -> Result<u64, StorageError> {
        // The target folder may not exist yet; ask the closest existing ancestor.
        let existing = directory
            .ancestors()
            .find(|path| path.exists())
            .unwrap_or(directory);
        Ok(fs4::available_space(existing)?)
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn remove(&self, path: &Path) -> Result<(), StorageError> {
        match fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }
}

#[derive(Debug)]
struct PositionalFile {
    file: File,
}

fn preallocate(file: &File, size: Option<u64>) -> Result<(), StorageError> {
    if let Some(size) = size.filter(|size| *size > 0) {
        // fallocate / F_PREALLOCATE / SetFileInformationByHandle. If the file system cannot
        // preallocate, a sparse file of the right length still lets every part write in place.
        if file.allocate(size).is_err() || file.metadata()?.len() < size {
            file.set_len(size)?;
        }
    }
    Ok(())
}

impl FileSink for PositionalFile {
    fn write_at(&self, offset: u64, data: &[u8]) -> Result<(), StorageError> {
        write_all_at(&self.file, offset, data)?;
        Ok(())
    }

    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<usize, StorageError> {
        Ok(read_at(&self.file, offset, buffer)?)
    }

    fn sync(&self) -> Result<(), StorageError> {
        Ok(self.file.sync_data()?)
    }
}

#[cfg(unix)]
fn write_all_at(file: &File, offset: u64, data: &[u8]) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(file, data, offset)
}

#[cfg(unix)]
fn read_at(file: &File, offset: u64, buffer: &mut [u8]) -> std::io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buffer, offset)
}

#[cfg(windows)]
fn write_all_at(file: &File, mut offset: u64, mut data: &[u8]) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !data.is_empty() {
        let written = file.seek_write(data, offset)?;
        if written == 0 {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        data = &data[written..];
        offset += written as u64;
    }
    Ok(())
}

#[cfg(windows)]
fn read_at(file: &File, offset: u64, buffer: &mut [u8]) -> std::io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buffer, offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preallocates_and_writes_out_of_order() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("nested/file.bin");
        let sink = LocalStorage.create(&path, Some(10)).unwrap();
        sink.write_at(5, b"world").unwrap();
        sink.write_at(0, b"hello").unwrap();
        sink.sync().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"helloworld");
        let mut buffer = [0u8; 5];
        assert_eq!(sink.read_at(5, &mut buffer).unwrap(), 5);
        assert_eq!(&buffer, b"world");
    }

    #[test]
    fn space_of_missing_folder_uses_ancestor() {
        let directory = tempfile::tempdir().unwrap();
        assert!(
            LocalStorage
                .available_space(&directory.path().join("a/b"))
                .unwrap()
                > 0
        );
    }
}
