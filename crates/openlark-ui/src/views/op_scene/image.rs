//! Embedded pictures decoded from `data:` URLs.

use std::cell::RefCell;
use std::rc::Rc;

use base64::Engine as _;

/// Encoded bytes kept in memory across frames.
const BUDGET: usize = 96 * 1024 * 1024;

pub struct Picture {
    pub id: u64,
    pub bytes: Vec<u8>,
}

thread_local! {
    static PICTURES: RefCell<Vec<(u64, Option<Rc<Picture>>)>> = const { RefCell::new(Vec::new()) };
}

/// The picture behind `src`, or `None` when it is not embedded in the document.
pub fn picture(src: &str) -> Option<Rc<Picture>> {
    let payload = src.strip_prefix("data:image/")?;
    let id = fingerprint(src);
    PICTURES.with(|pictures| {
        let mut pictures = pictures.borrow_mut();
        if let Some(at) = pictures.iter().position(|(key, _)| *key == id) {
            let entry = pictures.remove(at);
            let found = entry.1.clone();
            pictures.push(entry);
            return found;
        }
        let decoded = payload
            .split_once(";base64,")
            .and_then(|(_, data)| {
                base64::engine::general_purpose::STANDARD
                    .decode(data.trim())
                    .ok()
            })
            .map(|bytes| Rc::new(Picture { id, bytes }));
        pictures.push((id, decoded.clone()));
        let size = |entry: &(u64, Option<Rc<Picture>>)| {
            entry.1.as_ref().map_or(0, |picture| picture.bytes.len())
        };
        while pictures.len() > 1 && pictures.iter().map(size).sum::<usize>() > BUDGET {
            pictures.remove(0);
        }
        decoded
    })
}

/// FNV-1a over the length and evenly spaced samples: these strings run to
/// megabytes and this is computed for every picture on every frame.
fn fingerprint(src: &str) -> u64 {
    const BLOCK: usize = 64;
    let bytes = src.as_bytes();
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut mix = |byte: u8| hash = (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
    bytes.len().to_le_bytes().into_iter().for_each(&mut mix);
    let step = (bytes.len() / BLOCK).max(BLOCK);
    for start in (0..bytes.len()).step_by(step) {
        let end = (start + BLOCK).min(bytes.len());
        bytes[start..end].iter().copied().for_each(&mut mix);
    }
    bytes[bytes.len().saturating_sub(BLOCK)..]
        .iter()
        .copied()
        .for_each(&mut mix);
    hash
}
