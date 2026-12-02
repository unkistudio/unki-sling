//! Build the tar.gz streamed to the remote staging directory.

use std::fs::File;
use std::io::{Seek, SeekFrom, Write};

use flate2::Compression;
use flate2::write::GzEncoder;
use tempfile::NamedTempFile;

use crate::deploy::plan::PlannedChange;
use crate::deploy::stage::StagedTree;
use crate::error::{Error, Result};

/// Create a compressed archive containing only the planned uploads.
///
/// The archive is written to disk rather than held in memory so large
/// deployments stream without a matching RAM spike.
pub fn build_archive(tree: &StagedTree, uploads: &[&PlannedChange]) -> Result<NamedTempFile> {
    let mut archive_file = tempfile::Builder::new()
        .prefix("unki-sling-upload-")
        .suffix(".tar.gz")
        .tempfile()
        .map_err(|e| Error::io(std::env::temp_dir(), e))?;

    {
        let encoder = GzEncoder::new(archive_file.as_file_mut(), Compression::default());
        let mut builder = tar::Builder::new(encoder);
        builder.mode(tar::HeaderMode::Deterministic);

        for change in uploads {
            let path = tree.abs_path(&change.rel_path);
            let metadata = std::fs::metadata(&path).map_err(|e| Error::io(&path, e))?;
            let mut file = File::open(&path).map_err(|e| Error::io(&path, e))?;

            let mut header = tar::Header::new_gnu();
            header.set_size(metadata.len());
            header.set_mode(if change.executable { 0o755 } else { 0o644 });
            header.set_mtime(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|duration| duration.as_secs())
                    .unwrap_or(0),
            );
            header.set_uid(0);
            header.set_gid(0);
            header.set_cksum();

            builder
                .append_data(&mut header, &change.rel_path, &mut file)
                .map_err(|e| Error::io(&path, e))?;
        }

        let encoder = builder
            .into_inner()
            .map_err(|e| Error::Deploy(format!("could not finalise archive: {e}")))?;
        encoder
            .finish()
            .map_err(|e| Error::Deploy(format!("could not compress archive: {e}")))?;
    }

    archive_file
        .as_file_mut()
        .flush()
        .map_err(|e| Error::io(archive_file.path(), e))?;
    archive_file
        .as_file_mut()
        .seek(SeekFrom::Start(0))
        .map_err(|e| Error::io(archive_file.path(), e))?;
    Ok(archive_file)
}

/// Number of entries in an archive file, used by tests.
#[cfg(test)]
fn archive_entries(path: &std::path::Path) -> Vec<String> {
    let decoder = flate2::read::GzDecoder::new(File::open(path).unwrap());
    let mut archive = tar::Archive::new(decoder);
    archive
        .entries()
        .unwrap()
        .map(|entry| {
            entry
                .unwrap()
                .path()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::models::NewlinePolicy;
    use crate::deploy::stage::stage;
    use crate::source::SourceFile;

    #[test]
    fn archive_contains_only_planned_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), b"a").unwrap();
        std::fs::write(dir.path().join("b.txt"), b"b").unwrap();
        let sources = vec![
            SourceFile {
                rel_path: "a.txt".into(),
                abs_path: dir.path().join("a.txt"),
                size: 1,
                executable: false,
            },
            SourceFile {
                rel_path: "b.txt".into(),
                abs_path: dir.path().join("b.txt"),
                size: 1,
                executable: false,
            },
        ];
        let tree = stage(&sources, NewlinePolicy::Preserve).unwrap();
        let a = PlannedChange {
            rel_path: "a.txt".into(),
            sha256: tree.file("a.txt").unwrap().sha256.clone(),
            size: 1,
            executable: false,
        };
        let archive = build_archive(&tree, &[&a]).unwrap();
        assert_eq!(archive_entries(archive.path()), vec!["a.txt"]);
    }
}
