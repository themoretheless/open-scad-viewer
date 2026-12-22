//! Repository-owned document values and bounded JSON/binary codecs.
use std::{
    collections::BTreeMap,
    fmt,
    ops::{Index, IndexMut},
};

mod binary;
mod json_parser;
pub use binary::{decode_binary, encode_binary};
use json_parser::parse_json;
pub type Map<K, V> = BTreeMap<K, V>;
#[derive(Debug, Clone)]
pub struct Error(pub String);
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;
pub fn error(s: impl Into<String>) -> Error {
    Error(s.into())
}
#[derive(Debug, Clone, PartialEq)]
pub enum Number {
    Unsigned(u64),
    Signed(i64),
    Float(f64),
}
impl Number {
    pub fn from_f64(v: f64) -> Option<Self> {
        v.is_finite().then_some(Self::Float(v))
    }
    pub fn as_f64(&self) -> Option<f64> {
        Some(match self {
            Self::Unsigned(v) => *v as f64,
            Self::Signed(v) => *v as f64,
            Self::Float(v) => *v,
        })
    }
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Unsigned(v) => Some(*v),
            Self::Signed(v) => u64::try_from(*v).ok(),
            _ => None,
        }
    }
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Signed(v) => Some(*v),
            Self::Unsigned(v) => i64::try_from(*v).ok(),
            _ => None,
        }
    }
}
/// Shortest round-trip float text on the wire: a positive exponent carries an
/// explicit `+`. Formats into a stack buffer, so no per-number allocation.
fn write_float(out: &mut dyn fmt::Write, v: f64) -> fmt::Result {
    use std::fmt::Write as _;
    struct Buffer {
        bytes: [u8; 48],
        len: usize,
    }
    impl fmt::Write for Buffer {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            let end = self.len + text.len();
            if end > self.bytes.len() {
                return Err(fmt::Error);
            }
            self.bytes[self.len..end].copy_from_slice(text.as_bytes());
            self.len = end;
            Ok(())
        }
    }
    let mut buffer = Buffer {
        bytes: [0; 48],
        len: 0,
    };
    write!(buffer, "{v:?}")?;
    let text = std::str::from_utf8(&buffer.bytes[..buffer.len]).map_err(|_| fmt::Error)?;
    if let Some(position) = text.find('e') {
        let exponent = &text[position + 1..];
        if !exponent.starts_with('-') {
            out.write_str(&text[..=position])?;
            out.write_str("+")?;
            return out.write_str(exponent);
        }
    }
    out.write_str(text)
}
impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsigned(v) => write!(f, "{v}"),
            Self::Signed(v) => write!(f, "{v}"),
            Self::Float(v) => write_float(f, *v),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Value {
    #[default]
    Null,
    Bool(bool),
    Number(Number),
    String(String),
    Array(Vec<Value>),
    Object(Map<String, Value>),
}
impl Value {
    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }
    pub fn is_object(&self) -> bool {
        matches!(self, Self::Object(_))
    }
    pub fn is_array(&self) -> bool {
        matches!(self, Self::Array(_))
    }
    pub fn is_string(&self) -> bool {
        matches!(self, Self::String(_))
    }
    pub fn is_number(&self) -> bool {
        matches!(self, Self::Number(_))
    }
    pub fn is_boolean(&self) -> bool {
        matches!(self, Self::Bool(_))
    }
    pub fn is_u64(&self) -> bool {
        self.as_u64().is_some()
    }
    pub fn is_i64(&self) -> bool {
        self.as_i64().is_some()
    }
    pub fn is_f64(&self) -> bool {
        matches!(self, Self::Number(Number::Float(_)))
    }
    pub fn as_str(&self) -> Option<&str> {
        if let Self::String(v) = self {
            Some(v)
        } else {
            None
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        if let Self::Bool(v) = self {
            Some(*v)
        } else {
            None
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        if let Self::Number(v) = self {
            v.as_f64()
        } else {
            None
        }
    }
    pub fn as_u64(&self) -> Option<u64> {
        if let Self::Number(v) = self {
            v.as_u64()
        } else {
            None
        }
    }
    pub fn as_i64(&self) -> Option<i64> {
        if let Self::Number(v) = self {
            v.as_i64()
        } else {
            None
        }
    }
    pub fn as_array(&self) -> Option<&Vec<Value>> {
        if let Self::Array(v) = self {
            Some(v)
        } else {
            None
        }
    }
    pub fn as_array_mut(&mut self) -> Option<&mut Vec<Value>> {
        if let Self::Array(v) = self {
            Some(v)
        } else {
            None
        }
    }
    pub fn as_object(&self) -> Option<&Map<String, Value>> {
        if let Self::Object(v) = self {
            Some(v)
        } else {
            None
        }
    }
    pub fn as_object_mut(&mut self) -> Option<&mut Map<String, Value>> {
        if let Self::Object(v) = self {
            Some(v)
        } else {
            None
        }
    }
    pub fn get<I: ValueIndex>(&self, i: I) -> Option<&Value> {
        i.get(self)
    }
    pub fn get_mut<I: ValueIndex>(&mut self, i: I) -> Option<&mut Value> {
        i.get_mut(self)
    }
    pub fn take(&mut self) -> Self {
        std::mem::take(self)
    }
    pub fn pointer(&self, path: &str) -> Option<&Value> {
        if path.is_empty() {
            return Some(self);
        }
        if !path.starts_with('/') {
            return None;
        }
        let mut v = self;
        for k in path[1..].split('/') {
            let k = k.replace("~1", "/").replace("~0", "~");
            v = if v.is_array() {
                v.get(k.parse::<usize>().ok()?)?
            } else {
                v.get(k.as_str())?
            };
        }
        Some(v)
    }
}
pub trait ValueIndex {
    fn get(self, v: &Value) -> Option<&Value>;
    fn get_mut(self, v: &mut Value) -> Option<&mut Value>;
    fn insert(self, v: &mut Value) -> &mut Value;
}
impl ValueIndex for &str {
    fn get(self, v: &Value) -> Option<&Value> {
        v.as_object()?.get(self)
    }
    fn get_mut(self, v: &mut Value) -> Option<&mut Value> {
        v.as_object_mut()?.get_mut(self)
    }
    fn insert(self, v: &mut Value) -> &mut Value {
        if v.is_null() {
            *v = Value::Object(Map::new())
        }
        v.as_object_mut()
            .expect("object index")
            .entry(self.into())
            .or_default()
    }
}
impl ValueIndex for &String {
    fn get(self, v: &Value) -> Option<&Value> {
        ValueIndex::get(self.as_str(), v)
    }
    fn get_mut(self, v: &mut Value) -> Option<&mut Value> {
        ValueIndex::get_mut(self.as_str(), v)
    }
    fn insert(self, v: &mut Value) -> &mut Value {
        ValueIndex::insert(self.as_str(), v)
    }
}
impl ValueIndex for usize {
    fn get(self, v: &Value) -> Option<&Value> {
        v.as_array()?.get(self)
    }
    fn get_mut(self, v: &mut Value) -> Option<&mut Value> {
        v.as_array_mut()?.get_mut(self)
    }
    fn insert(self, v: &mut Value) -> &mut Value {
        &mut v.as_array_mut().expect("array index")[self]
    }
}
static NULL: Value = Value::Null;
impl<I: ValueIndex> Index<I> for Value {
    type Output = Value;
    fn index(&self, i: I) -> &Value {
        i.get(self).unwrap_or(&NULL)
    }
}
impl<I: ValueIndex> IndexMut<I> for Value {
    fn index_mut(&mut self, i: I) -> &mut Value {
        i.insert(self)
    }
}
pub trait Serialize {
    fn to_value(&self) -> Value;
    /// Encodes straight into a writer. The default builds a `Value`; types
    /// with a native representation (notably `Value` itself) override it.
    fn write_json(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        write!(out, "{}", self.to_value())
    }
}
pub trait Deserialize<'a>: Sized {
    fn from_value(v: Value) -> Result<Self>;
}
pub fn to_value<T: Serialize>(v: T) -> Result<Value> {
    Ok(v.to_value())
}
pub fn from_value<T: for<'a> Deserialize<'a>>(v: Value) -> Result<T> {
    T::from_value(v)
}
impl Serialize for Value {
    fn to_value(&self) -> Value {
        self.clone()
    }
    fn write_json(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        self.write_json_into(out)
    }
}
impl<'a> Deserialize<'a> for Value {
    fn from_value(v: Value) -> Result<Self> {
        Ok(v)
    }
}
impl<T: Serialize + ?Sized> Serialize for &T {
    fn to_value(&self) -> Value {
        (**self).to_value()
    }
    fn write_json(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        (**self).write_json(out)
    }
}
impl Serialize for str {
    fn to_value(&self) -> Value {
        Value::String(self.into())
    }
}
impl Serialize for String {
    fn to_value(&self) -> Value {
        self.as_str().to_value()
    }
}
impl<'a> Deserialize<'a> for String {
    fn from_value(v: Value) -> Result<Self> {
        if let Value::String(s) = v {
            Ok(s)
        } else {
            Err(error("Expected string"))
        }
    }
}
impl Serialize for bool {
    fn to_value(&self) -> Value {
        Value::Bool(*self)
    }
}
impl<'a> Deserialize<'a> for bool {
    fn from_value(v: Value) -> Result<Self> {
        v.as_bool().ok_or_else(|| error("Expected boolean"))
    }
}
macro_rules! ints{($($t:ty),*)=>{$(impl Serialize for $t{fn to_value(&self)->Value{if *self as i128>=0{Value::Number(Number::Unsigned(*self as u64))}else{Value::Number(Number::Signed(*self as i64))}}}impl From<$t> for Value{fn from(v:$t)->Self{v.to_value()}}impl From<$t> for Number{fn from(v:$t)->Self{match v.to_value(){Value::Number(n)=>n,_=>unreachable!()}}}impl<'a> Deserialize<'a> for $t{fn from_value(v:Value)->Result<Self>{let n=match v{Value::Number(Number::Unsigned(n))=>n as i128,Value::Number(Number::Signed(n))=>n as i128,_=>return Err(error("Expected integer"))};Self::try_from(n).map_err(|_|error("Integer out of range"))}}impl PartialEq<$t> for Value{fn eq(&self,v:&$t)->bool{self.as_f64()==Some(*v as f64)}})*}}
ints!(u8, u16, u32, u64, usize, i8, i16, i32, i64, isize);
macro_rules! floats{($($t:ty),*)=>{$(impl Serialize for $t{fn to_value(&self)->Value{Number::from_f64(*self as f64).map(Value::Number).unwrap_or(Value::Null)}}impl From<$t> for Value{fn from(v:$t)->Self{v.to_value()}}impl<'a> Deserialize<'a> for $t{fn from_value(v:Value)->Result<Self>{v.as_f64().map(|n|n as $t).ok_or_else(||error("Expected number"))}}impl PartialEq<$t> for Value{fn eq(&self,v:&$t)->bool{self.as_f64()==Some(*v as f64)}})*}}
floats!(f32, f64);
impl PartialEq<bool> for Value {
    fn eq(&self, v: &bool) -> bool {
        self.as_bool() == Some(*v)
    }
}
impl PartialEq<str> for Value {
    fn eq(&self, v: &str) -> bool {
        self.as_str() == Some(v)
    }
}
impl PartialEq<&str> for Value {
    fn eq(&self, v: &&str) -> bool {
        self.as_str() == Some(*v)
    }
}
impl PartialEq<String> for Value {
    fn eq(&self, v: &String) -> bool {
        self.as_str() == Some(v)
    }
}
impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Self::Bool(v)
    }
}
impl From<String> for Value {
    fn from(v: String) -> Self {
        Self::String(v)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Self::String(v.into())
    }
}
impl<T: Serialize> Serialize for [T] {
    fn to_value(&self) -> Value {
        Value::Array(self.iter().map(Serialize::to_value).collect())
    }
}
impl<T: Serialize> Serialize for Vec<T> {
    fn to_value(&self) -> Value {
        self.as_slice().to_value()
    }
}
impl<T: Serialize, const N: usize> Serialize for [T; N] {
    fn to_value(&self) -> Value {
        self.as_slice().to_value()
    }
}
impl<'a, T: Deserialize<'a>> Deserialize<'a> for Vec<T> {
    fn from_value(v: Value) -> Result<Self> {
        if let Value::Array(v) = v {
            v.into_iter().map(T::from_value).collect()
        } else {
            Err(error("Expected array"))
        }
    }
}
impl<'a, T: Deserialize<'a>, const N: usize> Deserialize<'a> for [T; N] {
    fn from_value(v: Value) -> Result<Self> {
        Vec::<T>::from_value(v)?
            .try_into()
            .map_err(|_| error(format!("Expected array length {N}")))
    }
}
impl<T: Serialize> Serialize for Option<T> {
    fn to_value(&self) -> Value {
        self.as_ref().map_or(Value::Null, Serialize::to_value)
    }
}
impl<'a, T: Deserialize<'a>> Deserialize<'a> for Option<T> {
    fn from_value(v: Value) -> Result<Self> {
        if v.is_null() {
            Ok(None)
        } else {
            T::from_value(v).map(Some)
        }
    }
}
impl<T: Serialize + ?Sized> Serialize for Box<T> {
    fn to_value(&self) -> Value {
        (**self).to_value()
    }
    fn write_json(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        (**self).write_json(out)
    }
}
impl<'a, T: Deserialize<'a>> Deserialize<'a> for Box<T> {
    fn from_value(v: Value) -> Result<Self> {
        T::from_value(v).map(Box::new)
    }
}
impl<T: Serialize> Serialize for Map<String, T> {
    fn to_value(&self) -> Value {
        Value::Object(
            self.iter()
                .map(|(k, v)| (k.clone(), v.to_value()))
                .collect(),
        )
    }
}
impl<'a, T: Deserialize<'a>> Deserialize<'a> for Map<String, T> {
    fn from_value(v: Value) -> Result<Self> {
        if let Value::Object(v) = v {
            v.into_iter()
                .map(|(k, v)| T::from_value(v).map(|v| (k, v)))
                .collect()
        } else {
            Err(error("Expected object"))
        }
    }
}
impl<T: Serialize> From<Vec<T>> for Value {
    fn from(v: Vec<T>) -> Self {
        v.to_value()
    }
}
impl<A: Serialize, B: Serialize> Serialize for (A, B) {
    fn to_value(&self) -> Value {
        Value::Array(vec![self.0.to_value(), self.1.to_value()])
    }
}
pub fn to_string<T: Serialize + ?Sized>(v: &T) -> Result<String> {
    let mut out = String::new();
    v.write_json(&mut out)
        .map_err(|_| error("JSON encoding exceeded the output buffer"))?;
    Ok(out)
}
pub fn to_string_pretty<T: Serialize + ?Sized>(v: &T) -> Result<String> {
    to_string(v)
}
impl Value {
    /// Writes JSON without intermediate strings or key clones; the bytes match
    /// the previous `Display` implementation exactly.
    pub fn write_json_into(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        fn escaped(out: &mut dyn fmt::Write, text: &str) -> fmt::Result {
            out.write_str("\"")?;
            for c in text.chars() {
                match c {
                    '"' => out.write_str("\\\"")?,
                    '\\' => out.write_str("\\\\")?,
                    '\n' => out.write_str("\\n")?,
                    '\r' => out.write_str("\\r")?,
                    '\t' => out.write_str("\\t")?,
                    '\u{8}' => out.write_str("\\b")?,
                    '\u{c}' => out.write_str("\\f")?,
                    c if c < ' ' => write!(out, "\\u{:04x}", c as u32)?,
                    c => write!(out, "{c}")?,
                }
            }
            out.write_str("\"")
        }
        match self {
            Self::Null => out.write_str("null"),
            Self::Bool(v) => write!(out, "{v}"),
            Self::Number(v) => write!(out, "{v}"),
            Self::String(text) => escaped(out, text),
            Self::Array(values) => {
                out.write_str("[")?;
                for (index, value) in values.iter().enumerate() {
                    if index > 0 {
                        out.write_str(",")?;
                    }
                    value.write_json_into(out)?;
                }
                out.write_str("]")
            }
            Self::Object(values) => {
                out.write_str("{")?;
                for (index, (key, value)) in values.iter().enumerate() {
                    if index > 0 {
                        out.write_str(",")?;
                    }
                    escaped(out, key)?;
                    out.write_str(":")?;
                    value.write_json_into(out)?;
                }
                out.write_str("}")
            }
        }
    }
}
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write_json_into(f)
    }
}
pub fn from_str<T: for<'a> Deserialize<'a>>(s: &str) -> Result<T> {
    parse_json(s, false)
}
/// JSON decoding that rejects duplicate object keys, including escaped aliases.
pub fn from_str_strict<T: for<'a> Deserialize<'a>>(s: &str) -> Result<T> {
    parse_json(s, true)
}
// Factor out key allocation, insertion and the drop of any previous value.
// Browser geometry emits enough literal object fields for this to affect its delivery size.
#[cfg(feature = "compact-object-fields")]
#[doc(hidden)]
#[inline(never)]
pub fn insert_object_field(object: &mut Map<String, Value>, key: &str, value: Value) {
    object.insert(key.to_owned(), value);
}
#[cfg(feature = "compact-object-fields")]
#[doc(hidden)]
#[macro_export]
macro_rules! insert_literal_field {
    ($object:ident, $key:literal, $value:expr) => { $crate::insert_object_field(&mut $object, $key, $value) };
}
#[cfg(not(feature = "compact-object-fields"))]
#[doc(hidden)]
#[macro_export]
macro_rules! insert_literal_field {
    ($object:ident, $key:literal, $value:expr) => { $object.insert($key.into(), $value) };
}

#[macro_export]
macro_rules! json {
 (null) => {$crate::Value::Null};
 ([]) => {$crate::Value::Array(Vec::new())};
 ({$($fields:tt)*}) => {{ let mut object=$crate::Map::new();$crate::json!(@fields object; $($fields)*);$crate::Value::Object(object) }};
 ([$($items:tt)*]) => {{ let mut items=Vec::<$crate::Value>::new();$crate::json!(@items items; $($items)*);$crate::Value::Array(items) }};
 (@fields $o:ident; $k:literal : null $(, $($tail:tt)*)?) => {$crate::insert_literal_field!($o,$k,$crate::Value::Null); $($crate::json!(@fields $o; $($tail)*);)?};
 (@fields $o:ident;) => {};
 (@fields $o:ident; $k:literal : {$($v:tt)*} $(, $($tail:tt)*)?) => {$crate::insert_literal_field!($o,$k,$crate::json!({$($v)*})); $($crate::json!(@fields $o; $($tail)*);)?};
 (@fields $o:ident; $k:literal : [$($v:tt)*] $(, $($tail:tt)*)?) => {$crate::insert_literal_field!($o,$k,$crate::json!([$($v)*])); $($crate::json!(@fields $o; $($tail)*);)?};
 (@fields $o:ident; $k:literal : $v:expr $(, $($tail:tt)*)?) => {$crate::insert_literal_field!($o,$k,$crate::json!($v)); $($crate::json!(@fields $o; $($tail)*);)?};
 (@items $o:ident;) => {};
 (@items $o:ident; {$($v:tt)*} $(, $($tail:tt)*)?) => {$o.push($crate::json!({$($v)*})); $($crate::json!(@items $o; $($tail)*);)?};
 (@items $o:ident; [$($v:tt)*] $(, $($tail:tt)*)?) => {$o.push($crate::json!([$($v)*])); $($crate::json!(@items $o; $($tail)*);)?};
 (@items $o:ident; $v:expr $(, $($tail:tt)*)?) => {$o.push($crate::json!($v)); $($crate::json!(@items $o; $($tail)*);)?};
 ($v:expr) => {$crate::Serialize::to_value(&$v)};
}
impl ValueIndex for &&str {
    fn get(self, v: &Value) -> Option<&Value> {
        ValueIndex::get(*self, v)
    }
    fn get_mut(self, v: &mut Value) -> Option<&mut Value> {
        ValueIndex::get_mut(*self, v)
    }
    fn insert(self, v: &mut Value) -> &mut Value {
        ValueIndex::insert(*self, v)
    }
}
impl Serialize for () {
    fn to_value(&self) -> Value {
        Value::Null
    }
}
impl<'a> Deserialize<'a> for () {
    fn from_value(v: Value) -> Result<Self> {
        if v.is_null() {
            Ok(())
        } else {
            Err(error("Expected null"))
        }
    }
}

#[cfg(test)]
mod tests;
