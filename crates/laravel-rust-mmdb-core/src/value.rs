//! Decoded MaxMind DB data-section values.

use std::collections::BTreeMap;

/// A decoded value from a MaxMind DB data section.
///
/// Preserves the exact MMDB scalar and container types without lossy narrowing.
///
/// PHP equivalent: mixed value returned by `MaxMind\Db\Reader::get()` and
/// `MaxMind\Db\Reader::getWithPrefixLen()` (associative arrays, lists, scalars,
/// and decimal strings for large unsigned integers).
///
/// ```
/// use std::collections::BTreeMap;
/// use laravel_rust_mmdb_core::Value;
///
/// let mut country = BTreeMap::new();
/// country.insert("iso_code".to_owned(), Value::Utf8String("XA".to_owned()));
/// let mut root = BTreeMap::new();
/// root.insert("country".to_owned(), Value::Map(country));
///
/// let val = Value::Map(root);
/// assert_eq!(val.get_path(&["country", "iso_code"]).and_then(Value::as_str), Some("XA"));
/// ```
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Value {
    /// UTF-8 string (MMDB type 2).
    Utf8String(String),
    /// IEEE-754 binary64 floating-point number (MMDB type 3).
    Double(f64),
    /// Raw byte sequence (MMDB type 4).
    Bytes(Vec<u8>),
    /// Unsigned 16-bit integer (MMDB type 5).
    Uint16(u16),
    /// Unsigned 32-bit integer (MMDB type 6).
    Uint32(u32),
    /// Ordered key-value map with UTF-8 string keys (MMDB type 7).
    Map(BTreeMap<String, Value>),
    /// Signed 32-bit two's-complement integer (MMDB extended type 8).
    Int32(i32),
    /// Unsigned 64-bit integer (MMDB extended type 9).
    Uint64(u64),
    /// Unsigned 128-bit integer (MMDB extended type 10).
    Uint128(u128),
    /// Ordered sequence of values (MMDB extended type 11).
    Array(Vec<Value>),
    /// Boolean value (MMDB extended type 14).
    Bool(bool),
    /// IEEE-754 binary32 floating-point number (MMDB extended type 15).
    Float(f32),
}

impl Value {
    /// Returns the inner string slice if this value is [`Value::Utf8String`].
    ///
    /// PHP equivalent: reading a string field from the record returned by `Reader::get()`.
    ///
    /// ```
    /// use laravel_rust_mmdb_core::Value;
    ///
    /// assert_eq!(Value::Utf8String("Aurelia".to_owned()).as_str(), Some("Aurelia"));
    /// assert_eq!(Value::Bool(true).as_str(), None);
    /// ```
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Utf8String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Returns the inner byte slice if this value is [`Value::Bytes`].
    ///
    /// PHP equivalent: reading a binary string field decoded from MMDB type 4.
    ///
    /// ```
    /// use laravel_rust_mmdb_core::Value;
    ///
    /// assert_eq!(Value::Bytes(vec![0x00, 0xFF]).as_bytes(), Some(&[0x00, 0xFF][..]));
    /// assert_eq!(Value::Utf8String("hi".to_owned()).as_bytes(), None);
    /// ```
    #[must_use]
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(b) => Some(b.as_slice()),
            _ => None,
        }
    }

    /// Returns the inner `f64` if this value is [`Value::Double`].
    ///
    /// PHP equivalent: reading a `float` decoded from MMDB double (type 3).
    ///
    /// ```
    /// use laravel_rust_mmdb_core::Value;
    ///
    /// assert_eq!(Value::Double(52.3702).as_f64(), Some(52.3702));
    /// assert_eq!(Value::Uint16(1).as_f64(), None);
    /// ```
    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Double(v) => Some(*v),
            _ => None,
        }
    }

    /// Returns the inner `f32` if this value is [`Value::Float`].
    ///
    /// PHP equivalent: reading a `float` decoded from MMDB float (extended type 15).
    ///
    /// ```
    /// use laravel_rust_mmdb_core::Value;
    ///
    /// assert_eq!(Value::Float(3.25).as_f32(), Some(3.25));
    /// assert_eq!(Value::Double(3.25).as_f32(), None);
    /// ```
    #[must_use]
    pub fn as_f32(&self) -> Option<f32> {
        match self {
            Self::Float(v) => Some(*v),
            _ => None,
        }
    }

    /// Returns the inner `u16` if this value is [`Value::Uint16`].
    ///
    /// PHP equivalent: reading an integer decoded from MMDB uint16 (type 5).
    ///
    /// ```
    /// use laravel_rust_mmdb_core::Value;
    ///
    /// assert_eq!(Value::Uint16(701).as_u16(), Some(701));
    /// assert_eq!(Value::Uint32(701).as_u16(), None);
    /// ```
    #[must_use]
    pub fn as_u16(&self) -> Option<u16> {
        match self {
            Self::Uint16(v) => Some(*v),
            _ => None,
        }
    }

    /// Returns the inner `u32` if this value is [`Value::Uint32`].
    ///
    /// PHP equivalent: reading an integer decoded from MMDB uint32 (type 6).
    ///
    /// ```
    /// use laravel_rust_mmdb_core::Value;
    ///
    /// assert_eq!(Value::Uint32(99).as_u32(), Some(99));
    /// assert_eq!(Value::Uint16(99).as_u32(), None);
    /// ```
    #[must_use]
    pub fn as_u32(&self) -> Option<u32> {
        match self {
            Self::Uint32(v) => Some(*v),
            _ => None,
        }
    }

    /// Returns the inner `i32` if this value is [`Value::Int32`].
    ///
    /// PHP equivalent: reading a signed integer decoded from MMDB int32 (extended type 8).
    ///
    /// ```
    /// use laravel_rust_mmdb_core::Value;
    ///
    /// assert_eq!(Value::Int32(-42).as_i32(), Some(-42));
    /// assert_eq!(Value::Uint32(42).as_i32(), None);
    /// ```
    #[must_use]
    pub fn as_i32(&self) -> Option<i32> {
        match self {
            Self::Int32(v) => Some(*v),
            _ => None,
        }
    }

    /// Returns the inner `u64` if this value is [`Value::Uint64`].
    ///
    /// PHP equivalent: reading an `int` or decimal `string` decoded from MMDB uint64 (extended type 9).
    ///
    /// ```
    /// use laravel_rust_mmdb_core::Value;
    ///
    /// assert_eq!(Value::Uint64(u64::MAX).as_u64(), Some(u64::MAX));
    /// assert_eq!(Value::Uint32(1).as_u64(), None);
    /// ```
    #[must_use]
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Uint64(v) => Some(*v),
            _ => None,
        }
    }

    /// Returns the inner `u128` if this value is [`Value::Uint128`].
    ///
    /// PHP equivalent: reading an `int` or decimal `string` decoded from MMDB uint128 (extended type 10).
    ///
    /// ```
    /// use laravel_rust_mmdb_core::Value;
    ///
    /// assert_eq!(Value::Uint128(u128::MAX).as_u128(), Some(u128::MAX));
    /// assert_eq!(Value::Uint64(1).as_u128(), None);
    /// ```
    #[must_use]
    pub fn as_u128(&self) -> Option<u128> {
        match self {
            Self::Uint128(v) => Some(*v),
            _ => None,
        }
    }

    /// Returns the inner `bool` if this value is [`Value::Bool`].
    ///
    /// PHP equivalent: reading a boolean decoded from MMDB boolean (extended type 14).
    ///
    /// ```
    /// use laravel_rust_mmdb_core::Value;
    ///
    /// assert_eq!(Value::Bool(true).as_bool(), Some(true));
    /// assert_eq!(Value::Uint16(1).as_bool(), None);
    /// ```
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(*v),
            _ => None,
        }
    }

    /// Returns the inner slice if this value is [`Value::Array`].
    ///
    /// PHP equivalent: reading a list array returned by `Reader::get()`.
    ///
    /// ```
    /// use laravel_rust_mmdb_core::Value;
    ///
    /// let arr = Value::Array(vec![Value::Uint16(10), Value::Uint16(20)]);
    /// assert_eq!(arr.as_array().map(<[Value]>::len), Some(2));
    /// ```
    #[must_use]
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Self::Array(items) => Some(items.as_slice()),
            _ => None,
        }
    }

    /// Returns the inner map if this value is [`Value::Map`].
    ///
    /// PHP equivalent: reading an associative array returned by `Reader::get()`.
    ///
    /// ```
    /// use std::collections::BTreeMap;
    /// use laravel_rust_mmdb_core::Value;
    ///
    /// let map = Value::Map(BTreeMap::new());
    /// assert!(map.as_map().is_some());
    /// ```
    #[must_use]
    pub fn as_map(&self) -> Option<&BTreeMap<String, Value>> {
        match self {
            Self::Map(map) => Some(map),
            _ => None,
        }
    }

    /// Looks up a single field by key if this value is [`Value::Map`].
    ///
    /// PHP equivalent: `$record[$key] ?? null`.
    ///
    /// ```
    /// use std::collections::BTreeMap;
    /// use laravel_rust_mmdb_core::Value;
    ///
    /// let mut map = BTreeMap::new();
    /// map.insert("zone".to_owned(), Value::Utf8String("doc-v4-a".to_owned()));
    /// let val = Value::Map(map);
    /// assert_eq!(val.get_field("zone").and_then(Value::as_str), Some("doc-v4-a"));
    /// assert!(val.get_field("missing").is_none());
    /// ```
    #[must_use]
    pub fn get_field(&self, key: &str) -> Option<&Value> {
        self.as_map()?.get(key)
    }

    /// Walks a sequence of nested map keys and returns the target value if every key exists.
    ///
    /// PHP equivalent: nested array indexing such as `$record['city']['names']['en'] ?? null`.
    ///
    /// ```
    /// use std::collections::BTreeMap;
    /// use laravel_rust_mmdb_core::Value;
    ///
    /// let mut names = BTreeMap::new();
    /// names.insert("en".to_owned(), Value::Utf8String("Aurelia".to_owned()));
    /// let mut city = BTreeMap::new();
    /// city.insert("names".to_owned(), Value::Map(names));
    /// let mut root = BTreeMap::new();
    /// root.insert("city".to_owned(), Value::Map(city));
    ///
    /// let val = Value::Map(root);
    /// assert_eq!(val.get_path(&["city", "names", "en"]).and_then(Value::as_str), Some("Aurelia"));
    /// ```
    #[must_use]
    pub fn get_path(&self, keys: &[&str]) -> Option<&Value> {
        let mut current = self;
        for key in keys {
            current = current.get_field(key)?;
        }
        Some(current)
    }
}
