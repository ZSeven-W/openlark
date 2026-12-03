//! Binary batch codec (`MAGIC = 0x4a`, `VERSION = 1`) and unsigned LEB128 varint reader/writer.

use crate::error::CollabError;
use crate::id::{Anchor, OpId, Side, MAX_SAFE_INT};
use crate::ops::Op;

/// Batch header magic `'J'` (`0x4a`).
pub const MAGIC: u8 = 0x4a;

/// Batch format version.
pub const VERSION: u8 = 1;

pub const TAG_BCREATE: u8 = 1;
pub const TAG_BMOVE: u8 = 2;
pub const TAG_BSET: u8 = 3;
pub const TAG_BDEL: u8 = 4;
pub const TAG_TINS: u8 = 5;
pub const TAG_TDEL: u8 = 6;
pub const TAG_MARK: u8 = 7;
pub const TAG_TTABLE: u8 = 8;

/// Growable binary writer using unsigned LEB128 varints (up to `2^53 - 1`).
#[derive(Debug, Default, Clone)]
pub struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Self {
            buf: Vec::with_capacity(64),
        }
    }

    pub fn with_capacity(cap: usize) -> Self {
        Self {
            buf: Vec::with_capacity(cap),
        }
    }

    pub fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    /// Writes an unsigned LEB128 varint (must fit in `0..=2^53-1`).
    pub fn uvar(&mut self, mut v: u64) -> Result<(), CollabError> {
        if v > MAX_SAFE_INT {
            return Err(CollabError::IntegerOverflow);
        }
        while v >= 0x80 {
            self.buf.push(((v & 0x7f) as u8) | 0x80);
            v >>= 7;
        }
        self.buf.push(v as u8);
        Ok(())
    }

    /// Writes a varint length followed by raw UTF-8 bytes.
    pub fn str(&mut self, s: &str) -> Result<(), CollabError> {
        let bytes = s.as_bytes();
        self.uvar(bytes.len() as u64)?;
        self.buf.extend_from_slice(bytes);
        Ok(())
    }

    /// Writes an `OpId` as `(client, clock)` varints.
    pub fn id(&mut self, id: OpId) -> Result<(), CollabError> {
        self.uvar(id.client)?;
        self.uvar(id.clock)
    }

    /// Writes a varint length followed by raw bytes.
    pub fn blob(&mut self, b: &[u8]) -> Result<(), CollabError> {
        self.uvar(b.len() as u64)?;
        self.buf.extend_from_slice(b);
        Ok(())
    }

    /// Consumes the writer and returns the encoded byte buffer.
    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    /// Returns a slice of currently written bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf
    }
}

/// Cursor-based binary reader with strict bounds and UTF-8 checks.
#[derive(Debug, Clone)]
pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub fn done(&self) -> bool {
        self.pos >= self.buf.len()
    }

    pub fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    pub fn u8(&mut self) -> Result<u8, CollabError> {
        if self.pos >= self.buf.len() {
            return Err(CollabError::UnexpectedEof);
        }
        let b = self.buf[self.pos];
        self.pos += 1;
        Ok(b)
    }

    pub fn uvar(&mut self) -> Result<u64, CollabError> {
        let mut v: u64 = 0;
        for k in 0..8u32 {
            let x = self.u8()?;
            v |= ((x & 0x7f) as u64) << (7 * k);
            if x < 0x80 {
                if v > MAX_SAFE_INT {
                    return Err(CollabError::IntegerOverflow);
                }
                return Ok(v);
            }
        }
        Err(CollabError::VarintTooLong)
    }

    pub fn str(&mut self) -> Result<String, CollabError> {
        let n = self.uvar()? as usize;
        if n > self.remaining() {
            return Err(CollabError::UnexpectedEof);
        }
        let slice = &self.buf[self.pos..self.pos + n];
        let s = std::str::from_utf8(slice)
            .map_err(|_| CollabError::InvalidUtf8)?
            .to_owned();
        self.pos += n;
        Ok(s)
    }

    pub fn id(&mut self) -> Result<OpId, CollabError> {
        Ok(OpId {
            client: self.uvar()?,
            clock: self.uvar()?,
        })
    }

    pub fn blob(&mut self) -> Result<Vec<u8>, CollabError> {
        let n = self.uvar()? as usize;
        if n > self.remaining() {
            return Err(CollabError::UnexpectedEof);
        }
        let out = self.buf[self.pos..self.pos + n].to_vec();
        self.pos += n;
        Ok(out)
    }

    pub fn side(&mut self) -> Result<Side, CollabError> {
        let s = self.u8()?;
        if s > 1 {
            return Err(CollabError::BadSide(s));
        }
        Ok(s)
    }

    pub fn anchor(&mut self) -> Result<Anchor, CollabError> {
        Ok(Anchor {
            char_id: self.id()?,
            side: self.side()?,
        })
    }
}

/// Writes a single operation to `w`.
pub fn write_op(w: &mut Writer, op: &Op) -> Result<(), CollabError> {
    match op {
        Op::BCreate {
            id,
            parent,
            pos,
            block_type,
        } => {
            w.u8(TAG_BCREATE);
            w.id(*id)?;
            w.id(*parent)?;
            w.str(pos)?;
            w.str(block_type)?;
        }
        Op::BMove {
            id,
            block,
            parent,
            pos,
        } => {
            w.u8(TAG_BMOVE);
            w.id(*id)?;
            w.id(*block)?;
            w.id(*parent)?;
            w.str(pos)?;
        }
        Op::BSet {
            id,
            block,
            key,
            value,
        } => {
            w.u8(TAG_BSET);
            w.id(*id)?;
            w.id(*block)?;
            w.str(key)?;
            w.str(value)?;
        }
        Op::BDel { id, block } => {
            w.u8(TAG_BDEL);
            w.id(*id)?;
            w.id(*block)?;
        }
        Op::TIns {
            id,
            block,
            parent,
            side,
            text,
        } => {
            if *side > 1 {
                return Err(CollabError::BadSide(*side));
            }
            w.u8(TAG_TINS);
            w.id(*id)?;
            w.id(*block)?;
            w.id(*parent)?;
            w.u8(*side);
            w.str(text)?;
        }
        Op::TDel {
            id,
            block,
            target,
            len,
        } => {
            w.u8(TAG_TDEL);
            w.id(*id)?;
            w.id(*block)?;
            w.id(*target)?;
            w.uvar(*len)?;
        }
        Op::Mark {
            id,
            block,
            key,
            value,
            start,
            end,
        } => {
            if start.side > 1 {
                return Err(CollabError::BadSide(start.side));
            }
            if end.side > 1 {
                return Err(CollabError::BadSide(end.side));
            }
            w.u8(TAG_MARK);
            w.id(*id)?;
            w.id(*block)?;
            w.str(key)?;
            match value {
                None => w.u8(0),
                Some(v) => {
                    w.u8(1);
                    w.str(v)?;
                }
            }
            w.id(start.char_id)?;
            w.u8(start.side);
            w.id(end.char_id)?;
            w.u8(end.side);
        }
        Op::TTable { id, block, payload } => {
            w.u8(TAG_TTABLE);
            w.id(*id)?;
            w.id(*block)?;
            w.blob(payload)?;
        }
    }
    Ok(())
}

/// Reads a single operation from `r`.
pub fn read_op(r: &mut Reader<'_>) -> Result<Op, CollabError> {
    let tag = r.u8()?;
    let id = r.id()?;
    match tag {
        TAG_BCREATE => Ok(Op::BCreate {
            id,
            parent: r.id()?,
            pos: r.str()?,
            block_type: r.str()?,
        }),
        TAG_BMOVE => Ok(Op::BMove {
            id,
            block: r.id()?,
            parent: r.id()?,
            pos: r.str()?,
        }),
        TAG_BSET => Ok(Op::BSet {
            id,
            block: r.id()?,
            key: r.str()?,
            value: r.str()?,
        }),
        TAG_BDEL => Ok(Op::BDel { id, block: r.id()? }),
        TAG_TINS => Ok(Op::TIns {
            id,
            block: r.id()?,
            parent: r.id()?,
            side: r.side()?,
            text: r.str()?,
        }),
        TAG_TDEL => Ok(Op::TDel {
            id,
            block: r.id()?,
            target: r.id()?,
            len: r.uvar()?,
        }),
        TAG_MARK => {
            let block = r.id()?;
            let key = r.str()?;
            let has = r.u8()?;
            if has > 1 {
                return Err(CollabError::BadFlag(has));
            }
            let value = if has == 1 { Some(r.str()?) } else { None };
            let start = r.anchor()?;
            let end = r.anchor()?;
            Ok(Op::Mark {
                id,
                block,
                key,
                value,
                start,
                end,
            })
        }
        TAG_TTABLE => Ok(Op::TTable {
            id,
            block: r.id()?,
            payload: r.blob()?,
        }),
        _ => Err(CollabError::UnknownOpTag(tag)),
    }
}

/// Encodes a batch of operations into binary wire format.
pub fn encode_ops(ops: &[Op]) -> Result<Vec<u8>, CollabError> {
    let mut w = Writer::new();
    w.u8(MAGIC);
    w.u8(VERSION);
    w.uvar(ops.len() as u64)?;
    for op in ops {
        write_op(&mut w, op)?;
    }
    Ok(w.into_bytes())
}

/// Decodes a binary batch produced by `encode_ops` (or the TS/Go encoders).
pub fn decode_ops(bytes: &[u8]) -> Result<Vec<Op>, CollabError> {
    let mut r = Reader::new(bytes);
    let magic = r.u8()?;
    if magic != MAGIC {
        return Err(CollabError::BadMagic(magic));
    }
    let version = r.u8()?;
    if version != VERSION {
        return Err(CollabError::UnsupportedVersion(version));
    }
    let n = r.uvar()? as usize;
    if n > r.remaining() {
        return Err(CollabError::UnexpectedEof);
    }
    let mut ops = Vec::with_capacity(n);
    for _ in 0..n {
        ops.push(read_op(&mut r)?);
    }
    if !r.done() {
        return Err(CollabError::TrailingBytes);
    }
    Ok(ops)
}

/// Encodes bytes as lowercase hexadecimal.
pub fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Decodes a hexadecimal string into raw bytes.
pub fn from_hex(s: &str) -> Result<Vec<u8>, CollabError> {
    let bytes = s.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return Err(CollabError::InvalidHex);
    }
    let nibble = |b: u8| -> Result<u8, CollabError> {
        match b {
            b'0'..=b'9' => Ok(b - b'0'),
            b'a'..=b'f' => Ok(b - b'a' + 10),
            b'A'..=b'F' => Ok(b - b'A' + 10),
            _ => Err(CollabError::InvalidHex),
        }
    };
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.as_chunks::<2>().0 {
        out.push((nibble(chunk[0])? << 4) | nibble(chunk[1])?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::ROOT;

    #[test]
    fn rejects_malformed_batches() {
        assert_eq!(decode_ops(&[]), Err(CollabError::UnexpectedEof));
        assert_eq!(decode_ops(&[0x00, 1, 0]), Err(CollabError::BadMagic(0x00)));
        assert_eq!(
            decode_ops(&[MAGIC, 2, 0]),
            Err(CollabError::UnsupportedVersion(2))
        );
        assert_eq!(
            decode_ops(&[MAGIC, 1, 1, 99, 1, 1]),
            Err(CollabError::UnknownOpTag(99))
        );
        let ok = encode_ops(&[Op::BDel {
            id: OpId { client: 1, clock: 2 },
            block: ROOT,
        }])
        .unwrap();
        assert_eq!(
            decode_ops(&ok[..ok.len() - 1]),
            Err(CollabError::UnexpectedEof)
        );
        let mut with_trailing = ok.clone();
        with_trailing.push(0);
        assert_eq!(decode_ops(&with_trailing), Err(CollabError::TrailingBytes));
    }

    #[test]
    fn ttable_roundtrip() {
        let ops = vec![Op::TTable {
            id: OpId { client: 7, clock: 9 },
            block: OpId { client: 1, clock: 1 },
            payload: vec![1, 2, 3, 250, 0],
        }];
        let enc = encode_ops(&ops).unwrap();
        assert_eq!(decode_ops(&enc).unwrap(), ops);
    }
}
