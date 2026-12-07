//! The two ends of the product flow, without a GUI:
//!
//! * [`build_package`] takes the stub player, one file and the owner's master
//!   password, and produces the single executable the recipient receives;
//! * [`open_package`] is what the player does: check the activation code for
//!   this machine, unmask the secrets and decrypt the content into memory.
//!
//! Keeping both here means the studio and the player share one implementation,
//! and the end-to-end flow is testable without a window.

#![forbid(unsafe_code)]

use am72_core::{Am72Error, Code};
use am72_crypto::{
    decrypt_content, derive_secrets, encrypt_content, xor_mask, Binding, LicenceScheme,
    MasterPasswordScheme, NONCE_LEN,
};
use am72_package::{build, parse, Metadata};

/// Everything the studio needs to produce one package.
#[derive(Debug, Clone)]
pub struct PackageRequest {
    /// The compiled stub player.
    pub stub: Vec<u8>,
    /// The file to protect.
    pub content: Vec<u8>,
    /// Original file name, shown to the recipient.
    pub filename: String,
    /// Original extension, which decides the viewer.
    pub ext: String,
    /// How the package is bound to a device.
    pub binding: Binding,
    /// The owner's master password.
    pub master_password: String,
    /// Draw the watermark at all. Off means the text is ignored.
    pub watermark_enabled: bool,
    /// Text drawn over the content while it plays; empty turns the watermark off.
    pub watermark_text: String,
    /// The sentence the activation window shows the recipient.
    pub prompt_message: String,
    /// Refuse to play while a screen recorder or debugger is running.
    pub block_recorders: bool,
    /// Creation time in Unix seconds; 0 uses the current time.
    pub created_ts: u64,
}

/// Build the finished package: stub, ciphertext, metadata, footer.
pub fn build_package(request: &PackageRequest) -> Result<Vec<u8>, Am72Error> {
    let (auth_secret, content_key) = derive_secrets(&request.master_password);
    let nonce = random_nonce();
    let mut mask = [0u8; 32];
    fill_random(&mut mask);

    let ciphertext = encrypt_content(&content_key, &nonce, &request.content)?;

    let created_ts =
        if request.created_ts == 0 { am72_crypto::unix_secs_now() } else { request.created_ts };

    let mut metadata = Metadata::new(&request.filename, &request.ext, request.binding);
    metadata.watermark_enabled =
        request.watermark_enabled && !request.watermark_text.trim().is_empty();
    metadata.watermark_text = request.watermark_text.clone();
    metadata.prompt_message = request.prompt_message.clone();
    metadata.block_recorders = request.block_recorders;
    metadata.created_ts = created_ts;
    metadata.nonce = to_hex(&nonce);
    metadata.mask = to_hex(&mask);
    metadata.masked_auth = to_hex(&xor_mask(&auth_secret, &mask));
    metadata.masked_aes = to_hex(&xor_mask(&content_key, &mask));

    build(&request.stub, &ciphertext, &metadata)
}

/// A package that has been opened: its metadata and the decrypted bytes.
#[derive(Debug)]
pub struct OpenedPackage {
    /// What the package says about itself.
    pub metadata: Metadata,
    /// The original file, in memory.
    pub plaintext: Vec<u8>,
}

/// The secrets a package carries, after unmasking. The player needs them before
/// it can check a code or decrypt anything, so this is the one place they leave
/// the package.
#[derive(Debug, Clone, Copy)]
pub struct PackageSecrets {
    /// The secret activation codes are checked against.
    pub auth: [u8; 32],
    /// The key the content is encrypted with.
    pub content: [u8; 32],
}

/// Parse a package and unmask its two secrets without checking a code.
pub fn package_secrets(bytes: &[u8]) -> Result<(Metadata, PackageSecrets), Am72Error> {
    let overlay = parse(bytes)?;
    let mask = from_hex(&overlay.metadata.mask)?;
    let auth = secret_from_masked(&overlay.metadata.masked_auth, &mask)?;
    let content = secret_from_masked(&overlay.metadata.masked_aes, &mask)?;
    Ok((overlay.metadata, PackageSecrets { auth, content }))
}

/// Open a package the way the player does: check the code, unmask, decrypt.
///
/// `machine_tag` is this machine's `HWID-...`; `code` may be empty for an
/// `exe_only` package.
pub fn open_package(
    bytes: &[u8],
    machine_tag: &str,
    code: &str,
) -> Result<OpenedPackage, Am72Error> {
    let overlay = parse(bytes)?;
    let (metadata, secrets) = package_secrets(bytes)?;

    let scheme = MasterPasswordScheme::from_auth_secret(secrets.auth);
    scheme.verify_code(machine_tag, metadata.binding()?, code)?;

    let nonce = nonce_from_hex(&metadata.nonce)?;
    let plaintext = decrypt_content(&secrets.content, &nonce, overlay.payload)?;
    Ok(OpenedPackage { metadata, plaintext })
}

/// Decrypt a package with the owner's master password alone, without a code.
///
/// This is the studio's Restore: the owner made the package, so the master
/// password is enough to give him his own file back.
pub fn restore_with_master_password(
    bytes: &[u8],
    master_password: &str,
) -> Result<OpenedPackage, Am72Error> {
    let overlay = parse(bytes)?;
    let (metadata, secrets) = package_secrets(bytes)?;

    let (derived_auth, derived_key) = derive_secrets(master_password);
    let mut difference = 0u8;
    for (a, b) in derived_auth.iter().zip(secrets.auth.iter()) {
        difference |= a ^ b;
    }
    if difference != 0 {
        return Err(Am72Error::error(Code::TokenSignature)
            .with_detail("restore: the master password does not match this package"));
    }

    let nonce = nonce_from_hex(&metadata.nonce)?;
    let plaintext = decrypt_content(&derived_key, &nonce, overlay.payload)?;
    Ok(OpenedPackage { metadata, plaintext })
}

fn secret_from_masked(masked_hex: &str, mask: &[u8]) -> Result<[u8; 32], Am72Error> {
    let masked = from_hex(masked_hex)?;
    let unmasked = xor_mask(&masked, mask);
    unmasked.try_into().map_err(|_| damaged("masked secret is not 32 bytes"))
}

fn nonce_from_hex(hex: &str) -> Result<[u8; NONCE_LEN], Am72Error> {
    let raw = from_hex(hex)?;
    raw.try_into().map_err(|_| damaged("nonce is not 12 bytes"))
}

fn from_hex(hex: &str) -> Result<Vec<u8>, Am72Error> {
    let bytes = hex.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return Err(damaged("hex field has an odd length"));
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks(2) {
        let hi = hex_value(pair[0]).ok_or_else(|| damaged("hex field is not hex"))?;
        let lo = hex_value(pair[1]).ok_or_else(|| damaged("hex field is not hex"))?;
        out.push(hi << 4 | lo);
    }
    Ok(out)
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn random_nonce() -> [u8; NONCE_LEN] {
    let mut nonce = [0u8; NONCE_LEN];
    fill_random(&mut nonce);
    nonce
}

fn fill_random(buffer: &mut [u8]) {
    use rand::RngCore;
    rand::thread_rng().fill_bytes(buffer);
}

fn damaged(detail: &str) -> Am72Error {
    Am72Error::error(Code::PackageDamaged).with_detail(detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use am72_crypto::ALL_DEVICES;

    const TAG: &str = "HWID-AAAA-BBBB-CCCC-DDDD";

    fn request(binding: Binding) -> PackageRequest {
        PackageRequest {
            stub: b"MZ stub player".to_vec(),
            content: b"the protected lecture".to_vec(),
            filename: "lecture.mp4".to_string(),
            ext: "mp4".to_string(),
            binding,
            master_password: "owner master password".to_string(),
            watermark_enabled: true,
            watermark_text: String::new(),
            prompt_message: String::new(),
            block_recorders: true,
            created_ts: 1_767_225_600,
        }
    }

    fn code_for(master_password: &str, binding: Binding, tag: &str) -> String {
        MasterPasswordScheme::from_master_password(master_password)
            .generate_code_for(binding, tag, "20271231")
            .unwrap_or_default()
    }

    #[test]
    fn a_device_package_round_trips_with_a_valid_code() -> Result<(), Box<dyn std::error::Error>> {
        let built = build_package(&request(Binding::Device))?;
        let code = code_for("owner master password", Binding::Device, TAG);
        let opened = open_package(&built, TAG, &code)?;
        assert_eq!(opened.plaintext, b"the protected lecture");
        assert_eq!(opened.metadata.filename, "lecture.mp4");
        assert_eq!(opened.metadata.binding()?, Binding::Device);
        Ok(())
    }

    #[test]
    fn another_machine_cannot_open_it() -> Result<(), Box<dyn std::error::Error>> {
        let built = build_package(&request(Binding::Device))?;
        let code = code_for("owner master password", Binding::Device, TAG);
        let refused = open_package(&built, "HWID-0000-0000-0000-0000", &code);
        assert_eq!(refused.map(|_| ()).map_err(|e| e.code()), Err(Code::TokenSignature));
        Ok(())
    }

    #[test]
    fn an_any_device_package_opens_anywhere() -> Result<(), Box<dyn std::error::Error>> {
        let built = build_package(&request(Binding::AnyDevice))?;
        let code = code_for("owner master password", Binding::AnyDevice, ALL_DEVICES);
        let opened = open_package(&built, "HWID-9999-9999-9999-9999", &code)?;
        assert_eq!(opened.plaintext, b"the protected lecture");
        Ok(())
    }

    #[test]
    fn an_exe_only_package_needs_no_code() -> Result<(), Box<dyn std::error::Error>> {
        let built = build_package(&request(Binding::ExeOnly))?;
        let opened = open_package(&built, TAG, "")?;
        assert_eq!(opened.plaintext, b"the protected lecture");
        Ok(())
    }

    #[test]
    fn a_wrong_master_password_produces_a_code_that_does_not_verify(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let built = build_package(&request(Binding::Device))?;
        let code = code_for("some other password", Binding::Device, TAG);
        let refused = open_package(&built, TAG, &code);
        assert_eq!(refused.map(|_| ()).map_err(|e| e.code()), Err(Code::TokenSignature));
        Ok(())
    }

    #[test]
    fn tampered_ciphertext_is_detected() -> Result<(), Box<dyn std::error::Error>> {
        let mut built = build_package(&request(Binding::Device))?;
        let stub_len = b"MZ stub player".len();
        built[stub_len] ^= 0xff;
        let code = code_for("owner master password", Binding::Device, TAG);
        let refused = open_package(&built, TAG, &code);
        assert_eq!(refused.map(|_| ()).map_err(|e| e.code()), Err(Code::PackageDamaged));
        Ok(())
    }

    /// Resolves a relative path against the workspace root, because a test binary
    /// runs with the crate directory as its working directory.
    fn workspace_path(path: &str) -> std::path::PathBuf {
        let p = std::path::Path::new(path);
        if p.is_absolute() {
            return p.to_path_buf();
        }
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join(p)
    }

    #[test]
    fn a_real_stub_produces_a_real_package() -> Result<(), Box<dyn std::error::Error>> {
        // Runs only when CI hands it a compiled stub player.
        let Ok(stub_path) = std::env::var("AM72_STUB_PATH") else {
            return Ok(());
        };
        let stub_path = workspace_path(&stub_path);
        let stub = std::fs::read(&stub_path)?;
        assert!(stub.starts_with(b"MZ"), "the stub is not a Windows executable");

        let request = PackageRequest {
            stub,
            content: b"hello from CI".to_vec(),
            filename: "note.txt".to_string(),
            ext: "txt".to_string(),
            binding: Binding::AnyDevice,
            master_password: "ci master password".to_string(),
            watermark_enabled: true,
            watermark_text: String::new(),
            prompt_message: String::new(),
            block_recorders: true,
            created_ts: 0,
        };
        let package = build_package(&request)?;

        let out = workspace_path(
            &std::env::var("AM72_PACKAGE_OUT")
                .unwrap_or_else(|_| "target/release/note_protected.exe".to_string()),
        );
        std::fs::write(&out, &package)?;

        let code = MasterPasswordScheme::from_master_password("ci master password")
            .generate_code_for(Binding::AnyDevice, "ANY", "")?;
        let opened = open_package(&package, "HWID-0000-0000-0000-0000", &code)?;
        assert_eq!(opened.plaintext, b"hello from CI");
        println!("real package written to {} ({} bytes)", out.display(), package.len());
        Ok(())
    }

    #[test]
    fn the_metadata_carries_no_plaintext_secret() -> Result<(), Box<dyn std::error::Error>> {
        let built = build_package(&request(Binding::Device))?;
        let (_, content_key) = derive_secrets("owner master password");
        let needle = to_hex(&content_key);
        let haystack = String::from_utf8_lossy(&built).to_lowercase();
        assert!(!haystack.contains(&needle));
        Ok(())
    }
}
