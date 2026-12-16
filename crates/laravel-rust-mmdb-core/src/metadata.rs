//! MaxMind DB metadata representation and validation.

use std::collections::BTreeMap;

use crate::error::MmdbError;
use crate::value::Value;

/// Parsed and validated metadata from a MaxMind DB file.
///
/// PHP equivalent: `MaxMind\Db\Reader\Metadata`.
///
/// ```
/// use laravel_rust_mmdb_core::{Metadata, Reader};
///
/// // Metadata is obtained from an open Reader via `reader.metadata()`.
/// fn describe(meta: &Metadata) -> String {
///     format!("{} (v{}.{}, IPv{}, {} nodes)",
///         meta.database_type,
///         meta.binary_format_major_version,
///         meta.binary_format_minor_version,
///         meta.ip_version,
///         meta.node_count,
///     )
/// }
/// # let _ = (describe as fn(&Metadata) -> String, std::any::type_name::<Reader>());
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Metadata {
    /// Binary format major version (`binary_format_major_version`).
    ///
    /// PHP equivalent: `Metadata::$binaryFormatMajorVersion`.
    pub binary_format_major_version: u16,
    /// Binary format minor version (`binary_format_minor_version`).
    ///
    /// PHP equivalent: `Metadata::$binaryFormatMinorVersion`.
    pub binary_format_minor_version: u16,
    /// Database build timestamp in Unix epoch seconds (`build_epoch`).
    ///
    /// PHP equivalent: `Metadata::$buildEpoch`.
    pub build_epoch: u64,
    /// Human-readable database type identifier (`database_type`).
    ///
    /// PHP equivalent: `Metadata::$databaseType`.
    pub database_type: String,
    /// Optional locale-to-description map (`description`).
    ///
    /// PHP equivalent: `Metadata::$description`.
    pub description: BTreeMap<String, String>,
    /// IP version supported by the search tree: `4` or `6` (`ip_version`).
    ///
    /// PHP equivalent: `Metadata::$ipVersion`.
    pub ip_version: u16,
    /// Optional list of locale codes present in the database (`languages`).
    ///
    /// PHP equivalent: `Metadata::$languages`.
    pub languages: Vec<String>,
    /// Derived byte size of a single search-tree node (`record_size / 4`).
    ///
    /// PHP equivalent: `Metadata::$nodeByteSize`.
    pub node_byte_size: usize,
    /// Number of nodes in the binary search tree (`node_count`).
    ///
    /// PHP equivalent: `Metadata::$nodeCount`.
    pub node_count: u32,
    /// Bit width of each record in a search-tree node: `24`, `28`, or `32` (`record_size`).
    ///
    /// PHP equivalent: `Metadata::$recordSize`.
    pub record_size: u16,
    /// Derived total byte length of the search tree (`node_count * node_byte_size`).
    ///
    /// PHP equivalent: `Metadata::$searchTreeSize`.
    pub search_tree_size: u64,
}

impl Metadata {
    /// Parses and validates a decoded metadata [`Value`] according to the MaxMind DB v2 spec.
    pub(crate) fn from_value(value: Value) -> Result<Self, MmdbError> {
        let mut map = match value {
            Value::Map(map) => map,
            _ => {
                return Err(MmdbError::InvalidDatabase(
                    "database metadata must be a map".to_owned(),
                ));
            }
        };

        let binary_format_major_version = take_required_u16(&mut map, "binary_format_major_version")?;
        let binary_format_minor_version = take_required_u16(&mut map, "binary_format_minor_version")?;
        let build_epoch = take_required_u64(&mut map, "build_epoch")?;
        let database_type = take_required_string(&mut map, "database_type")?;
        let ip_version = take_required_u16(&mut map, "ip_version")?;
        let node_count = take_required_u32(&mut map, "node_count")?;
        let record_size = take_required_u16(&mut map, "record_size")?;

        if ip_version != 4 && ip_version != 6 {
            return Err(MmdbError::InvalidDatabase(format!(
                "metadata ip_version must be 4 or 6, got {ip_version}"
            )));
        }

        if record_size != 24 && record_size != 28 && record_size != 32 {
            return Err(MmdbError::InvalidDatabase(format!(
                "metadata record_size must be 24, 28, or 32, got {record_size}"
            )));
        }

        let languages = match map.remove("languages") {
            None => Vec::new(),
            Some(Value::Array(items)) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    match item {
                        Value::Utf8String(s) => out.push(s),
                        _ => {
                            return Err(MmdbError::InvalidDatabase(
                                "metadata field languages must contain only UTF-8 strings".to_owned(),
                            ));
                        }
                    }
                }
                out
            }
            Some(_) => {
                return Err(MmdbError::InvalidDatabase(
                    "metadata field languages must be an array of UTF-8 strings".to_owned(),
                ));
            }
        };

        let description = match map.remove("description") {
            None => BTreeMap::new(),
            Some(Value::Map(entries)) => {
                let mut out = BTreeMap::new();
                for (k, v) in entries {
                    match v {
                        Value::Utf8String(s) => {
                            out.insert(k, s);
                        }
                        _ => {
                            return Err(MmdbError::InvalidDatabase(
                                "metadata field description must map strings to UTF-8 strings".to_owned(),
                            ));
                        }
                    }
                }
                out
            }
            Some(_) => {
                return Err(MmdbError::InvalidDatabase(
                    "metadata field description must be a map".to_owned(),
                ));
            }
        };

        let node_byte_size = usize::from(record_size / 4);
        let search_tree_size = u64::from(node_count)
            .checked_mul(node_byte_size as u64)
            .ok_or_else(|| MmdbError::InvalidDatabase("metadata search_tree_size overflowed".to_owned()))?;

        if usize::try_from(search_tree_size).is_err() {
            return Err(MmdbError::InvalidDatabase(
                "metadata search_tree_size exceeds platform address space".to_owned(),
            ));
        }

        Ok(Self {
            binary_format_major_version,
            binary_format_minor_version,
            build_epoch,
            database_type,
            description,
            ip_version,
            languages,
            node_byte_size,
            node_count,
            record_size,
            search_tree_size,
        })
    }
}

fn value_as_u128(value: &Value) -> Option<u128> {
    match value {
        Value::Uint16(v) => Some(u128::from(*v)),
        Value::Uint32(v) => Some(u128::from(*v)),
        Value::Uint64(v) => Some(u128::from(*v)),
        Value::Uint128(v) => Some(*v),
        _ => None,
    }
}

fn take_required_u16(map: &mut BTreeMap<String, Value>, field: &str) -> Result<u16, MmdbError> {
    let raw = map
        .remove(field)
        .ok_or_else(|| MmdbError::InvalidDatabase(format!("missing required metadata field {field}")))?;
    let val = value_as_u128(&raw).ok_or_else(|| {
        MmdbError::InvalidDatabase(format!("metadata field {field} must be an unsigned integer"))
    })?;
    u16::try_from(val)
        .map_err(|_| MmdbError::InvalidDatabase(format!("metadata field {field} exceeds uint16 range")))
}

fn take_required_u32(map: &mut BTreeMap<String, Value>, field: &str) -> Result<u32, MmdbError> {
    let raw = map
        .remove(field)
        .ok_or_else(|| MmdbError::InvalidDatabase(format!("missing required metadata field {field}")))?;
    let val = value_as_u128(&raw).ok_or_else(|| {
        MmdbError::InvalidDatabase(format!("metadata field {field} must be an unsigned integer"))
    })?;
    u32::try_from(val)
        .map_err(|_| MmdbError::InvalidDatabase(format!("metadata field {field} exceeds uint32 range")))
}

fn take_required_u64(map: &mut BTreeMap<String, Value>, field: &str) -> Result<u64, MmdbError> {
    let raw = map
        .remove(field)
        .ok_or_else(|| MmdbError::InvalidDatabase(format!("missing required metadata field {field}")))?;
    let val = value_as_u128(&raw).ok_or_else(|| {
        MmdbError::InvalidDatabase(format!("metadata field {field} must be an unsigned integer"))
    })?;
    u64::try_from(val)
        .map_err(|_| MmdbError::InvalidDatabase(format!("metadata field {field} exceeds uint64 range")))
}

fn take_required_string(map: &mut BTreeMap<String, Value>, field: &str) -> Result<String, MmdbError> {
    let raw = map
        .remove(field)
        .ok_or_else(|| MmdbError::InvalidDatabase(format!("missing required metadata field {field}")))?;
    match raw {
        Value::Utf8String(s) => Ok(s),
        _ => Err(MmdbError::InvalidDatabase(format!(
            "metadata field {field} must be a UTF-8 string"
        ))),
    }
}
