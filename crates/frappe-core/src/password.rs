//! Password hashes in the form Frappe stores in `__Auth` (frappe:frappe/utils/password.py:15-20,
//! 137-170): passlib's `pbkdf2_sha256`, the first scheme of Frappe's CryptContext, with passlib's
//! defaults of 29,000 rounds and a 16-byte random salt.
//!
//! The form is `$pbkdf2-sha256$<rounds>$<salt>$<checksum>`, salt and 32-byte checksum in
//! passlib's "adapted base64": standard base64 without padding, with `.` in place of `+`.

use sha2::{Digest, Sha256};

const ROUNDS: u32 = 29_000;

fn hmac_sha256(key: &[u8], data: &[&[u8]]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(k.map(|b| b ^ 0x36));
    for d in data {
        inner.update(d);
    }
    let mut outer = Sha256::new();
    outer.update(k.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

/// PBKDF2-HMAC-SHA256 with a 32-byte output (one block).
fn pbkdf2(password: &[u8], salt: &[u8], rounds: u32) -> [u8; 32] {
    let mut u = hmac_sha256(password, &[salt, &1u32.to_be_bytes()]);
    let mut out = u;
    for _ in 1..rounds {
        u = hmac_sha256(password, &[&u]);
        for (o, x) in out.iter_mut().zip(u) {
            *o ^= x;
        }
    }
    out
}

/// passlib's `ab64_encode`.
fn ab64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789./";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// The hash with a given salt and rounds.
pub fn hash_with(password: &str, salt: &[u8], rounds: u32) -> String {
    let checksum = pbkdf2(password.as_bytes(), salt, rounds);
    format!("$pbkdf2-sha256${rounds}${}${}", ab64(salt), ab64(&checksum))
}

/// `passlibctx.hash(pwd)`: a fresh 16-byte salt from the operating system's random source.
pub fn hash(password: &str) -> Result<String, String> {
    use std::io::Read;
    let mut salt = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut salt))
        .map_err(|e| format!("no random source for the password salt: {e}"))?;
    Ok(hash_with(password, &salt, ROUNDS))
}

#[cfg(test)]
mod tests {
    use super::*;

    // From passlib 1.7 in Frappe's environment: pbkdf2_sha256.using(salt=..., rounds=...).hash(...)
    #[test]
    fn matches_passlib() {
        assert_eq!(
            hash_with("not-a-real-password", b"0123456789abcdef", 29_000),
            "$pbkdf2-sha256$29000$MDEyMzQ1Njc4OWFiY2RlZg$Wij4mBViT2D7/p3qvUfHwRFJtiOAIew.wXvuHNcX8io"
        );
        let salt: Vec<u8> = (0..16).collect();
        assert_eq!(
            hash_with("x", &salt, 1000),
            "$pbkdf2-sha256$1000$AAECAwQFBgcICQoLDA0ODw$1saDm06WbaHVt6ypY5g7FREpzJPfVKEv24P/qElJWY4"
        );
        let random = hash("x").unwrap();
        assert!(
            random.starts_with("$pbkdf2-sha256$29000$") && random.len() == 87,
            "{random}"
        );
    }
}
