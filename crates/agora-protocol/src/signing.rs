//! The framing every owner-signed message in this crate uses (t-5861 step 0): one place, so the signed bytes of the hub record, the
//! grants, the installs and the shares cannot drift apart. Pure: no hashing, no I/O. Each message's own vectors
//! (`schema/fixtures/signing/`, `schema/fixtures/standby-grant/`) prove its bytes.

/// `F(x)`: the decimal byte length of `x`, `:`, then `x`.
pub fn field(out: &mut Vec<u8>, x: &[u8]) {
    out.extend_from_slice(x.len().to_string().as_bytes());
    out.push(b':');
    out.extend_from_slice(x);
}

/// A signed message's nonce (and a grant's id where it is one): exactly 32 lowercase hex characters, so one value has one spelling.
pub fn nonce_ok(nonce: &str) -> bool {
    nonce.len() == 32
        && nonce
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_is_its_byte_length_a_colon_and_its_bytes() {
        let mut out = b"d\0".to_vec();
        field(&mut out, "ağ".as_bytes());
        field(&mut out, b"");
        field(&mut out, b"a:b\0c");
        assert_eq!(out, b"d\x003:a\xc4\x9f0:5:a:b\0c".to_vec());
    }

    #[test]
    fn a_nonce_is_32_lowercase_hex_characters() {
        assert!(nonce_ok("0123456789abcdef0123456789abcdef"));
        assert!(!nonce_ok("0123456789ABCDEF0123456789abcdef"));
        assert!(!nonce_ok("0123456789abcdef0123456789abcde"));
        assert!(!nonce_ok("0123456789abcdef0123456789abcdef0"));
        assert!(!nonce_ok("0123456789abcdef0123456789abcdeg"));
        assert!(!nonce_ok(""));
    }
}
