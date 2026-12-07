//! Translate protected memory settings to systemd MemoryMin= byte counts.
use bottlerocket_modeled_types::ProtectedMemoryValue;
use handlebars::{Context, Handlebars, Helper, Output, RenderContext, RenderError};
use serde_json::Value;

fn bytes(value: &Value) -> Result<u64, RenderError> {
    match value {
        Value::Null => Ok(0),
        Value::String(quantity) => ProtectedMemoryValue::try_from(quantity.as_str())
            .map(|value| value.as_bytes())
            .map_err(|error| RenderError::new(error.to_string())),
        _ => Err(RenderError::new(
            "protected memory settings must be quantity strings",
        )),
    }
}

/// Render the sum of the given settings in bytes; unset settings count as zero.
pub fn protected_memory(
    helper: &Helper<'_, '_>,
    _: &Handlebars,
    _: &Context,
    _: &mut RenderContext<'_, '_>,
    out: &mut dyn Output,
) -> Result<(), RenderError> {
    if helper.params().is_empty() {
        return Err(RenderError::new(
            "protected_memory needs at least one setting",
        ));
    }
    let mut total = 0u64;
    for param in helper.params() {
        total = total.saturating_add(bytes(param.value())?);
    }
    out.write(&total.min(ProtectedMemoryValue::MAX_BYTES).to_string())?;
    Ok(())
}
