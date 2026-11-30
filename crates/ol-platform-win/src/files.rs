use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

use ol_platform_api::{FileReader, FileWriter};
use time::OffsetDateTime;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsFiles;

impl FileReader for WindowsFiles {
    fn exists(&self, path: &str) -> bool {
        Path::new(path).exists()
    }

    fn size(&self, path: &str) -> io::Result<u64> {
        Ok(fs::metadata(path)?.len())
    }

    fn modified(&self, path: &str) -> io::Result<OffsetDateTime> {
        Ok(fs::metadata(path)?.modified()?.into())
    }

    fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        fs::read(path)
    }

    fn read_range(&self, path: &str, from: u64, length: u64) -> io::Result<Vec<u8>> {
        let mut file = fs::File::open(path)?;
        file.seek(SeekFrom::Start(from))?;
        let mut bytes = Vec::new();
        file.take(length).read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    // The handle is the link itself, never its target, so what is read is what was checked.
    fn read_plain_range(&self, path: &str, from: u64, length: u64) -> io::Result<Option<Vec<u8>>> {
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

        let mut file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let metadata = file.metadata()?;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 || !metadata.is_file() {
            return Ok(None);
        }
        file.seek(SeekFrom::Start(from))?;
        let mut bytes = Vec::new();
        file.take(length).read_to_end(&mut bytes)?;
        Ok(Some(bytes))
    }

    fn list(&self, folder: &str) -> io::Result<Vec<String>> {
        fs::read_dir(folder)?
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect()
    }

    // A drive path, or a share as \\server\share: the form a process path is given in, so the two compare.
    fn resolved(&self, folder: &str) -> Option<String> {
        let real = fs::canonicalize(folder).ok()?;
        let real = real.to_string_lossy();
        Some(if let Some(share) = real.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{share}")
        } else {
            real.strip_prefix(r"\\?\").unwrap_or(&real).to_owned()
        })
    }
}

impl FileWriter for WindowsFiles {
    fn write_atomic(&self, files: &[(&str, &[u8])]) -> io::Result<()> {
        let staged: Vec<(&Path, &[u8])> = files
            .iter()
            .map(|(path, bytes)| (Path::new(*path), *bytes))
            .collect();
        ol_platform_api::atomic::write_files(&staged)
    }
}
