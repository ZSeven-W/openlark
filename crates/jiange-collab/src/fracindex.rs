//! Minimal fractional indexing over base-62 digits (`0..9A..Za..z`).
//!
//! Keys compare with plain byte-wise string comparison, matching the TypeScript
//! and Go implementations bit-for-bit. Generated keys never end in `'0'`.

use crate::error::CollabError;

const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const BASE: usize = 62;

fn digit_index(b: u8) -> Option<usize> {
    match b {
        b'0'..=b'9' => Some((b - b'0') as usize),
        b'A'..=b'Z' => Some((b - b'A') as usize + 10),
        b'a'..=b'z' => Some((b - b'a') as usize + 36),
        _ => None,
    }
}

fn mid(a: &str, b: &str) -> Result<String, CollabError> {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if !bb.is_empty() {
        let mut n = 0usize;
        loop {
            let ac = ab.get(n).copied().unwrap_or(b'0');
            if bb.get(n).copied() == Some(ac) {
                n += 1;
            } else {
                break;
            }
        }
        if n > 0 {
            let a_tail = if n >= ab.len() { "" } else { &a[n..] };
            let b_tail = if n >= bb.len() { "" } else { &b[n..] };
            let mut out = String::with_capacity(n + 2);
            out.push_str(&b[..n]);
            out.push_str(&mid(a_tail, b_tail)?);
            return Ok(out);
        }
    }
    let da = match ab.first() {
        Some(&ch) => digit_index(ch).ok_or_else(|| CollabError::InvalidFractionalIndex(a.into()))?,
        None => 0,
    };
    let db = match bb.first() {
        Some(&ch) => digit_index(ch).ok_or_else(|| CollabError::InvalidFractionalIndex(b.into()))?,
        None => BASE,
    };
    if db - da > 1 {
        // Matches JS Math.round((da + db) / 2) for non-negative integers.
        let m = (da + db).div_ceil(2);
        return Ok((DIGITS[m] as char).to_string());
    }
    if bb.len() > 1 {
        return Ok((bb[0] as char).to_string());
    }
    let a_tail = if ab.is_empty() { "" } else { &a[1..] };
    let mut out = String::new();
    out.push(DIGITS[da] as char);
    out.push_str(&mid(a_tail, "")?);
    Ok(out)
}

/// Returns a fractional-index key strictly between `a` and `b` (`""` means unbounded on that side).
pub fn key_between(a: &str, b: &str) -> Result<String, CollabError> {
    if !a.is_empty() && !b.is_empty() && a >= b {
        return Err(CollabError::InvalidFractionalIndex(format!("{a} >= {b}")));
    }
    mid(a, b)
}

/// Returns `true` if `pos` is a canonical base-62 fractional-index key (non-empty and not ending in `'0'`).
pub fn is_valid_key(pos: &str) -> bool {
    !pos.is_empty() && !pos.ends_with('0') && pos.bytes().all(|b| digit_index(b).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_keys_and_order() {
        assert_eq!(key_between("", "").unwrap(), "V");
        assert_eq!(key_between("V", "").unwrap(), "l");
        assert_eq!(key_between("", "V").unwrap(), "G");
        assert_eq!(key_between("A", "B").unwrap(), "AV");
        assert!(key_between("B", "A").is_err());
        assert!(key_between("A", "A").is_err());
    }

    #[test]
    fn never_ends_in_zero_and_strictly_ordered() {
        let mut keys: Vec<String> = Vec::new();
        let mut seed: u64 = 7;
        for _ in 0..500 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let at = (seed as usize) % (keys.len() + 1);
            let lo = if at > 0 { keys[at - 1].as_str() } else { "" };
            let hi = if at < keys.len() { keys[at].as_str() } else { "" };
            let k = key_between(lo, hi).unwrap();
            assert!(!k.ends_with('0'), "key {k} ends in '0'");
            if !lo.is_empty() {
                assert!(lo < k.as_str());
            }
            if !hi.is_empty() {
                assert!(k.as_str() < hi);
            }
            keys.insert(at, k);
        }
    }
}
