//! Password wire encoding for the unified identity service.
//!
//! Two current independent clients use the same wire rule: encrypt the UTF-8
//! password with the page's SM2 public key, use the modern C1C3C2 layout, and
//! submit the uncompressed SEC1 ciphertext as lower-case hexadecimal.  The
//! ciphertext already contains the `04` SEC1 point prefix, so this module does
//! not prepend a second one.

use sm2::pke::{EncryptingKey, Mode};
use thiserror::Error;

/// Errors raised while turning a plaintext password into the identity wire
/// value.  The password and public-key material never enter the error value.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Sm2PasswordError {
    #[error("the SM2 public key is empty")]
    EmptyPublicKey,

    #[error("the SM2 public key must contain 128 or 130 hexadecimal characters")]
    InvalidPublicKeyLength,

    #[error("the SM2 public key must use the uncompressed SEC1 prefix")]
    InvalidPublicKeyPrefix,

    #[error("the SM2 public key contains a non-hexadecimal character")]
    InvalidPublicKeyHex,

    #[error("the SM2 public key is not a valid uncompressed curve point")]
    InvalidPublicKeyPoint,

    #[error("SM2 password encryption failed")]
    EncryptionFailed,
}

/// Encrypts a UTF-8 password using the page-provided SM2 public key.
///
/// The returned string is the lower-case hexadecimal form expected by the
/// identity login form, including the single leading `04` point prefix.
pub fn encrypt_password(password: &str, public_key_hex: &str) -> Result<String, Sm2PasswordError> {
    let public_key = sec1_public_key(public_key_hex)?;
    let encrypting_key = EncryptingKey::from_sec1_bytes(&public_key)
        .map_err(|_| Sm2PasswordError::InvalidPublicKeyPoint)?;
    let ciphertext = encrypting_key
        .encrypt_cipher::<_, sm3::Sm3>(
            &mut sm2::elliptic_curve::common::getrandom::SysRng,
            password.as_bytes(),
        )
        .map_err(|_| Sm2PasswordError::EncryptionFailed)?
        .to_vec(Mode::C1C3C2, false)
        .map_err(|_| Sm2PasswordError::EncryptionFailed)?;

    Ok(hex_encode(&ciphertext))
}

fn sec1_public_key(public_key_hex: &str) -> Result<Vec<u8>, Sm2PasswordError> {
    let value = public_key_hex.trim();
    if value.is_empty() {
        return Err(Sm2PasswordError::EmptyPublicKey);
    }
    if value.len() != 128 && value.len() != 130 {
        return Err(Sm2PasswordError::InvalidPublicKeyLength);
    }

    let mut output = Vec::with_capacity(65);
    output.push(0x04);
    let bytes = if value.len() == 130 {
        let prefix = value.as_bytes();
        if prefix[0] != b'0' || prefix[1] != b'4' {
            return Err(Sm2PasswordError::InvalidPublicKeyPrefix);
        }
        &prefix[2..]
    } else {
        value.as_bytes()
    };
    for pair in bytes.chunks_exact(2) {
        let high = hex_digit(pair[0]).ok_or(Sm2PasswordError::InvalidPublicKeyHex)?;
        let low = hex_digit(pair[1]).ok_or(Sm2PasswordError::InvalidPublicKeyHex)?;
        output.push((high << 4) | low);
    }
    Ok(output)
}

fn hex_digit(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn hex_encode(value: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(value.len() * 2);
    for byte in value {
        output.push(HEX[usize::from(byte >> 4)] as char);
        output.push(HEX[usize::from(byte & 0x0f)] as char);
    }
    output
}
