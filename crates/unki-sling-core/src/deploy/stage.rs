//! Stage source files into a temporary tree, applying the newline policy and
//! hashing the exact bytes that will be uploaded.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use tempfile::TempDir;

use crate::config::models::NewlinePolicy;
use crate::deploy::paths::validate_remote_rel;
use crate::error::{Error, Result};
use crate::source::{SourceFile, is_text_path};

/// A file in the staged tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedFile {
    pub rel_path: String,
    pub sha256: String,
    pub size: u64,
    pub executable: bool,
}

/// Temporary staging directory plus metadata. Dropping it removes the files.
#[derive(Debug)]
pub struct StagedTree {
    dir: TempDir,
    files: Vec<StagedFile>,
}

impl StagedTree {
    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    pub fn files(&self) -> &[StagedFile] {
        &self.files
    }

    pub fn file(&self, rel_path: &str) -> Option<&StagedFile> {
        self.files.iter().find(|file| file.rel_path == rel_path)
    }

    pub fn abs_path(&self, rel_path: &str) -> PathBuf {
        self.dir.path().join(rel_path)
    }

    pub fn by_path(&self) -> HashMap<&str, &StagedFile> {
        self.files
            .iter()
            .map(|file| (file.rel_path.as_str(), file))
            .collect()
    }

    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }
}

/// Copy every source file into a fresh temporary directory.
pub fn stage(files: &[SourceFile], newline: NewlinePolicy) -> Result<StagedTree> {
    let dir = tempfile::Builder::new()
        .prefix("unki-sling-stage-")
        .tempdir()
        .map_err(|e| Error::io(std::env::temp_dir(), e))?;
    let mut staged = Vec::with_capacity(files.len());

    for source in files {
        validate_remote_rel(&source.rel_path)?;
        let destination = dir.path().join(&source.rel_path);
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent).map_err(|e| Error::io(parent, e))?;
        }

        let convert = newline == NewlinePolicy::Lf && is_text_path(&source.rel_path);
        let (sha256, size) = copy_and_hash(&source.abs_path, &destination, convert)?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = if source.executable { 0o755 } else { 0o644 };
            let permissions = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(&destination, permissions)
                .map_err(|e| Error::io(&destination, e))?;
        }

        staged.push(StagedFile {
            rel_path: source.rel_path.clone(),
            sha256,
            size,
            executable: source.executable,
        });
    }

    staged.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    Ok(StagedTree { dir, files: staged })
}

fn copy_and_hash(source: &Path, destination: &Path, convert: bool) -> Result<(String, u64)> {
    let input = File::open(source).map_err(|e| Error::io(source, e))?;
    let output = File::create(destination).map_err(|e| Error::io(destination, e))?;
    let mut reader = BufReader::with_capacity(64 * 1024, input);
    let mut writer = BufWriter::with_capacity(64 * 1024, output);
    let mut hasher = Sha256::new();
    let mut written = 0u64;

    if convert {
        written += copy_with_lf(&mut reader, &mut writer, &mut hasher)
            .map_err(|e| Error::io(destination, e))?;
    } else {
        let mut buffer = vec![0u8; 64 * 1024];
        loop {
            let read = reader.read(&mut buffer).map_err(|e| Error::io(source, e))?;
            if read == 0 {
                break;
            }
            writer
                .write_all(&buffer[..read])
                .map_err(|e| Error::io(destination, e))?;
            hasher.update(&buffer[..read]);
            written += read as u64;
        }
    }

    writer.flush().map_err(|e| Error::io(destination, e))?;
    writer
        .get_ref()
        .sync_all()
        .map_err(|e| Error::io(destination, e))?;

    Ok((hex(&hasher.finalize()), written))
}

/// Convert CRLF to LF while preserving lone CR bytes.
fn copy_with_lf(
    reader: &mut impl Read,
    writer: &mut impl Write,
    hasher: &mut Sha256,
) -> std::io::Result<u64> {
    let mut buffer = vec![0u8; 64 * 1024];
    let mut output = Vec::with_capacity(buffer.len() + 1);
    let mut carry_cr = false;
    let mut written = 0u64;

    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        output.clear();
        for &byte in &buffer[..read] {
            if carry_cr {
                if byte == b'\n' {
                    output.push(b'\n');
                    carry_cr = false;
                    continue;
                }
                output.push(b'\r');
                carry_cr = false;
            }
            if byte == b'\r' {
                carry_cr = true;
            } else {
                output.push(byte);
            }
        }
        if !output.is_empty() {
            writer.write_all(&output)?;
            hasher.update(&output);
            written += output.len() as u64;
        }
    }

    if carry_cr {
        writer.write_all(b"\r")?;
        hasher.update(b"\r");
        written += 1;
    }
    Ok(written)
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn source(root: &Path, name: &str, contents: &[u8]) -> SourceFile {
        let path = root.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, contents).unwrap();
        SourceFile {
            rel_path: name.into(),
            abs_path: path,
            size: contents.len() as u64,
            executable: false,
        }
    }

    #[test]
    fn preserve_keeps_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let file = source(dir.path(), "a.php", b"one\r\ntwo\r\n");
        let tree = stage(&[file], NewlinePolicy::Preserve).unwrap();
        let bytes = fs::read(tree.abs_path("a.php")).unwrap();
        assert_eq!(bytes, b"one\r\ntwo\r\n");
        assert_eq!(tree.files()[0].size, 10);
    }

    #[test]
    fn lf_policy_converts_text_only() {
        let dir = tempfile::tempdir().unwrap();
        let text = source(dir.path(), "a.php", b"one\r\ntwo\r\n");
        let binary = source(dir.path(), "image.png", b"ab\r\ncd");
        let tree = stage(&[text, binary], NewlinePolicy::Lf).unwrap();
        assert_eq!(fs::read(tree.abs_path("a.php")).unwrap(), b"one\ntwo\n");
        assert_eq!(fs::read(tree.abs_path("image.png")).unwrap(), b"ab\r\ncd");
    }

    #[test]
    fn lone_carriage_returns_survive() {
        let dir = tempfile::tempdir().unwrap();
        let file = source(dir.path(), "a.txt", b"a\rb\r\nc");
        let tree = stage(&[file], NewlinePolicy::Lf).unwrap();
        assert_eq!(fs::read(tree.abs_path("a.txt")).unwrap(), b"a\rb\nc");
    }

    #[test]
    fn hashes_describe_staged_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let file = source(dir.path(), "a.txt", b"x\r\n");
        let tree = stage(&[file], NewlinePolicy::Lf).unwrap();
        let expected = {
            let mut hasher = Sha256::new();
            hasher.update(b"x\n");
            hex(&hasher.finalize())
        };
        assert_eq!(tree.files()[0].sha256, expected);
    }

    #[test]
    fn rejects_escaping_paths() {
        let dir = tempfile::tempdir().unwrap();
        let file = source(dir.path(), "safe.txt", b"x");
        let mut bad = file;
        bad.rel_path = "../escape.txt".into();
        assert!(stage(&[bad], NewlinePolicy::Preserve).is_err());
    }
}
