//! Transparent decoding when an HTTP server sends a `Content-Encoding` we did not ask for
//! (`Accept-Encoding: identity`), so installers and binaries are not saved compressed.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

use flate2::read::{DeflateDecoder, MultiGzDecoder, ZlibDecoder};
use reqwest::header::{self, HeaderMap};

use crate::error::EngineError;
use crate::storage;

/// Response content coding recognized by the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Coding {
    #[default]
    Identity,
    Gzip,
    Deflate,
}

impl Coding {
    /// Parses a `Content-Encoding` header value (`gzip`, `x-gzip`, `deflate`, `identity`).
    pub(crate) fn parse(value: &str) -> Option<Self> {
        let mut out = None;
        for token in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let coding = match token.to_ascii_lowercase().as_str() {
                "identity" => continue,
                "gzip" | "x-gzip" => Self::Gzip,
                "deflate" => Self::Deflate,
                _ => return None,
            };
            if out.is_some() {
                // Chained encodings (e.g. `gzip, deflate`) are left untouched.
                return None;
            }
            out = Some(coding);
        }
        Some(out.unwrap_or(Self::Identity))
    }

    /// Reads `Content-Encoding` from HTTP response headers.
    pub(crate) fn from_headers(headers: &HeaderMap) -> Self {
        let mut combined = String::new();
        for v in headers.get_all(header::CONTENT_ENCODING) {
            let Ok(s) = v.to_str() else {
                return Self::Identity;
            };
            if !combined.is_empty() {
                combined.push(',');
            }
            combined.push_str(s);
        }
        if combined.is_empty() {
            return Self::Identity;
        }
        Self::parse(&combined).unwrap_or(Self::Identity)
    }
}

/// Files whose own format is already gzip-compressed (`.gz`, `.tgz`): some servers set
/// `Content-Encoding: gzip` on them by mistake, and decoding would strip their container.
pub(crate) fn keep_compressed(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gz") || e.eq_ignore_ascii_case("tgz"))
}

/// Decompresses `part_path` in place using a sibling temp file and atomic rename.
/// Returns the uncompressed byte count.
pub(crate) fn decode_file(part_path: &Path, coding: Coding) -> Result<u64, EngineError> {
    if coding == Coding::Identity {
        return std::fs::metadata(part_path)
            .map(|m| m.len())
            .map_err(|e| EngineError::from_io(&e, 0));
    }
    let temp_path = part_path.with_file_name(format!(
        "{}.decode",
        part_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("part")
    ));
    let res = decode_to_temp(part_path, &temp_path, coding);
    match res {
        Ok(written) => {
            if let Err(e) = storage::rename_replace(&temp_path, part_path) {
                let _ = std::fs::remove_file(&temp_path);
                return Err(EngineError::Io {
                    message: format!("cannot replace {}: {e}", part_path.display()),
                });
            }
            Ok(written)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&temp_path);
            Err(e)
        }
    }
}

fn decode_to_temp(part_path: &Path, temp_path: &Path, coding: Coding) -> Result<u64, EngineError> {
    let input = File::open(part_path).map_err(|e| EngineError::from_io(&e, 0))?;
    let mut reader = BufReader::new(input);
    let out_file = File::create(temp_path).map_err(|e| EngineError::from_io(&e, 0))?;
    let mut writer = BufWriter::new(out_file);
    let written = match coding {
        Coding::Identity => unreachable!(),
        Coding::Gzip => {
            let mut dec = MultiGzDecoder::new(reader);
            copy_exact(&mut dec, &mut writer, "gzip")?
        }
        Coding::Deflate => {
            // Try zlib-wrapped deflate (RFC 9110) first; some servers emit raw deflate.
            let first_attempt = {
                let mut dec = ZlibDecoder::new(&mut reader);
                copy_exact(&mut dec, &mut writer, "deflate")
            };
            match first_attempt {
                Ok(n) => n,
                Err(_) => {
                    drop(writer);
                    let input2 = File::open(part_path).map_err(|e| EngineError::from_io(&e, 0))?;
                    let out2 = File::create(temp_path).map_err(|e| EngineError::from_io(&e, 0))?;
                    let mut writer2 = BufWriter::new(out2);
                    let mut dec2 = DeflateDecoder::new(BufReader::new(input2));
                    let n = copy_exact(&mut dec2, &mut writer2, "deflate")?;
                    writer2.flush().map_err(|e| EngineError::from_io(&e, 0))?;
                    writer2
                        .get_ref()
                        .sync_all()
                        .map_err(|e| EngineError::from_io(&e, 0))?;
                    return Ok(n);
                }
            }
        }
    };
    writer.flush().map_err(|e| EngineError::from_io(&e, 0))?;
    writer
        .get_ref()
        .sync_all()
        .map_err(|e| EngineError::from_io(&e, 0))?;
    Ok(written)
}

fn copy_exact<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    label: &str,
) -> Result<u64, EngineError> {
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| EngineError::Io {
            message: format!("corrupt {label} response: {e}"),
        })?;
        if n == 0 {
            break;
        }
        writer
            .write_all(&buf[..n])
            .map_err(|e| EngineError::from_io(&e, 0))?;
        total += n as u64;
    }
    Ok(total)
}

/// Decodes a small in-memory response body when `coding` is `Gzip` or `Deflate` (bounded by `max`).
pub(crate) fn decode_bytes(
    bytes: &[u8],
    coding: Coding,
    max: usize,
) -> Result<Vec<u8>, EngineError> {
    if coding == Coding::Identity {
        return Ok(bytes.to_vec());
    }
    let decode_with = |mut r: Box<dyn Read>, label: &str| -> Result<Vec<u8>, EngineError> {
        let mut out = Vec::new();
        let mut buf = [0u8; 16 * 1024];
        loop {
            let n = r.read(&mut buf).map_err(|e| EngineError::Io {
                message: format!("corrupt {label} response: {e}"),
            })?;
            if n == 0 {
                return Ok(out);
            }
            if out.len() + n > max {
                return Err(EngineError::Unsupported {
                    message: "the file is too large".into(),
                });
            }
            out.extend_from_slice(&buf[..n]);
        }
    };
    match coding {
        Coding::Identity => Ok(bytes.to_vec()),
        Coding::Gzip => decode_with(Box::new(MultiGzDecoder::new(bytes)), "gzip"),
        Coding::Deflate => decode_with(Box::new(ZlibDecoder::new(bytes)), "deflate")
            .or_else(|_| decode_with(Box::new(DeflateDecoder::new(bytes)), "deflate")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::{DeflateEncoder, GzEncoder, ZlibEncoder};

    #[test]
    fn parses_content_encoding_headers() {
        assert_eq!(Coding::parse("gzip"), Some(Coding::Gzip));
        assert_eq!(Coding::parse(" X-GZIP "), Some(Coding::Gzip));
        assert_eq!(Coding::parse("deflate"), Some(Coding::Deflate));
        assert_eq!(Coding::parse("identity"), Some(Coding::Identity));
        assert_eq!(Coding::parse("gzip, identity"), Some(Coding::Gzip));
        assert_eq!(Coding::parse("gzip, deflate"), None);
        assert_eq!(Coding::parse("br"), None);

        let mut h = HeaderMap::new();
        h.insert(header::CONTENT_ENCODING, "gzip".parse().unwrap());
        assert_eq!(Coding::from_headers(&h), Coding::Gzip);
    }

    #[test]
    fn keeps_gz_and_tgz_archives_compressed() {
        assert!(keep_compressed(Path::new("archive.tar.gz")));
        assert!(keep_compressed(Path::new("backup.TGZ")));
        assert!(!keep_compressed(Path::new("installer.exe")));
        assert!(!keep_compressed(Path::new("payload.bin")));
    }

    #[test]
    fn decodes_gzip_and_deflate_files_and_rejects_corrupt_streams() {
        let dir = tempfile::tempdir().unwrap();
        let payload = b"MZ\x90\x00test-executable-payload".repeat(128);

        // Multi-member gzip
        let gz_path = dir.path().join("setup.exe.prismpart");
        let mut enc1 = GzEncoder::new(Vec::new(), Compression::default());
        enc1.write_all(&payload[..1024]).unwrap();
        let mut gz_bytes = enc1.finish().unwrap();
        let mut enc2 = GzEncoder::new(Vec::new(), Compression::default());
        enc2.write_all(&payload[1024..]).unwrap();
        gz_bytes.extend_from_slice(&enc2.finish().unwrap());
        std::fs::write(&gz_path, &gz_bytes).unwrap();
        let n = decode_file(&gz_path, Coding::Gzip).unwrap();
        assert_eq!(n as usize, payload.len());
        assert_eq!(std::fs::read(&gz_path).unwrap(), payload);

        // Zlib-wrapped deflate
        let zlib_path = dir.path().join("app.bin.prismpart");
        let mut zenc = ZlibEncoder::new(Vec::new(), Compression::default());
        zenc.write_all(&payload).unwrap();
        std::fs::write(&zlib_path, zenc.finish().unwrap()).unwrap();
        let n = decode_file(&zlib_path, Coding::Deflate).unwrap();
        assert_eq!(n as usize, payload.len());
        assert_eq!(std::fs::read(&zlib_path).unwrap(), payload);

        // Raw deflate
        let raw_path = dir.path().join("raw.bin.prismpart");
        let mut renc = DeflateEncoder::new(Vec::new(), Compression::default());
        renc.write_all(&payload).unwrap();
        std::fs::write(&raw_path, renc.finish().unwrap()).unwrap();
        let n = decode_file(&raw_path, Coding::Deflate).unwrap();
        assert_eq!(n as usize, payload.len());
        assert_eq!(std::fs::read(&raw_path).unwrap(), payload);

        // Corrupt / truncated gzip must fail and leave no temp decode file behind
        let bad_path = dir.path().join("bad.exe.prismpart");
        std::fs::write(&bad_path, &gz_bytes[..gz_bytes.len() / 2]).unwrap();
        assert!(decode_file(&bad_path, Coding::Gzip).is_err());
        assert!(!dir.path().join("bad.exe.prismpart.decode").exists());
    }

    #[test]
    fn decode_bytes_respects_max() {
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&vec![b'a'; 1024]).unwrap();
        let compressed = enc.finish().unwrap();
        assert_eq!(
            decode_bytes(&compressed, Coding::Gzip, 2048).unwrap().len(),
            1024
        );
        assert!(matches!(
            decode_bytes(&compressed, Coding::Gzip, 512),
            Err(EngineError::Unsupported { .. })
        ));
    }
}
