//! Checks tool arguments against a tool's hand-written JSON Schema (OQ-MCP-07 A, FR-MCP-11).
//!
//! Only the subset the tool table uses: `type` (object, string, integer, number, boolean, array),
//! `properties`, `required`, `additionalProperties: false`, `enum`, `items`, `minimum`, `maximum`,
//! `minLength`, `maxLength`, `maxItems`. A failure names the field (`section`, `paths[2]`).

use serde_json::Value;

use crate::adapter::ToolError;

/// Checks `value` against `schema`; the first failure as `invalid_input` + field.
pub fn check(schema: &Value, value: &Value) -> Result<(), ToolError> {
    walk(schema, value, "")
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_owned()
    } else {
        format!("{path}.{key}")
    }
}

fn field(path: &str) -> String {
    if path.is_empty() {
        "arguments".into()
    } else {
        path.to_owned()
    }
}

fn type_ok(ty: &str, v: &Value) -> bool {
    match ty {
        "object" => v.is_object(),
        "string" => v.is_string(),
        "integer" => v.is_i64() || v.is_u64(),
        "number" => v.is_number(),
        "boolean" => v.is_boolean(),
        "array" => v.is_array(),
        "null" => v.is_null(),
        _ => true,
    }
}

fn walk(schema: &Value, v: &Value, path: &str) -> Result<(), ToolError> {
    let bad = |msg: String| Err(ToolError::invalid(field(path), msg));
    match &schema["type"] {
        Value::String(ty) if !type_ok(ty, v) => return bad(format!("must be {ty}")),
        Value::Array(tys)
            if !tys
                .iter()
                .any(|t| t.as_str().is_some_and(|t| type_ok(t, v))) =>
        {
            return bad(format!("must be one of {}", Value::Array(tys.clone())));
        }
        _ => {}
    }
    if let Some(options) = schema["enum"].as_array()
        && !options.contains(v)
    {
        return bad(format!("must be one of {}", Value::Array(options.clone())));
    }
    if let Some(n) = v.as_f64() {
        if schema["minimum"].as_f64().is_some_and(|m| n < m) {
            return bad(format!("must be at least {}", schema["minimum"]));
        }
        if schema["maximum"].as_f64().is_some_and(|m| n > m) {
            return bad(format!("must be at most {}", schema["maximum"]));
        }
    }
    if let Some(s) = v.as_str() {
        let len = s.chars().count() as u64;
        if schema["minLength"].as_u64().is_some_and(|m| len < m) {
            return bad("is too short".into());
        }
        if schema["maxLength"].as_u64().is_some_and(|m| len > m) {
            return bad("is too long".into());
        }
    }
    if let Some(items) = v.as_array() {
        if schema["maxItems"]
            .as_u64()
            .is_some_and(|m| items.len() as u64 > m)
        {
            return bad("has too many items".into());
        }
        if schema["items"].is_object() {
            for (i, item) in items.iter().enumerate() {
                walk(&schema["items"], item, &format!("{}[{i}]", field(path)))?;
            }
        }
    }
    if let Some(map) = v.as_object() {
        let props = schema["properties"].as_object();
        for req in schema["required"].as_array().into_iter().flatten() {
            if let Some(k) = req.as_str()
                && !map.contains_key(k)
            {
                return Err(ToolError::invalid(join(path, k), "is required"));
            }
        }
        for (k, item) in map {
            match props.and_then(|p| p.get(k)) {
                Some(sub) => walk(sub, item, &join(path, k))?,
                None if schema["additionalProperties"] == Value::Bool(false) => {
                    return Err(ToolError::invalid(join(path, k), "is not a known field"));
                }
                None => {}
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema() -> Value {
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["section"],
            "properties": {
                "section": {"type": "string", "enum": ["maps", "tokens", "items"]},
                "max_px": {"type": "integer", "minimum": 256, "maximum": 2048},
                "paths": {"type": "array", "maxItems": 3, "items": {"type": "string", "minLength": 1}},
                "rect": {"type": "object", "properties": {"x": {"type": "number"}}}
            }
        })
    }

    fn field_of(v: Value) -> Option<String> {
        check(&schema(), &v).err().map(|e| {
            assert_eq!(e.code, "invalid_input");
            e.field.unwrap()
        })
    }

    #[test]
    fn fr_mcp_11_schema_failures_name_the_field() {
        assert_eq!(field_of(json!({"section": "maps"})), None);
        assert_eq!(field_of(json!({})).as_deref(), Some("section"));
        assert_eq!(
            field_of(json!({"section": "dungeons"})).as_deref(),
            Some("section")
        );
        assert_eq!(
            field_of(json!({"section": "maps", "x": 1})).as_deref(),
            Some("x")
        );
        assert_eq!(
            field_of(json!({"section": "maps", "max_px": 100})).as_deref(),
            Some("max_px")
        );
        assert_eq!(
            field_of(json!({"section": "maps", "max_px": 512.5})).as_deref(),
            Some("max_px")
        );
        assert_eq!(
            field_of(json!({"section": "maps", "paths": ["a", ""]})).as_deref(),
            Some("paths[1]")
        );
        assert_eq!(
            field_of(json!({"section": "maps", "rect": {"x": "1"}})).as_deref(),
            Some("rect.x")
        );
        assert_eq!(field_of(json!([])).as_deref(), Some("arguments"));
    }
}
