use core::alloc::GlobalAlloc;
use omnifile::desktop::json::document;
use primaris::scratch::{map::Map, string::Utf8String};
/// Extract the tool call the model emitted, if any.
/// Tolerates ```json fences and surrounding prose.
pub fn parse_call<A: GlobalAlloc + Copy>(
    reply: &str,
    allocator: A,
) -> Option<(Utf8String<A>, document::Value<A>)> {
    let trimmed = reply.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(v) = try_json(trimmed, allocator) {
        return normalize(v, allocator);
    }
    let start = trimmed.find('{')?;
    // brace-balanced scan for the first complete object
    let bytes = trimmed.as_bytes();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut escaped = false;
    for i in start..bytes.len() {
        let c = bytes[i];
        if in_str {
            if escaped {
                escaped = false;
            } else if c == b'\\' {
                escaped = true;
            } else if c == b'"' {
                in_str = false;
            }
            continue;
        }
        match c {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    if let Some(v) = try_json(&trimmed[start..=i], allocator) {
                        return normalize(v, allocator);
                    }
                    return None;
                }
            }
            _ => {}
        }
    }
    None
}

fn try_json<A: GlobalAlloc + Copy>(s: &str, allocator: A) -> Option<document::Value<A>> {
    let s = s.trim();
    let s = s
        .strip_prefix("```json")
        .or_else(|| s.strip_prefix("```"))
        .unwrap_or(s);
    let s = s.strip_suffix("```").unwrap_or(s).trim();
    document::from_str(s, allocator).ok()
}

fn normalize<A: GlobalAlloc + Copy>(
    v: document::Value<A>,
    allocator: A,
) -> Option<(Utf8String<A>, document::Value<A>)> {
    let obj = v.as_object()?;
    let name = obj
        .get("tool")
        .or_else(|| obj.get("name"))
        .or_else(|| obj.get("function"))
        .and_then(|v| match v {
            document::Value::String(s) => Some(s.as_str()),
            document::Value::Object(m) => m.get("name").and_then(|n| n.as_str()),
            _ => None,
        })?;
    let name = Utf8String::try_from_str(name, allocator).ok()?;
    if name.is_empty() {
        return None;
    }
    let args = obj
        .get("args")
        .or_else(|| obj.get("arguments"))
        .or_else(|| obj.get("parameters"))
        .or_else(|| obj.get("function").and_then(|f| f.get("arguments")))
        .map(|value| value.try_clone(allocator))
        .transpose()
        .ok()?
        .unwrap_or_else(|| document::Value::Object(Map::new(0, allocator)));
    let args = if let Some(s) = args.as_str() {
        document::from_str(s, allocator)
            .unwrap_or_else(|_| document::Value::Object(Map::new(0, allocator)))
    } else if args
        .get("arguments")
        .map(|a| a.is_string())
        .unwrap_or(false)
    {
        let inner = args
            .get("arguments")
            .and_then(document::Value::as_str)
            .unwrap_or("{}");
        document::from_str(inner, allocator)
            .unwrap_or_else(|_| document::Value::Object(Map::new(0, allocator)))
    } else {
        args
    };
    Some((name, args))
}
