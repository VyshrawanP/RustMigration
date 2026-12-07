use aes_gcm::{
    aead::{Aead, KeyInit, OsRng},
    Aes256Gcm, Nonce,
};
use anyhow::Context;
use rand::RngCore;

/// Encrypts a secret (e.g. LLM API key or GitHub PAT) using AES-256-GCM.
/// Returns `(ciphertext, 12-byte nonce, masked_hint)`.
pub fn encrypt_secret(master_key: &[u8; 32], plaintext: &str) -> anyhow::Result<(Vec<u8>, Vec<u8>, String)> {
    let cipher = Aes256Gcm::new_from_slice(master_key).context("Invalid AES-256-GCM key")?;
    let mut nonce_bytes = [0u8; 12];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|e| anyhow::anyhow!("Encryption failed: {e}"))?;

    let hint = mask_secret(plaintext);
    Ok((ciphertext, nonce_bytes.to_vec(), hint))
}

/// Decrypts an encrypted secret using AES-256-GCM.
pub fn decrypt_secret(master_key: &[u8; 32], ciphertext: &[u8], nonce_bytes: &[u8]) -> anyhow::Result<String> {
    if nonce_bytes.len() != 12 {
        anyhow::bail!("Invalid nonce length: expected 12 bytes");
    }
    let cipher = Aes256Gcm::new_from_slice(master_key).context("Invalid AES-256-GCM key")?;
    let nonce = Nonce::from_slice(nonce_bytes);
    let plaintext = cipher
        .decrypt(nonce, ciphertext)
        .map_err(|e| anyhow::anyhow!("Decryption failed: {e}"))?;
    String::from_utf8(plaintext).context("Decrypted secret is not valid UTF-8")
}

pub fn mask_secret(secret: &str) -> String {
    let chars: Vec<char> = secret.chars().collect();
    if chars.len() <= 8 {
        return "****".to_string();
    }
    let prefix: String = chars[..4].iter().collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{prefix}••••{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypt_decrypt_roundtrip() {
        let key = [42u8; 32];
        let secret = "sk-test-1234567890abcdef";
        let (ct, nonce, hint) = encrypt_secret(&key, secret).expect("encrypt");
        assert_ne!(ct, secret.as_bytes());
        assert_eq!(hint, "sk-t••••cdef");
        let recovered = decrypt_secret(&key, &ct, &nonce).expect("decrypt");
        assert_eq!(recovered, secret);
    }

    #[test]
    fn wrong_key_fails_decryption() {
        let key1 = [1u8; 32];
        let key2 = [2u8; 32];
        let (ct, nonce, _) = encrypt_secret(&key1, "my-secret").expect("encrypt");
        assert!(decrypt_secret(&key2, &ct, &nonce).is_err());
    }
}
