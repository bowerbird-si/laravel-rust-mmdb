//! Iterative, resource-bounded MaxMind DB v2 data-section decoder.

use std::collections::BTreeMap;

use crate::error::{LimitKind, MmdbError};
use crate::options::ReaderOptions;
use crate::value::Value;

const TYPE_EXTENDED: u8 = 0;
const TYPE_POINTER: u8 = 1;
const TYPE_UTF8_STRING: u8 = 2;
const TYPE_DOUBLE: u8 = 3;
const TYPE_BYTES: u8 = 4;
const TYPE_UINT16: u8 = 5;
const TYPE_UINT32: u8 = 6;
const TYPE_MAP: u8 = 7;
const TYPE_INT32: u8 = 8;
const TYPE_UINT64: u8 = 9;
const TYPE_UINT128: u8 = 10;
const TYPE_ARRAY: u8 = 11;
const TYPE_BOOLEAN: u8 = 14;
const TYPE_FLOAT: u8 = 15;

const MAX_PREALLOC_CAPACITY: usize = 1024;

enum Frame {
    Array {
        remaining: usize,
        items: Vec<Value>,
    },
    MapKey {
        remaining: usize,
        map: BTreeMap<String, Value>,
    },
    MapValue {
        remaining: usize,
        map: BTreeMap<String, Value>,
        key: String,
    },
    PointerReturn {
        return_offset: usize,
    },
}

/// Decodes a single MaxMind DB v2 value starting at `offset` within an isolated data slice.
///
/// Pointers inside `data` resolve relative to offset `0` of `data`. Enforces all
/// resource limits configured in `options` (`max_depth`, `max_values`, `max_payload_bytes`),
/// rejects direct pointer-to-pointer chains, validates UTF-8 strings, and never panics
/// on malformed input. Returns the decoded [`Value`] and the byte offset immediately
/// following the encoded value.
///
/// PHP equivalent: the decoding behind `MaxMind\Db\Reader::get`, for one value.
///
/// ```
/// use laravel_rust_mmdb_core::{ReaderOptions, Value, decode_data_value};
///
/// // Type 2 (UTF-8 string), size 2: "hi"
/// let bytes = [0x42, b'h', b'i'];
/// let (val, next) = decode_data_value(&bytes, 0, &ReaderOptions::new()).unwrap();
/// assert_eq!(val, Value::Utf8String("hi".to_owned()));
/// assert_eq!(next, 3);
/// ```
pub fn decode_data_value(
    data: &[u8],
    offset: usize,
    options: &ReaderOptions,
) -> Result<(Value, usize), MmdbError> {
    decode_internal(data, offset, options, false)
}

/// Decodes a metadata map from the metadata section slice (rejecting duplicate map keys).
pub(crate) fn decode_metadata_value(
    metadata_section: &[u8],
    options: &ReaderOptions,
) -> Result<(Value, usize), MmdbError> {
    decode_internal(metadata_section, 0, options, true)
}

fn decode_internal(
    data: &[u8],
    offset: usize,
    options: &ReaderOptions,
    reject_duplicate_keys: bool,
) -> Result<(Value, usize), MmdbError> {
    let max_depth = options.max_depth();
    let max_values = options.max_values();
    let max_payload_bytes = options.max_payload_bytes();

    if max_values == 0 {
        return Err(MmdbError::LimitExceeded {
            kind: LimitKind::MaxValues,
            limit: max_values,
        });
    }
    let mut remaining_values = max_values - 1;
    let mut remaining_payload = max_payload_bytes;

    let mut cursor = offset;
    let mut allow_pointer = true;
    let mut frames: Vec<Frame> = Vec::new();

    'decode: loop {
        let ctrl = read_u8(data, &mut cursor)?;
        let raw_type = ctrl >> 5;
        let size_bits = ctrl & 0x1F;

        if raw_type == TYPE_POINTER {
            if !allow_pointer {
                return Err(MmdbError::InvalidDatabase(
                    "pointer to another pointer".to_owned(),
                ));
            }
            if frames.len() >= max_depth {
                return Err(MmdbError::LimitExceeded {
                    kind: LimitKind::MaxDepth,
                    limit: max_depth,
                });
            }
            let target = read_pointer_target(data, &mut cursor, ctrl)?;
            if target >= data.len() {
                return Err(MmdbError::InvalidDatabase(
                    "pointer target out of bounds".to_owned(),
                ));
            }
            frames.push(Frame::PointerReturn {
                return_offset: cursor,
            });
            cursor = target;
            allow_pointer = false;
            continue 'decode;
        }

        let expecting_map_key = matches!(frames.last(), Some(Frame::MapKey { .. }))
            || matches!(
                frames.as_slice(),
                [.., Frame::MapKey { .. }, Frame::PointerReturn { .. }]
            );

        if expecting_map_key && raw_type != TYPE_UTF8_STRING {
            return Err(MmdbError::InvalidDatabase(
                "map key must be a UTF-8 string".to_owned(),
            ));
        }

        let field_type = if raw_type == TYPE_EXTENDED {
            let ext = read_u8(data, &mut cursor)?;
            if ext == 0 {
                return Err(MmdbError::InvalidDatabase(
                    "extended type byte 0 resolves to invalid type number 7".to_owned(),
                ));
            }
            ext.checked_add(7).ok_or_else(|| {
                MmdbError::InvalidDatabase(format!("unknown extended data type: {}", u16::from(ext) + 7))
            })?
        } else {
            raw_type
        };

        let mut value = match field_type {
            TYPE_UTF8_STRING => {
                let size = read_extended_size(data, &mut cursor, size_bits)?;
                charge_payload(&mut remaining_payload, size, max_payload_bytes)?;
                let slice = read_slice(data, &mut cursor, size)?;
                let text = std::str::from_utf8(slice)
                    .map_err(|_| MmdbError::InvalidDatabase("invalid UTF-8 in string field".to_owned()))?;
                Value::Utf8String(text.to_owned())
            }
            TYPE_BYTES => {
                let size = read_extended_size(data, &mut cursor, size_bits)?;
                charge_payload(&mut remaining_payload, size, max_payload_bytes)?;
                let slice = read_slice(data, &mut cursor, size)?;
                Value::Bytes(slice.to_vec())
            }
            TYPE_DOUBLE => {
                if size_bits != 8 {
                    return Err(MmdbError::InvalidDatabase(format!(
                        "double field must have size 8, got size code {size_bits}"
                    )));
                }
                let slice = read_slice(data, &mut cursor, 8)?;
                let mut buf = [0u8; 8];
                buf.copy_from_slice(slice);
                Value::Double(f64::from_be_bytes(buf))
            }
            TYPE_FLOAT => {
                if size_bits != 4 {
                    return Err(MmdbError::InvalidDatabase(format!(
                        "float field must have size 4, got size code {size_bits}"
                    )));
                }
                let slice = read_slice(data, &mut cursor, 4)?;
                let mut buf = [0u8; 4];
                buf.copy_from_slice(slice);
                Value::Float(f32::from_be_bytes(buf))
            }
            TYPE_UINT16 => {
                if size_bits > 2 {
                    return Err(MmdbError::InvalidDatabase(format!(
                        "uint16 field exceeds 2 bytes (size code {size_bits})"
                    )));
                }
                let size = usize::from(size_bits);
                let slice = read_slice(data, &mut cursor, size)?;
                let mut buf = [0u8; 2];
                buf[2 - size..].copy_from_slice(slice);
                Value::Uint16(u16::from_be_bytes(buf))
            }
            TYPE_UINT32 => {
                if size_bits > 4 {
                    return Err(MmdbError::InvalidDatabase(format!(
                        "uint32 field exceeds 4 bytes (size code {size_bits})"
                    )));
                }
                let size = usize::from(size_bits);
                let slice = read_slice(data, &mut cursor, size)?;
                let mut buf = [0u8; 4];
                buf[4 - size..].copy_from_slice(slice);
                Value::Uint32(u32::from_be_bytes(buf))
            }
            TYPE_INT32 => {
                if size_bits > 4 {
                    return Err(MmdbError::InvalidDatabase(format!(
                        "int32 field exceeds 4 bytes (size code {size_bits})"
                    )));
                }
                let size = usize::from(size_bits);
                let slice = read_slice(data, &mut cursor, size)?;
                let mut buf = [0u8; 4];
                buf[4 - size..].copy_from_slice(slice);
                Value::Int32(i32::from_be_bytes(buf))
            }
            TYPE_UINT64 => {
                if size_bits > 8 {
                    return Err(MmdbError::InvalidDatabase(format!(
                        "uint64 field exceeds 8 bytes (size code {size_bits})"
                    )));
                }
                let size = usize::from(size_bits);
                let slice = read_slice(data, &mut cursor, size)?;
                let mut buf = [0u8; 8];
                buf[8 - size..].copy_from_slice(slice);
                Value::Uint64(u64::from_be_bytes(buf))
            }
            TYPE_UINT128 => {
                if size_bits > 16 {
                    return Err(MmdbError::InvalidDatabase(format!(
                        "uint128 field exceeds 16 bytes (size code {size_bits})"
                    )));
                }
                let size = usize::from(size_bits);
                let slice = read_slice(data, &mut cursor, size)?;
                let mut buf = [0u8; 16];
                buf[16 - size..].copy_from_slice(slice);
                Value::Uint128(u128::from_be_bytes(buf))
            }
            TYPE_BOOLEAN => {
                if size_bits > 1 {
                    return Err(MmdbError::InvalidDatabase(format!(
                        "boolean field must have size 0 or 1, got size code {size_bits}"
                    )));
                }
                Value::Bool(size_bits == 1)
            }
            TYPE_ARRAY => {
                let size = read_extended_size(data, &mut cursor, size_bits)?;
                if frames.len() >= max_depth {
                    return Err(MmdbError::LimitExceeded {
                        kind: LimitKind::MaxDepth,
                        limit: max_depth,
                    });
                }
                if size > remaining_values {
                    return Err(MmdbError::LimitExceeded {
                        kind: LimitKind::MaxValues,
                        limit: max_values,
                    });
                }
                remaining_values -= size;
                if size == 0 {
                    Value::Array(Vec::new())
                } else {
                    frames.push(Frame::Array {
                        remaining: size,
                        items: array_buffer(size, data.len().saturating_sub(cursor)),
                    });
                    allow_pointer = true;
                    continue 'decode;
                }
            }
            TYPE_MAP => {
                let size = read_extended_size(data, &mut cursor, size_bits)?;
                if frames.len() >= max_depth {
                    return Err(MmdbError::LimitExceeded {
                        kind: LimitKind::MaxDepth,
                        limit: max_depth,
                    });
                }
                if size > remaining_values / 2 {
                    return Err(MmdbError::LimitExceeded {
                        kind: LimitKind::MaxValues,
                        limit: max_values,
                    });
                }
                remaining_values -= size * 2;
                if size == 0 {
                    Value::Map(BTreeMap::new())
                } else {
                    frames.push(Frame::MapKey {
                        remaining: size,
                        map: BTreeMap::new(),
                    });
                    allow_pointer = true;
                    continue 'decode;
                }
            }
            other => {
                return Err(MmdbError::InvalidDatabase(format!(
                    "unknown or deprecated data type: {other}"
                )));
            }
        };

        loop {
            match frames.pop() {
                None => return Ok((value, cursor)),
                Some(Frame::PointerReturn { return_offset }) => {
                    cursor = return_offset;
                }
                Some(Frame::Array {
                    mut remaining,
                    mut items,
                }) => {
                    items.push(value);
                    remaining -= 1;
                    if remaining == 0 {
                        value = Value::Array(items);
                    } else {
                        frames.push(Frame::Array { remaining, items });
                        allow_pointer = true;
                        continue 'decode;
                    }
                }
                Some(Frame::MapKey { remaining, map }) => {
                    let key = match value {
                        Value::Utf8String(k) => k,
                        _ => {
                            return Err(MmdbError::InvalidDatabase(
                                "map key must be a UTF-8 string".to_owned(),
                            ));
                        }
                    };
                    if reject_duplicate_keys && map.contains_key(&key) {
                        return Err(MmdbError::InvalidDatabase(format!(
                            "duplicate key \"{key}\" in metadata map"
                        )));
                    }
                    frames.push(Frame::MapValue { remaining, map, key });
                    allow_pointer = true;
                    continue 'decode;
                }
                Some(Frame::MapValue {
                    mut remaining,
                    mut map,
                    key,
                }) => {
                    map.insert(key, value);
                    remaining -= 1;
                    if remaining == 0 {
                        value = Value::Map(map);
                    } else {
                        frames.push(Frame::MapKey { remaining, map });
                        allow_pointer = true;
                        continue 'decode;
                    }
                }
            }
        }
    }
}

fn charge_payload(remaining: &mut usize, size: usize, limit: usize) -> Result<(), MmdbError> {
    if size > *remaining {
        return Err(MmdbError::LimitExceeded {
            kind: LimitKind::MaxPayloadBytes,
            limit,
        });
    }
    *remaining -= size;
    Ok(())
}

fn read_u8(data: &[u8], cursor: &mut usize) -> Result<u8, MmdbError> {
    let byte = *data
        .get(*cursor)
        .ok_or_else(|| MmdbError::InvalidDatabase("unexpected end of data section".to_owned()))?;
    *cursor = cursor
        .checked_add(1)
        .ok_or_else(|| MmdbError::InvalidDatabase("data offset overflow".to_owned()))?;
    Ok(byte)
}

fn read_slice<'a>(data: &'a [u8], cursor: &mut usize, len: usize) -> Result<&'a [u8], MmdbError> {
    let end = cursor
        .checked_add(len)
        .ok_or_else(|| MmdbError::InvalidDatabase("data slice length overflow".to_owned()))?;
    let slice = data
        .get(*cursor..end)
        .ok_or_else(|| MmdbError::InvalidDatabase("unexpected end of data section".to_owned()))?;
    *cursor = end;
    Ok(slice)
}

fn read_extended_size(data: &[u8], cursor: &mut usize, size_bits: u8) -> Result<usize, MmdbError> {
    match size_bits {
        0..=28 => Ok(usize::from(size_bits)),
        29 => {
            let b0 = read_u8(data, cursor)?;
            Ok(29 + usize::from(b0))
        }
        30 => {
            let s = read_slice(data, cursor, 2)?;
            let n = u16::from_be_bytes([s[0], s[1]]);
            Ok(285 + usize::from(n))
        }
        31 => {
            let s = read_slice(data, cursor, 3)?;
            let n = (u32::from(s[0]) << 16) | (u32::from(s[1]) << 8) | u32::from(s[2]);
            let total = 65_821u32 + n;
            usize::try_from(total)
                .map_err(|_| MmdbError::InvalidDatabase("extended size exceeds platform usize".to_owned()))
        }
        _ => Err(MmdbError::InvalidDatabase(format!(
            "invalid control size bits: {size_bits}"
        ))),
    }
}

fn read_pointer_target(data: &[u8], cursor: &mut usize, ctrl: u8) -> Result<usize, MmdbError> {
    let ss = (ctrl >> 3) & 0x03;
    let vvv = u64::from(ctrl & 0x07);

    let offset: u64 = match ss {
        0 => {
            let b0 = u64::from(read_u8(data, cursor)?);
            (vvv << 8) | b0
        }
        1 => {
            let s = read_slice(data, cursor, 2)?;
            let val = (vvv << 16) | u64::from(u16::from_be_bytes([s[0], s[1]]));
            val + 2048
        }
        2 => {
            let s = read_slice(data, cursor, 3)?;
            let val = (vvv << 24) | (u64::from(s[0]) << 16) | (u64::from(s[1]) << 8) | u64::from(s[2]);
            val + 526_336
        }
        3 => {
            let s = read_slice(data, cursor, 4)?;
            u64::from(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
        }
        _ => unreachable!(),
    };

    usize::try_from(offset)
        .map_err(|_| MmdbError::InvalidDatabase("pointer offset exceeds platform address space".to_owned()))
}

fn array_buffer(size: usize, available: usize) -> Vec<Value> {
    Vec::with_capacity(size.min(MAX_PREALLOC_CAPACITY).min(available))
}

#[test]
fn initial_array_capacity() {
    assert_eq!(array_buffer(17, 100).capacity(), 17);
    assert_eq!(array_buffer(100, 17).capacity(), 17);
    assert_eq!(array_buffer(usize::MAX, usize::MAX).capacity(), 1024);
}
