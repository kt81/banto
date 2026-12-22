//! Memory and project ids, and a memory file's revision.

use sha2::{Digest, Sha256};

use super::MemoryError;

pub const MAX_ID_LEN: usize = 64;

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// A ULID: 48 bits of Unix milliseconds, then 80 bits of the caller's entropy,
/// as 26 Crockford Base32 characters.
pub fn generate_id(now_ms: u64, entropy: [u8; 10]) -> String {
    let random = entropy
        .iter()
        .fold(0u128, |bits, &byte| bits << 8 | u128::from(byte));
    let value = u128::from(now_ms & 0xFFFF_FFFF_FFFF) << 80 | random;
    (0..26)
        .rev()
        .map(|place| char::from(CROCKFORD[((value >> (place * 5)) & 31) as usize]))
        .collect()
}

/// An id is a file or directory name, so this is what keeps it inside its
/// directory: with no `.` and no separator it cannot climb out, and cannot
/// collide with a `.tmp-*` or `.lock` file.
pub fn validate_id(id: &str) -> Result<(), MemoryError> {
    let plain = (1..=MAX_ID_LEN).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    if plain && !is_windows_device_name(id) {
        Ok(())
    } else {
        Err(MemoryError::InvalidId {
            id: id.chars().take(MAX_ID_LEN).collect(),
        })
    }
}

/// Windows opens a device for these names whatever the extension, on every
/// platform refused alike so that a synced memory works everywhere.
pub(crate) fn is_windows_device_name(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    matches!(name.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || matches!(
            name.strip_prefix("COM")
                .or_else(|| name.strip_prefix("LPT")),
            Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
        )
}

/// Lowercase hex SHA-256 of the file's bytes as they are on disk, so that any
/// edit, by hand included, changes it.
pub fn compute_revision(raw_bytes: &[u8]) -> String {
    Sha256::digest(raw_bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_the_ulid_of_its_time_and_entropy() {
        // The timestamp half of the ULID specification's own example.
        let id = generate_id(1_469_918_176_385, [0; 10]);
        assert_eq!(id, "01ARYZ6S410000000000000000");
        assert_eq!(generate_id(0, [0xFF; 10]), "0000000000ZZZZZZZZZZZZZZZZ");
        assert_eq!(
            generate_id(u64::MAX, [0xFF; 10]),
            "7ZZZZZZZZZZZZZZZZZZZZZZZZZ"
        );
        validate_id(&id).unwrap();
    }

    #[test]
    fn a_later_time_sorts_after_an_earlier_one() {
        assert!(generate_id(1_000, [0xFF; 10]) < generate_id(1_001, [0; 10]));
    }

    #[test]
    fn an_id_cannot_leave_its_directory_or_name_a_device() {
        for bad in [
            "",
            ".",
            "..",
            "a/b",
            r"a\b",
            "a.md",
            ".tmp-x",
            "C:x",
            "日本語",
            "CON",
            "nul",
            "Aux",
            "COM1",
            "lpt9",
        ] {
            assert!(validate_id(bad).is_err(), "{bad:?}");
        }
        assert!(validate_id(&"a".repeat(65)).is_err());
        for good in ["a", "COM0", "COM10", "console", "hand-made_note"] {
            validate_id(good).unwrap();
        }
        validate_id(&"a".repeat(64)).unwrap();
    }

    #[test]
    fn a_revision_is_the_sha_256_of_the_bytes() {
        assert_eq!(
            compute_revision(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_ne!(compute_revision(b"a\n"), compute_revision(b"a\r\n"));
    }
}
