//! Read-only LevelDB framing. Never open the live DB with a LevelDB engine:
//! that would acquire LOCK, recover logs and potentially compact the source.
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};

const BLOCK: usize = 32768;
const MAX_VALUE: usize = 16 * 1024 * 1024;
fn take<'a>(input: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let bytes = input.get(..n)?;
    *input = &input[n..];
    Some(bytes)
}

fn varint(input: &mut &[u8]) -> Option<usize> {
    let mut n = 0u64;
    for shift in (0..63).step_by(7) {
        let b = take(input, 1)?[0];
        n |= u64::from(b & 127) << shift;
        if b < 128 {
            return n.try_into().ok();
        }
    }
    None
}

fn decompress(data: &[u8]) -> Option<Vec<u8>> {
    if snap::raw::decompress_len(data).ok()? > MAX_VALUE {
        return None;
    }
    snap::raw::Decoder::new().decompress_vec(data).ok()
}

pub fn value(mut data: &[u8], blob: bool, emit: &mut impl FnMut(&[u8])) -> Option<()> {
    if !blob {
        varint(&mut data)?;
    } // IndexedDB record version
    let decoded;
    let mut data = if let Some(compressed) = data.strip_prefix(&[0xff, 0x11, 2]) {
        decoded = decompress(compressed)?;
        decoded.as_slice()
    } else {
        data
    };
    if data.len() > MAX_VALUE || !data.starts_with(&[0xff]) {
        return None;
    }
    // Blink envelope, optionally with a trailer offset + length, then the V8 version tag.
    if data.get(1).copied()? >= 17 {
        if data[1] == 17 {
            return None;
        } // external blob reference
        if data.get(2) == Some(&0xfe) {
            let offset =
                usize::try_from(u64::from_be_bytes(data.get(3..11)?.try_into().ok()?)).ok()?;
            let len = u32::from_be_bytes(data.get(11..15)?.try_into().ok()?) as usize;
            let end = if len == 0 {
                data.len()
            } else {
                data.get(offset..offset.checked_add(len)?)?;
                offset
            };
            data = data.get(15..end)?;
        } else {
            data = data.get(2..)?;
        }
    }
    if matches!(data, [0xff, 14..=16, ..]) {
        emit(data);
    }
    Some(())
}

fn batch(mut data: &[u8], emit: &mut impl FnMut(&[u8])) -> Option<()> {
    take(&mut data, 8)?;
    let count = u32::from_le_bytes(take(&mut data, 4)?.try_into().ok()?);
    for _ in 0..count {
        let op = take(&mut data, 1)?[0];
        let key_len = varint(&mut data)?;
        take(&mut data, key_len)?;
        match op {
            0 => continue, // delete
            1 => {
                let n = varint(&mut data)?;
                value(take(&mut data, n)?, false, emit);
            }
            _ => return None,
        }
    }
    Some(())
}

fn masked_crc(crc: u32) -> u32 {
    crc.rotate_right(15).wrapping_add(0xa282ead8)
}

/// Return a safe resume offset. A torn write (including a multi-block FIRST
/// without LAST) must be read again after the next append.
pub fn wal(
    file: &mut File,
    offset: u64,
    len: u64,
    emit: &mut impl FnMut(&[u8]),
) -> io::Result<u64> {
    file.seek(SeekFrom::Start(offset))?;
    let mut pos = offset;
    let mut resume = offset;
    let mut fragments = None::<Vec<u8>>;
    let mut block = vec![0; BLOCK];
    while pos < len {
        let remaining = BLOCK - pos as usize % BLOCK;
        let n = remaining.min((len - pos) as usize);
        file.read_exact(&mut block[..n])?;
        let mut p = 0;
        while p + 7 <= n {
            let head = &block[p..p + 7];
            let size = u16::from_le_bytes([head[4], head[5]]) as usize;
            let kind = head[6];
            if kind == 0 {
                break;
            }
            let end = p + 7 + size;
            if end > n {
                if n < remaining {
                    return Ok(resume);
                }
                fragments = None;
                break;
            }
            let payload = &block[p + 7..end];
            let crc = masked_crc(crc32c::crc32c(&block[p + 6..end]));
            p = end;
            if crc.to_le_bytes() != head[..4] {
                fragments = None;
                continue;
            }
            match kind {
                1 => {
                    fragments = None;
                    batch(payload, emit);
                }
                2 => fragments = Some(payload.to_vec()),
                3 | 4 => {
                    if let Some(bytes) = &mut fragments {
                        if bytes.len() + size > MAX_VALUE {
                            fragments = None;
                            continue;
                        }
                        bytes.extend_from_slice(payload);
                        if kind == 4 {
                            batch(bytes, emit);
                            fragments = None;
                        }
                    }
                }
                _ => fragments = None,
            }
            if fragments.is_none() {
                resume = pos + p as u64;
            }
        }
        pos += n as u64;
        if n == remaining && fragments.is_none() {
            resume = pos;
        }
    }
    Ok(resume)
}

fn block(data: &[u8], handle: &mut &[u8]) -> Option<Vec<u8>> {
    let offset = varint(handle)?;
    let size = varint(handle)?;
    if size > MAX_VALUE {
        return None;
    }
    let input = data.get(offset..)?;
    let payload = input.get(..size)?;
    let stored = input.get(size + 1..size + 5)?;
    if masked_crc(crc32c::crc32c(input.get(..=size)?)).to_le_bytes() != stored {
        return None;
    }
    match input[size] {
        0 => Some(payload.to_vec()),
        1 => decompress(payload),
        _ => None,
    }
}

fn entries(data: &[u8], mut visit: impl FnMut(&[u8])) -> Option<()> {
    let count = u32::from_le_bytes(data.last_chunk::<4>().copied()?) as usize;
    let mut body = data.get(
        ..data
            .len()
            .checked_sub(count.checked_add(1)?.checked_mul(4)?)?,
    )?;
    while !body.is_empty() {
        varint(&mut body)?; // shared key prefix
        let suffix = varint(&mut body)?;
        let len = varint(&mut body)?;
        take(&mut body, suffix)?;
        visit(take(&mut body, len)?);
    }
    Some(())
}

pub fn table(data: &[u8], emit: &mut impl FnMut(&[u8])) -> Option<()> {
    let mut footer = data.last_chunk::<48>()?.as_slice();
    if !footer.ends_with(&0xdb4775248b80fb57u64.to_le_bytes()) {
        return None;
    }
    varint(&mut footer)?;
    varint(&mut footer)?;
    let index = block(data, &mut footer)?;
    entries(&index, |mut handle| {
        if let Some(bytes) = block(data, &mut handle) {
            entries(&bytes, |v| {
                value(v, false, emit);
            });
        }
    })
}
