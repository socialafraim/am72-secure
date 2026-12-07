//! Package container: the stub player with the encrypted content appended, so
//! the recipient gets one file to double-click (ADR-0010).
//!
//! Layout, from the start of the file:
//!
//! ```text
//! [ stub player bytes                      ]
//! [ encrypted payload (AES-256-GCM)        ]
//! [ metadata JSON (plaintext)              ]
//! [ payload_len : u64 little endian        ]
//! [ meta_len    : u64 little endian        ]
//! [ magic       : b"UDRM_PKG_V2" (11 bytes) ]
//! ```
//!
//! The magic string is the owner's blueprint's, kept byte for byte so the format
//! matches what he asked for. The metadata carries the two masked secrets the
//! blueprint specifies; ADR-0011 records that model and its stated limitation.

#![forbid(unsafe_code)]

use am72_core::{Am72Error, Code};
use am72_crypto::Binding;
use serde::{Deserialize, Serialize};

/// Footer magic, checked before anything else is parsed.
pub const MAGIC: &[u8; 11] = b"UDRM_PKG_V2";
/// Bytes of the fixed-size tail: payload length, metadata length, magic.
pub const FOOTER_LEN: usize = 8 + 8 + MAGIC.len();
/// Container version written by this build.
pub const FORMAT_VERSION: u16 = 1;

/// What a package says about itself. Plaintext: none of it is secret, and the
/// player needs the prompt and the watermark text before it can ask for a code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Metadata {
    /// Container version, so a newer reader can refuse an older layout.
    pub format_version: u16,
    /// Original file name, shown to the recipient.
    pub filename: String,
    /// Original extension, which decides the viewer.
    pub ext: String,
    /// `pc_binding`, `non_pc_binding` or `exe_only`.
    pub mode: String,
    /// Draw the recipient's watermark over the content.
    pub watermark_enabled: bool,
    /// The watermark text itself.
    pub watermark_text: String,
    /// Sentence shown in the activation window.
    pub prompt_message: String,
    /// Refuse to play while a recorder or debugger is running.
    pub block_recorders: bool,
    /// When the package was created, in Unix seconds.
    pub created_ts: u64,
    /// AES-256-GCM nonce, hex.
    pub nonce: String,
    /// XOR mask for the two secrets, hex.
    pub mask: String,
    /// Auth secret XOR the mask, hex.
    pub masked_auth: String,
    /// Content key XOR the mask, hex.
    pub masked_aes: String,
}

impl Metadata {
    /// A metadata block with the defaults the studio starts from.
    pub fn new(filename: &str, ext: &str, mode: Binding) -> Self {
        Self {
            format_version: FORMAT_VERSION,
            filename: filename.to_string(),
            ext: ext.to_string(),
            mode: mode.as_str().to_string(),
            watermark_enabled: true,
            watermark_text: String::new(),
            prompt_message: String::new(),
            block_recorders: true,
            created_ts: 0,
            nonce: String::new(),
            mask: String::new(),
            masked_auth: String::new(),
            masked_aes: String::new(),
        }
    }

    /// The binding this package was created with.
    pub fn binding(&self) -> Result<Binding, Am72Error> {
        Binding::parse(&self.mode)
    }
}

/// A parsed package: the metadata and the encrypted bytes it carries.
#[derive(Debug)]
pub struct Overlay<'a> {
    pub metadata: Metadata,
    pub payload: &'a [u8],
    pub stub_len: usize,
}

/// Append `payload` and `metadata` to `stub` and return the whole package.
pub fn build(stub: &[u8], payload: &[u8], metadata: &Metadata) -> Result<Vec<u8>, Am72Error> {
    if stub.is_empty() {
        return Err(damaged("stub player is empty"));
    }
    let meta_bytes =
        serde_json::to_vec(metadata).map_err(|_| damaged("metadata is not serialisable"))?;
    let mut out =
        Vec::with_capacity(stub.len() + payload.len() + meta_bytes.len() + FOOTER_LEN);
    out.extend_from_slice(stub);
    out.extend_from_slice(payload);
    out.extend_from_slice(&meta_bytes);
    out.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    out.extend_from_slice(&(meta_bytes.len() as u64).to_le_bytes());
    out.extend_from_slice(MAGIC);
    Ok(out)
}

/// Read a package back. The payload borrows from `bytes`.
pub fn parse(bytes: &[u8]) -> Result<Overlay<'_>, Am72Error> {
    if bytes.len() < FOOTER_LEN {
        return Err(damaged("file is shorter than a package footer"));
    }
    let tail = &bytes[bytes.len() - FOOTER_LEN..];
    if &tail[16..FOOTER_LEN] != MAGIC {
        return Err(damaged("no package footer in this file"));
    }
    let payload_len = read_u64(&tail[0..8])?;
    let meta_len = read_u64(&tail[8..16])?;
    let body_len = bytes.len() - FOOTER_LEN;
    let needed = payload_len
        .checked_add(meta_len)
        .ok_or_else(|| damaged("lengths overflow"))?;
    if needed > body_len {
        return Err(damaged("package is truncated"));
    }
    let meta_start = body_len - meta_len;
    let payload_start = meta_start - payload_len;
    let metadata: Metadata = serde_json::from_slice(&bytes[meta_start..body_len])
        .map_err(|_| damaged("metadata is not valid JSON"))?;
    if metadata.format_version != FORMAT_VERSION {
        return Err(damaged("unsupported package format version"));
    }
    Ok(Overlay {
        metadata,
        payload: &bytes[payload_start..meta_start],
        stub_len: payload_start,
    })
}

fn read_u64(raw: &[u8]) -> Result<usize, Am72Error> {
    let array: [u8; 8] = raw
        .try_into()
        .map_err(|_| damaged("footer length field is malformed"))?;
    usize::try_from(u64::from_le_bytes(array))
        .map_err(|_| damaged("footer length does not fit this platform"))
}

fn damaged(detail: &str) -> Am72Error {
    Am72Error::error(Code::PackageDamaged).with_detail(detail)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Metadata {
        let mut meta = Metadata::new("lecture.mp4", "mp4", Binding::Device);
        meta.created_ts = 1_767_225_600;
        meta.nonce = "0a0b0c0d0e0f101112131415".to_string();
        meta.mask = "11".repeat(32);
        meta.masked_auth = "22".repeat(32);
        meta.masked_aes = "33".repeat(32);
        meta.prompt_message = "Send the code you were given.".to_string();
        meta
    }

    #[test]
    fn build_then_parse_roundtrips() -> Result<(), Box<dyn std::error::Error>> {
        let stub = b"MZ stub player bytes".to_vec();
        let payload = b"ciphertext".to_vec();
        let meta = sample();
        let package = build(&stub, &payload, &meta)?;

        let parsed = parse(&package)?;
        assert_eq!(parsed.stub_len, stub.len());
        assert_eq!(parsed.payload, payload.as_slice());
        assert_eq!(parsed.metadata, meta);
        assert_eq!(parsed.metadata.binding()?, Binding::Device);
        Ok(())
    }

    #[test]
    fn empty_payload_is_allowed() -> Result<(), Box<dyn std::error::Error>> {
        let package = build(b"MZ", &[], &sample())?;
        let parsed = parse(&package)?;
        assert!(parsed.payload.is_empty());
        assert_eq!(parsed.stub_len, 2);
        Ok(())
    }

    #[test]
    fn a_file_without_a_footer_is_refused() {
        let plain = b"MZ this is just an executable".to_vec();
        assert_eq!(parse(&plain).map(|_| ()).map_err(|e| e.code()), Err(Code::PackageDamaged));
    }

    #[test]
    fn a_truncated_package_is_refused() -> Result<(), Box<dyn std::error::Error>> {
        let package = build(b"MZ stub", b"ciphertext", &sample())?;
        let cut = &package[..package.len() - 1];
        assert_eq!(parse(cut).map(|_| ()).map_err(|e| e.code()), Err(Code::PackageDamaged));
        Ok(())
    }

    #[test]
    fn an_unknown_version_is_refused() -> Result<(), Box<dyn std::error::Error>> {
        let mut meta = sample();
        meta.format_version = 99;
        let package = build(b"MZ stub", b"ciphertext", &meta)?;
        assert_eq!(parse(&package).map(|_| ()).map_err(|e| e.code()), Err(Code::PackageDamaged));
        Ok(())
    }

    #[test]
    fn the_footer_magic_is_the_blueprints() {
        assert_eq!(MAGIC, b"UDRM_PKG_V2");
        assert_eq!(FOOTER_LEN, 27);
    }
}
