//! Ordered numeric membership. Node retains identity handles and live Set iteration.
#![forbid(unsafe_code)]
use crate::js;
use serde_json::Value;
fn same(a: f64, b: f64) -> bool {
    a == b || (a.is_nan() && b.is_nan())
}
pub fn event_registry(registry: Vec<f64>, action: String, id: f64) -> Result<Value, String> {
    let mut members = Vec::new();
    for value in registry {
        let value = if value == 0.0 { 0.0 } else { value };
        if !members.iter().any(|v| same(*v, value)) {
            members.push(value);
        }
    }
    if action == "add" {
        if !members.iter().any(|v| same(*v, id)) {
            members.push(if id == 0.0 { 0.0 } else { id });
        }
    } else {
        members.retain(|v| !same(*v, id));
    }
    Ok(Value::Array(members.into_iter().map(js::number).collect()))
}
pub fn event_targets(registry: Vec<f64>, explicit_id: Option<f64>) -> Result<Value, String> {
    let targets = match explicit_id {
        Some(id) => vec![id],
        None => registry,
    };
    Ok(Value::Array(targets.into_iter().map(js::number).collect()))
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn membership_order() -> Result<(), String> {
        assert_eq!(
            event_registry(vec![2.0, 1.0, 2.0], "add".into(), 2.0)?,
            json!([2, 1])
        );
        assert_eq!(
            event_registry(vec![2.0, 1.0], "remove".into(), 2.0)?,
            json!([1])
        );
        assert_eq!(event_targets(vec![2.0, 1.0], Some(9.0))?, json!([9]));
        Ok(())
    }
    #[test]
    fn set_numeric_identity() -> Result<(), String> {
        assert_eq!(event_registry(vec![-0.0], "add".into(), 0.0)?, json!([0]));
        assert_eq!(
            event_registry(vec![f64::NAN], "remove".into(), f64::NAN)?,
            json!([])
        );
        Ok(())
    }
}
