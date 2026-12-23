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

/// Short per-client tag that keeps keys minted concurrently by different
/// replicas apart. Never contains `'z'`, which [`successor`] uses as a marker.
fn client_tag(client: u64) -> [u8; 3] {
    let mut h = client.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    h ^= h >> 32;
    let radix = (BASE - 1) as u64;
    [
        DIGITS[(h % radix) as usize],
        DIGITS[(h / radix % radix) as usize],
        DIGITS[(h / (radix * radix) % radix) as usize],
    ]
}

/// Next key in a run of consecutive insertions.
///
/// The key's tail is a counter: `w - 1` marker digits (`'z'`) followed by `w`
/// digits, so a run of `n` keys grows by `O(log n)` bytes instead of `O(n)`.
fn successor(key: &str) -> String {
    let b = key.as_bytes();
    let n = b.len();
    for w in (1..=n.div_ceil(2)).rev() {
        let digits = n - w;
        if b[digits] == b'z' || b[digits + 1 - w..digits].iter().any(|&c| c != b'z') {
            continue;
        }
        let mut out = b.to_vec();
        loop {
            let mut i = n;
            while i > digits {
                i -= 1;
                match digit_index(out[i]) {
                    Some(d) if d + 1 < BASE => {
                        out[i] = DIGITS[d + 1];
                        break;
                    }
                    _ => out[i] = b'0',
                }
            }
            if out[n - 1] != b'0' {
                break;
            }
        }
        if out[digits] == b'z' {
            out.truncate(digits);
            out.push(b'z');
            out.extend(std::iter::repeat_n(b'0', w));
            out.push(b'1');
        }
        return String::from_utf8(out).unwrap_or_else(|_| format!("{key}1"));
    }
    format!("{key}1")
}

/// Mints a position strictly between `lo` and `hi` for a block created by `client`.
///
/// With `continue_run` (the block at `lo` came from the same client) the key stays
/// in that client's own key range. Paragraphs that two people insert at the same
/// spot therefore end up as two runs rather than interleaved, and never tie.
pub fn mint_key(
    lo: &str,
    hi: &str,
    client: u64,
    continue_run: bool,
) -> Result<String, CollabError> {
    let fits = |k: &str| k > lo && (hi.is_empty() || k < hi);
    if continue_run && is_valid_key(lo) {
        let next = successor(lo);
        if fits(&next) {
            return Ok(next);
        }
    }
    let plain = key_between(lo, hi)?;
    let tag = client_tag(client);
    let mut base = plain.clone();
    for _ in 0..4 {
        let mut key = base.clone();
        key.extend(tag.iter().map(|&b| b as char));
        key.push('1');
        if fits(&key) {
            return Ok(key);
        }
        base = key_between(&base, hi)?;
    }
    Ok(plain)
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
    fn successor_runs_are_ordered_and_logarithmic() {
        let mut key = "Vab1".to_string();
        for _ in 0..300_000 {
            let next = successor(&key);
            assert!(key < next, "{key} !< {next}");
            assert!(is_valid_key(&next), "{next}");
            assert!(next.starts_with("Vab"), "{next} left its run");
            key = next;
        }
        assert!(key.len() <= 12, "{key}");
        assert_eq!(successor("z"), "z1");
        assert_eq!(successor("zz"), "zz1");
    }

    #[test]
    fn minted_keys_stay_in_bounds_at_random_spots() {
        let mut keys: Vec<(String, u64)> = Vec::new();
        let mut seed: u64 = 11;
        for _ in 0..3000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let at = (seed >> 33) as usize % (keys.len() + 1);
            let client = 1 + (seed >> 20) % 3;
            let lo = if at > 0 { keys[at - 1].0.as_str() } else { "" };
            let hi = keys.get(at).map_or("", |k| k.0.as_str());
            let own = at > 0 && keys[at - 1].1 == client;
            let k = mint_key(lo, hi, client, own).unwrap();
            assert!(is_valid_key(&k) && lo < k.as_str() && (hi.is_empty() || k.as_str() < hi));
            keys.insert(at, (k, client));
        }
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
