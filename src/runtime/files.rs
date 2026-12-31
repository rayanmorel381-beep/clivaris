use core::{alloc::GlobalAlloc, fmt};
use omnifile::{
    api::ConvertError,
    desktop::json::document::{Decode, Value},
};
use primaris::{
    scratch::{map::Map, string::Utf8String, Owned},
    GateAllocError,
};

/// The full Omnifile diagnostic is retained using the caller's allocator only on failure.
pub enum JsonFailure<A: GlobalAlloc + Copy> {
    Conversion(Owned<ConvertError, A>),
    Allocation(GateAllocError),
}
impl<A: GlobalAlloc + Copy> JsonFailure<A> {
    pub fn from_codec(error: ConvertError, allocator: A) -> Self {
        match Owned::try_new(error, allocator) {
            Ok(error) => Self::Conversion(error),
            Err(error) => Self::Allocation(error),
        }
    }
}
impl<A: GlobalAlloc + Copy> From<GateAllocError> for JsonFailure<A> {
    fn from(error: GateAllocError) -> Self {
        Self::Allocation(error)
    }
}
impl<A: GlobalAlloc + Copy> From<JsonFailure<A>> for ConvertError {
    fn from(error: JsonFailure<A>) -> Self {
        match error {
            JsonFailure::Conversion(value) => (*value).clone(),
            JsonFailure::Allocation(error) => error.into(),
        }
    }
}
impl<A: GlobalAlloc + Copy> fmt::Display for JsonFailure<A> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Conversion(error) => fmt::Display::fmt(&**error, out),
            Self::Allocation(error) => write!(out, "JSON diagnostic allocation failed: {error:?}"),
        }
    }
}
impl<A: GlobalAlloc + Copy> fmt::Debug for JsonFailure<A> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, out)
    }
}
impl<A: GlobalAlloc + Copy> core::error::Error for JsonFailure<A> {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Conversion(error) => Some(&**error),
            Self::Allocation(_) => None,
        }
    }
}

pub fn json_object<A: GlobalAlloc + Copy>(
    value: Value<A>,
    allocator: A,
) -> Result<Map<Utf8String<A>, Value<A>, A>, JsonFailure<A>> {
    match value {
        Value::Object(fields) => Ok(fields),
        _ => Err(JsonFailure::from_codec(
            ConvertError::structure("Expected JSON object"),
            allocator,
        )),
    }
}

pub fn json_field<T: Decode<A>, A: GlobalAlloc + Copy>(
    fields: &mut Map<Utf8String<A>, Value<A>, A>,
    key: &str,
    allocator: A,
) -> Result<T, JsonFailure<A>> {
    let value = fields.remove(key).ok_or_else(|| {
        JsonFailure::from_codec(
            ConvertError::structure(format_args!("Missing JSON field: {key}")),
            allocator,
        )
    })?;
    T::decode(value, allocator).map_err(|error| JsonFailure::from_codec(error, allocator))
}

pub fn json_optional<T: Decode<A>, A: GlobalAlloc + Copy>(
    fields: &mut Map<Utf8String<A>, Value<A>, A>,
    key: &str,
    allocator: A,
) -> Result<Option<T>, JsonFailure<A>> {
    match fields.remove(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => T::decode(value, allocator)
            .map(Some)
            .map_err(|error| JsonFailure::from_codec(error, allocator)),
    }
}
