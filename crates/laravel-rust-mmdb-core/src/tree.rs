//! Binary search tree traversal for 24-, 28-, and 32-bit MaxMind DB nodes.

use crate::error::MmdbError;

/// Validated search-tree record bit width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecordSize {
    Bits24,
    Bits28,
    Bits32,
}

impl RecordSize {
    pub(crate) fn from_u16(bits: u16) -> Result<Self, MmdbError> {
        match bits {
            24 => Ok(Self::Bits24),
            28 => Ok(Self::Bits28),
            32 => Ok(Self::Bits32),
            other => Err(MmdbError::InvalidDatabase(format!(
                "unsupported record_size: {other}"
            ))),
        }
    }
}

/// Reads the left (`bit == 0`) or right (`bit == 1`) record from `node` in `tree`.
pub(crate) fn read_record(
    tree: &[u8],
    node: u32,
    bit: u8,
    record_size: RecordSize,
) -> Result<u32, MmdbError> {
    let node_idx = usize::try_from(node)
        .map_err(|_| MmdbError::InvalidDatabase("search tree node index overflow".to_owned()))?;

    match record_size {
        RecordSize::Bits24 => {
            let off = node_idx
                .checked_mul(6)
                .ok_or_else(|| MmdbError::InvalidDatabase("node byte offset overflow".to_owned()))?;
            let n = tree
                .get(off..off + 6)
                .ok_or_else(|| MmdbError::InvalidDatabase("search tree truncated".to_owned()))?;
            if bit == 0 {
                Ok((u32::from(n[0]) << 16) | (u32::from(n[1]) << 8) | u32::from(n[2]))
            } else {
                Ok((u32::from(n[3]) << 16) | (u32::from(n[4]) << 8) | u32::from(n[5]))
            }
        }
        RecordSize::Bits28 => {
            let off = node_idx
                .checked_mul(7)
                .ok_or_else(|| MmdbError::InvalidDatabase("node byte offset overflow".to_owned()))?;
            let n = tree
                .get(off..off + 7)
                .ok_or_else(|| MmdbError::InvalidDatabase("search tree truncated".to_owned()))?;
            if bit == 0 {
                let high = u32::from(n[3] & 0xF0) << 20;
                Ok(high | (u32::from(n[0]) << 16) | (u32::from(n[1]) << 8) | u32::from(n[2]))
            } else {
                let high = u32::from(n[3] & 0x0F) << 24;
                Ok(high | (u32::from(n[4]) << 16) | (u32::from(n[5]) << 8) | u32::from(n[6]))
            }
        }
        RecordSize::Bits32 => {
            let off = node_idx
                .checked_mul(8)
                .ok_or_else(|| MmdbError::InvalidDatabase("node byte offset overflow".to_owned()))?;
            let n = tree
                .get(off..off + 8)
                .ok_or_else(|| MmdbError::InvalidDatabase("search tree truncated".to_owned()))?;
            if bit == 0 {
                Ok(u32::from_be_bytes([n[0], n[1], n[2], n[3]]))
            } else {
                Ok(u32::from_be_bytes([n[4], n[5], n[6], n[7]]))
            }
        }
    }
}

/// Precomputes the starting node for IPv4 lookups inside an IPv6 search tree (`::/96`).
pub(crate) fn compute_ipv4_start(
    tree: &[u8],
    node_count: u32,
    record_size: RecordSize,
) -> Result<u32, MmdbError> {
    let mut node: u32 = 0;
    for _ in 0..96 {
        if node >= node_count {
            break;
        }
        node = read_record(tree, node, 0, record_size)?;
    }
    Ok(node)
}

/// Walks big-endian bits of `ip_bytes` starting from `start_node`.
///
/// Returns `(record, prefix_len)` where `record >= node_count` and `prefix_len` is
/// the number of bit steps consumed (`0..=32` for IPv4, `0..=128` for IPv6).
pub(crate) fn lookup_bits(
    tree: &[u8],
    node_count: u32,
    record_size: RecordSize,
    start_node: u32,
    ip_bytes: &[u8],
) -> Result<(u32, u8), MmdbError> {
    let mut node = start_node;
    let total_bits = ip_bytes.len() * 8;
    let mut bit_count: u8 = 0;

    for bit_idx in 0..total_bits {
        if node >= node_count {
            break;
        }
        let byte = ip_bytes[bit_idx >> 3];
        let bit = (byte >> (7 - (bit_idx & 7))) & 1;
        node = read_record(tree, node, bit, record_size)?;
        bit_count = u8::try_from(bit_idx + 1)
            .map_err(|_| MmdbError::InvalidDatabase("prefix length exceeded 128 bits".to_owned()))?;
    }

    if node < node_count {
        return Err(MmdbError::InvalidDatabase(
            "maximum search tree depth reached without finding a leaf node".to_owned(),
        ));
    }

    Ok((node, bit_count))
}
