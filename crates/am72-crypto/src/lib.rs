//! Crypto core: master-password key derivation, activation codes, content
//! encryption, key masking and the clock-guard record.
//!
//! The scheme is the owner's blueprint (ADR-0011), chosen knowingly. One master
//! password yields two independent 32-byte secrets with HMAC-SHA256 - one for
//! activation codes, one for content - and a package carries both, masked with a
//! random mask that sits beside them. The stated limitation, which the owner was
//! told and accepted: anyone who unpacks a player and recovers the derived
//! secret can mint codes for any machine.
//!
//! Call sites go through [`LicenceScheme`], so a different licensing model (for
//! example a public verification key in the player with the signing key kept in
//! the owner tool) can be added later without rewriting the player.

#![forbid(unsafe_code)]

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use am72_core::{Am72Error, Code};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;

type HmacSha256 = Hmac<Sha256>;

/// Domain-separation labels. These are AM72's own strings; nothing is shared
/// with any other product (ADR-0009).
pub const AUTH_LABEL: &str = "AM72_AUTH_SECRET_V1";
pub const AES_LABEL: &str = "AM72_CONTENT_KEY_V1";
/// Prefix of a signed clock-guard record.
pub const CLOCK_LABEL: &str = "AM72_CLOCK|";
/// Machine id used by codes that are not bound to a machine.
pub const ALL_DEVICES: &str = "ALL_DEVICES";
/// Expiry tag for a code that never expires.
pub const LIFETIME: &str = "LIFE";
/// Hex characters of the signature kept in an activation code.
pub const CODE_SIG_HEX_LEN: usize = 24;
/// Seconds of clock skew tolerated before the clock guard refuses to run.
pub const CLOCK_TOLERANCE_SECS: u64 = 300;
/// AES-256-GCM nonce length in bytes.
pub const NONCE_LEN: usize = 12;
/// Domain label for the key that encrypts what a code carries about a student.
pub const CLAIMS_LABEL: &str = "AM72_CODE_CLAIMS_V1";
/// Separator between the student label and the play count inside a code.
const CLAIMS_SEPARATOR: char = '\u{1f}';

/// What a code can carry besides its expiry: who it was minted for and how many
/// times it may be opened. Empty claims mint exactly the code this build always
/// minted, so codes already with students keep working.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CodeClaims {
    /// The student's name or number, drawn as a watermark while the file plays.
    pub student: String,
    /// Opens allowed. Zero means unlimited.
    pub max_plays: u32,
}

impl CodeClaims {
    /// True when the code should be minted in the plain expiry-and-signature form.
    pub fn is_empty(&self) -> bool {
        self.student.trim().is_empty() && self.max_plays == 0
    }

    fn encode(&self) -> String {
        format!("{}{CLAIMS_SEPARATOR}{}", self.student.trim(), self.max_plays)
    }

    fn decode(text: &str) -> Result<Self, Am72Error> {
        let (student, plays) = text.split_once(CLAIMS_SEPARATOR).ok_or_else(|| {
            Am72Error::error(Code::TokenContent).with_detail("code payload is malformed")
        })?;
        let max_plays: u32 = plays.trim().parse().map_err(|_| {
            Am72Error::error(Code::TokenContent).with_detail("play count is not a number")
        })?;
        Ok(Self { student: student.to_string(), max_plays })
    }
}

/// How a package is bound to a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding {
    /// The code must be minted for this machine's tag.
    Device,
    /// The code works on any machine.
    AnyDevice,
    /// The package opens without a code at all.
    ExeOnly,
}

impl Binding {
    /// The identifier a code is minted against for this binding.
    pub fn target(self, machine_tag: &str) -> String {
        match self {
            Binding::Device => machine_tag.trim().to_uppercase(),
            Binding::AnyDevice | Binding::ExeOnly => ALL_DEVICES.to_string(),
        }
    }

    /// Parse the mode string stored in a package.
    pub fn parse(mode: &str) -> Result<Self, Am72Error> {
        match mode {
            "pc_binding" => Ok(Binding::Device),
            "non_pc_binding" => Ok(Binding::AnyDevice),
            "exe_only" => Ok(Binding::ExeOnly),
            _ => Err(Am72Error::error(Code::PackageDamaged).with_detail("unknown package mode")),
        }
    }

    /// The mode string stored in a package.
    pub fn as_str(self) -> &'static str {
        match self {
            Binding::Device => "pc_binding",
            Binding::AnyDevice => "non_pc_binding",
            Binding::ExeOnly => "exe_only",
        }
    }
}

/// Derive the two 32-byte secrets from the owner's master password.
pub fn derive_secrets(master_password: &str) -> ([u8; 32], [u8; 32]) {
    (derive_labeled(master_password, AUTH_LABEL), derive_labeled(master_password, AES_LABEL))
}

fn derive_labeled(master_password: &str, label: &str) -> [u8; 32] {
    hmac_bytes(master_password.trim().as_bytes(), label.as_bytes())
}

/// HMAC-SHA256. `new_from_slice` accepts a key of any length, so the only
/// failure it can report is an empty-key edge case; returning zeros there keeps
/// the function total without a panic path.
fn hmac_bytes(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut mac = match <HmacSha256 as Mac>::new_from_slice(key) {
        Ok(mac) => mac,
        Err(_) => return [0u8; 32],
    };
    mac.update(message);
    mac.finalize().into_bytes().into()
}

fn hmac_hex(secret: &[u8; 32], message: &str) -> String {
    hex::encode_upper(hmac_bytes(secret, message.as_bytes()))
}

/// The activation-code model. Kept behind a trait so a second model can be added
/// without touching the player's call sites.
pub trait LicenceScheme {
    /// Mint a code for one machine tag and expiry (`YYYYMMDD`, empty for life).
    fn generate_code(&self, machine_tag: &str, expiry: &str) -> Result<String, Am72Error>;
    /// Check a code against this machine, today's date and the package binding.
    fn verify_code(&self, machine_tag: &str, binding: Binding, code: &str)
        -> Result<(), Am72Error>;
    /// The same check, returning what the code carries about its student.
    fn claims_of(
        &self,
        machine_tag: &str,
        binding: Binding,
        code: &str,
    ) -> Result<CodeClaims, Am72Error>;
}

/// The owner's master-password scheme: codes are an HMAC over
/// `machine_id|expiry`, truncated to 24 hex characters and grouped in fours.
#[derive(Debug, Clone)]
pub struct MasterPasswordScheme {
    auth_secret: [u8; 32],
}

impl MasterPasswordScheme {
    /// Build the scheme from the master password.
    pub fn from_master_password(master_password: &str) -> Self {
        let (auth_secret, _) = derive_secrets(master_password);
        Self { auth_secret }
    }

    /// Build the scheme from an already-derived auth secret (what a package
    /// carries after unmasking).
    pub fn from_auth_secret(auth_secret: [u8; 32]) -> Self {
        Self { auth_secret }
    }

    /// Mint a code for a package's binding: a device-bound package needs this
    /// machine's tag, any-device and exe-only packages use `ALL_DEVICES`.
    pub fn generate_code_for(
        &self,
        binding: Binding,
        machine_tag: &str,
        expiry: &str,
    ) -> Result<String, Am72Error> {
        self.generate_code_with_claims(binding, machine_tag, expiry, &CodeClaims::default())
    }

    /// Mint a code that also carries the student it is for and a play limit.
    ///
    /// With empty claims this returns exactly the code `generate_code_for`
    /// returns, so the format stays readable by every build that came before.
    pub fn generate_code_with_claims(
        &self,
        binding: Binding,
        machine_tag: &str,
        expiry: &str,
        claims: &CodeClaims,
    ) -> Result<String, Am72Error> {
        let expiry_tag = normalise_expiry(expiry)?;
        let target = binding.target(machine_tag);
        if claims.is_empty() {
            let sig = signature_for(&self.auth_secret, &target, &expiry_tag);
            return Ok(format!("{expiry_tag}-{sig}"));
        }
        let blob = encrypt_claims(&self.auth_secret, claims)?;
        let sig = signature_over(&self.auth_secret, &format!("{target}|{expiry_tag}|{blob}"));
        Ok(format!("{expiry_tag}-{sig}-{blob}"))
    }

    /// Check a code against a fixed date, for tests and for the owner tool.
    pub fn verify_code_on(
        &self,
        machine_tag: &str,
        binding: Binding,
        code: &str,
        today: u32,
    ) -> Result<(), Am72Error> {
        self.verify_code_claims_on(machine_tag, binding, code, today).map(|_| ())
    }

    /// Check a code and return what it carries: the student label and play limit.
    ///
    /// A code minted before this format existed verifies exactly as it always
    /// did and comes back with empty claims, so old codes keep activating new
    /// packages; they simply carry no student and no play limit.
    pub fn verify_code_claims_on(
        &self,
        machine_tag: &str,
        binding: Binding,
        code: &str,
        today: u32,
    ) -> Result<CodeClaims, Am72Error> {
        if binding == Binding::ExeOnly {
            return Ok(CodeClaims::default());
        }
        let parsed = parse_code(code)?;
        check_expiry(&parsed.expiry, today)?;
        let target = binding.target(machine_tag);
        let expected_sig = if parsed.blob.is_empty() {
            signature_for(&self.auth_secret, &target, &parsed.expiry)
        } else {
            signature_over(
                &self.auth_secret,
                &format!("{target}|{}|{}", parsed.expiry, parsed.blob),
            )
        };
        if !bool::from(parsed.sig.as_bytes().ct_eq(expected_sig.as_bytes())) {
            return Err(Am72Error::error(Code::TokenSignature)
                .with_detail("code is not valid for this machine"));
        }
        if parsed.blob.is_empty() {
            return Ok(CodeClaims::default());
        }
        decrypt_claims(&self.auth_secret, &parsed.blob)
    }
}

impl LicenceScheme for MasterPasswordScheme {
    fn generate_code(&self, machine_tag: &str, expiry: &str) -> Result<String, Am72Error> {
        self.generate_code_for(Binding::Device, machine_tag, expiry)
    }

    fn verify_code(
        &self,
        machine_tag: &str,
        binding: Binding,
        code: &str,
    ) -> Result<(), Am72Error> {
        self.verify_code_on(machine_tag, binding, code, today_yyyymmdd())
    }

    fn claims_of(
        &self,
        machine_tag: &str,
        binding: Binding,
        code: &str,
    ) -> Result<CodeClaims, Am72Error> {
        self.verify_code_claims_on(machine_tag, binding, code, today_yyyymmdd())
    }
}

fn normalise_expiry(expiry: &str) -> Result<String, Am72Error> {
    let trimmed = expiry.trim().replace('-', "");
    if trimmed.is_empty() {
        return Ok(LIFETIME.to_string());
    }
    if trimmed.len() != 8 || !trimmed.chars().all(|c| c.is_ascii_digit()) {
        return Err(Am72Error::error(Code::TokenContent).with_detail("expiry must be YYYYMMDD"));
    }
    Ok(trimmed)
}

/// A code split into its three pieces. `blob` is empty for a code that carries
/// nothing beyond its expiry.
struct ParsedCode {
    expiry: String,
    sig: String,
    blob: String,
}

fn parse_code(code: &str) -> Result<ParsedCode, Am72Error> {
    let parts: Vec<&str> = code.trim().split('-').collect();
    // expiry, then the signature in six groups of four; anything after that is
    // what the code carries about the student.
    if parts.len() < 7 || parts[..7].iter().any(|part| part.is_empty()) {
        return Err(Am72Error::error(Code::TokenSize).with_detail("code is not in EXPIRY-SIG form"));
    }
    Ok(ParsedCode {
        expiry: parts[0].to_uppercase(),
        sig: parts[1..7].join("-").to_uppercase(),
        blob: parts[7..].join("").to_uppercase(),
    })
}

fn claims_key(auth_secret: &[u8; 32]) -> [u8; 32] {
    hmac_bytes(auth_secret, CLAIMS_LABEL.as_bytes())
}

fn encrypt_claims(auth_secret: &[u8; 32], claims: &CodeClaims) -> Result<String, Am72Error> {
    use rand::RngCore;
    let key = claims_key(auth_secret);
    let mut nonce = [0u8; NONCE_LEN];
    rand::thread_rng().fill_bytes(&mut nonce);
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|_| Am72Error::error(Code::TokenContent).with_detail("claims key rejected"))?;
    let ciphertext =
        cipher.encrypt(Nonce::from_slice(&nonce), claims.encode().as_bytes()).map_err(|_| {
            Am72Error::error(Code::TokenContent).with_detail("claims could not be encrypted")
        })?;
    let mut blob = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&ciphertext);
    Ok(hex::encode_upper(blob))
}

fn decrypt_claims(auth_secret: &[u8; 32], blob_hex: &str) -> Result<CodeClaims, Am72Error> {
    let raw = hex::decode(blob_hex.trim())
        .map_err(|_| Am72Error::error(Code::TokenContent).with_detail("code payload is not hex"))?;
    if raw.len() <= NONCE_LEN {
        return Err(Am72Error::error(Code::TokenContent).with_detail("code payload is too short"));
    }
    let (nonce, ciphertext) = raw.split_at(NONCE_LEN);
    let key = claims_key(auth_secret);
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|_| Am72Error::error(Code::TokenContent).with_detail("claims key rejected"))?;
    let plaintext = cipher.decrypt(Nonce::from_slice(nonce), ciphertext).map_err(|_| {
        Am72Error::error(Code::TokenSignature).with_detail("code payload does not belong here")
    })?;
    let text = String::from_utf8(plaintext).map_err(|_| {
        Am72Error::error(Code::TokenContent).with_detail("code payload is not text")
    })?;
    CodeClaims::decode(&text)
}

fn check_expiry(expiry_tag: &str, today: u32) -> Result<(), Am72Error> {
    if expiry_tag == LIFETIME {
        return Ok(());
    }
    let expiry: u32 = expiry_tag
        .parse()
        .map_err(|_| Am72Error::error(Code::TokenContent).with_detail("expiry is not a date"))?;
    if today > expiry {
        return Err(Am72Error::error(Code::TokenExpired).with_detail("code has expired"));
    }
    Ok(())
}

fn signature_for(secret: &[u8; 32], target: &str, expiry_tag: &str) -> String {
    signature_over(secret, &format!("{target}|{expiry_tag}"))
}

fn signature_over(secret: &[u8; 32], payload: &str) -> String {
    let full = hmac_hex(secret, payload);
    let mut sig = String::with_capacity(CODE_SIG_HEX_LEN + 5);
    for (i, chunk) in full.as_bytes()[..CODE_SIG_HEX_LEN].chunks(4).enumerate() {
        if i > 0 {
            sig.push('-');
        }
        sig.push_str(std::str::from_utf8(chunk).unwrap_or_default());
    }
    sig
}

/// Seconds since the Unix epoch, or 0 if the system clock is before it.
pub fn unix_secs_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Today's date as `YYYYMMDD`.
pub fn today_yyyymmdd() -> u32 {
    yyyymmdd(unix_secs_now())
}

/// Convert seconds since the Unix epoch to `YYYYMMDD` without a date library.
pub fn yyyymmdd(unix_secs: u64) -> u32 {
    let z = (unix_secs / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let full_year = year + i64::from(month <= 2);
    (full_year as u32) * 10_000 + (month as u32) * 100 + day as u32
}

/// Encrypt a payload with AES-256-GCM.
pub fn encrypt_content(
    key: &[u8; 32],
    nonce: &[u8; NONCE_LEN],
    plaintext: &[u8],
) -> Result<Vec<u8>, Am72Error> {
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|_| Am72Error::error(Code::PackageDamaged).with_detail("cipher init"))?;
    cipher
        .encrypt(Nonce::from_slice(nonce), plaintext)
        .map_err(|_| Am72Error::error(Code::PackageDamaged).with_detail("encryption failed"))
}

/// Decrypt a payload with AES-256-GCM.
pub fn decrypt_content(
    key: &[u8; 32],
    nonce: &[u8; NONCE_LEN],
    ciphertext: &[u8],
) -> Result<Vec<u8>, Am72Error> {
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|_| Am72Error::error(Code::PackageDamaged).with_detail("cipher init"))?;
    cipher
        .decrypt(Nonce::from_slice(nonce), ciphertext)
        .map_err(|_| Am72Error::error(Code::PackageDamaged).with_detail("decryption failed"))
}

/// XOR `data` with a repeating mask.
pub fn xor_mask(data: &[u8], mask: &[u8]) -> Vec<u8> {
    if mask.is_empty() {
        return data.to_vec();
    }
    data.iter().enumerate().map(|(i, b)| b ^ mask[i % mask.len()]).collect()
}

/// Sign the highest clock value this machine has seen, as `ts|hex`.
pub fn sign_clock_record(auth_secret: &[u8; 32], ts: u64) -> String {
    format!("{ts}|{}", hmac_hex(auth_secret, &format!("{CLOCK_LABEL}{ts}")))
}

/// Check a signed clock record and return its timestamp if the signature holds.
pub fn verify_clock_record(auth_secret: &[u8; 32], record: &str) -> Option<u64> {
    let (ts_str, sig) = record.trim().split_once('|')?;
    let ts: u64 = ts_str.parse().ok()?;
    let expected = hmac_hex(auth_secret, &format!("{CLOCK_LABEL}{ts}"));
    if bool::from(sig.as_bytes().ct_eq(expected.as_bytes())) {
        Some(ts)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scheme() -> MasterPasswordScheme {
        MasterPasswordScheme::from_master_password("correct horse battery staple")
    }

    #[test]
    fn derivation_is_deterministic_and_domain_separated() {
        let (auth, aes) = derive_secrets("master");
        let (auth2, aes2) = derive_secrets("  master ");
        assert_eq!(auth, auth2);
        assert_eq!(aes, aes2);
        assert_ne!(auth, aes);
        let (other_auth, _) = derive_secrets("master2");
        assert_ne!(auth, other_auth);
    }

    #[test]
    fn code_roundtrip_binds_to_one_machine() -> Result<(), Box<dyn std::error::Error>> {
        let tag = "HWID-AAAA-BBBB-CCCC-DDDD";
        let code = scheme().generate_code(tag, "20261231")?;
        assert!(code.starts_with("20261231-"));
        assert_eq!(code.len(), 8 + 1 + 24 + 5);
        scheme().verify_code_on(tag, Binding::Device, &code, 20260101)?;
        let wrong =
            scheme().verify_code_on("HWID-0000-0000-0000-0000", Binding::Device, &code, 20260101);
        assert_eq!(wrong.map_err(|e| e.code()), Err(Code::TokenSignature));
        Ok(())
    }

    #[test]
    fn any_device_codes_work_everywhere() -> Result<(), Box<dyn std::error::Error>> {
        let code = scheme().generate_code_for(Binding::AnyDevice, "ANY", "20261231")?;
        scheme().verify_code_on("HWID-1111-2222-3333-4444", Binding::AnyDevice, &code, 20260101)?;
        Ok(())
    }

    #[test]
    fn a_code_can_carry_the_student_and_a_play_limit() -> Result<(), Am72Error> {
        let scheme = MasterPasswordScheme::from_master_password("master-password");
        let claims = CodeClaims { student: "أحمد 1234".to_string(), max_plays: 3 };
        let code = scheme.generate_code_with_claims(
            Binding::Device,
            "HWID-AAAA",
            "2026-12-31",
            &claims,
        )?;
        let back = scheme.verify_code_claims_on("HWID-AAAA", Binding::Device, &code, 20261201)?;
        assert_eq!(back, claims, "what the code carries must come back unchanged");
        // A code carrying claims is still a code: the plain check accepts it.
        scheme.verify_code_on("HWID-AAAA", Binding::Device, &code, 20261201)?;
        // The student label is not readable in the code itself.
        assert!(!code.contains("أحمد"), "the student name must not be in the clear: {code}");
        Ok(())
    }

    #[test]
    fn codes_without_claims_keep_the_old_shape_and_carry_nothing() -> Result<(), Am72Error> {
        let scheme = MasterPasswordScheme::from_master_password("master-password");
        let code = scheme.generate_code_for(Binding::Device, "HWID-AAAA", "2026-12-31")?;
        assert_eq!(code.split('-').count(), 7, "an old code is expiry plus six groups: {code}");
        let claims = scheme.verify_code_claims_on("HWID-AAAA", Binding::Device, &code, 20261201)?;
        assert_eq!(claims, CodeClaims::default(), "no student, no play limit");
        Ok(())
    }

    #[test]
    fn a_tampered_student_payload_is_refused() -> Result<(), Am72Error> {
        let scheme = MasterPasswordScheme::from_master_password("master-password");
        let claims = CodeClaims { student: "student-one".to_string(), max_plays: 1 };
        let code = scheme.generate_code_with_claims(
            Binding::Device,
            "HWID-AAAA",
            "2026-12-31",
            &claims,
        )?;
        let mut parts: Vec<String> = code.split('-').map(str::to_string).collect();
        let last = parts.len() - 1;
        let mut blob = parts[last].clone().into_bytes();
        let tail = blob.len() - 2;
        blob[tail] = if blob[tail] == b'A' { b'B' } else { b'A' };
        parts[last] = String::from_utf8(blob).unwrap_or_default();
        let broken = parts.join("-");
        assert!(scheme
            .verify_code_claims_on("HWID-AAAA", Binding::Device, &broken, 20261201)
            .is_err());
        Ok(())
    }

    #[test]
    fn lifetime_codes_never_expire() -> Result<(), Box<dyn std::error::Error>> {
        let tag = "HWID-AAAA-BBBB-CCCC-DDDD";
        let code = scheme().generate_code(tag, "")?;
        assert!(code.starts_with("LIFE-"));
        scheme().verify_code_on(tag, Binding::Device, &code, 20991231)?;
        Ok(())
    }

    #[test]
    fn expired_and_tampered_codes_are_refused() -> Result<(), Box<dyn std::error::Error>> {
        let tag = "HWID-AAAA-BBBB-CCCC-DDDD";
        let code = scheme().generate_code(tag, "20200101")?;
        let expired = scheme().verify_code_on(tag, Binding::Device, &code, 20260101);
        assert_eq!(expired.map_err(|e| e.code()), Err(Code::TokenExpired));

        let good = scheme().generate_code(tag, "20261231")?;
        let mut tampered = good.clone();
        tampered.pop();
        tampered.push('F');
        let bad = scheme().verify_code_on(tag, Binding::Device, &tampered, 20260101);
        assert_eq!(bad.map_err(|e| e.code()), Err(Code::TokenSignature));
        Ok(())
    }

    #[test]
    fn content_roundtrip_and_wrong_key() -> Result<(), Box<dyn std::error::Error>> {
        let (_, key) = derive_secrets("master");
        let (_, other) = derive_secrets("other");
        let nonce = [7u8; NONCE_LEN];
        let plaintext = b"protected content".to_vec();
        let sealed = encrypt_content(&key, &nonce, &plaintext)?;
        assert_ne!(sealed, plaintext);
        assert_eq!(decrypt_content(&key, &nonce, &sealed)?, plaintext);
        assert!(decrypt_content(&other, &nonce, &sealed).is_err());
        Ok(())
    }

    #[test]
    fn masking_roundtrips_and_rejects_a_bad_mask() {
        let secret = [9u8; 32];
        let mask = [3u8; 32];
        let masked = xor_mask(&secret, &mask);
        assert_ne!(masked, secret.to_vec());
        assert_eq!(xor_mask(&masked, &mask), secret.to_vec());
        assert_ne!(xor_mask(&masked, &[4u8; 32]), secret.to_vec());
    }

    #[test]
    fn clock_records_verify_and_reject_tampering() {
        let (auth, _) = derive_secrets("master");
        let record = sign_clock_record(&auth, 1_700_000_000);
        assert_eq!(verify_clock_record(&auth, &record), Some(1_700_000_000));
        let tampered = record.replace("1700000000", "1600000000");
        assert_eq!(verify_clock_record(&auth, &tampered), None);
    }

    #[test]
    fn dates_convert_without_a_calendar_library() {
        assert_eq!(yyyymmdd(0), 19700101);
        assert_eq!(yyyymmdd(1_700_000_000), 20231114);
        assert_eq!(yyyymmdd(1_767_225_600), 20260101);
    }

    #[test]
    fn bindings_roundtrip_through_their_mode_strings() -> Result<(), Box<dyn std::error::Error>> {
        for binding in [Binding::Device, Binding::AnyDevice, Binding::ExeOnly] {
            assert_eq!(Binding::parse(binding.as_str())?, binding);
        }
        assert!(Binding::parse("nonsense").is_err());
        assert_eq!(
            Binding::Device.target(" hwid-aaaa-bbbb-cccc-dddd "),
            "HWID-AAAA-BBBB-CCCC-DDDD"
        );
        assert_eq!(Binding::AnyDevice.target("anything"), ALL_DEVICES);
        Ok(())
    }
}
