#![forbid(unsafe_code)]
fn named(value: &[u16], name: &str) -> bool {
    value.iter().copied().eq(name.encode_utf16())
}
pub fn review_is_stale(
    agenda: f64,
    transcript: f64,
    prior_agenda: f64,
    prior_transcript: f64,
) -> Result<bool, String> {
    Ok(prior_agenda != agenda || prior_transcript != transcript)
}
pub fn cached_review_index(
    fingerprints: Vec<Vec<u16>>,
    statuses: Vec<Vec<u16>>,
    fingerprint: Vec<u16>,
) -> Result<f64, String> {
    Ok(fingerprints
        .iter()
        .enumerate()
        .find(|(i, value)| {
            **value == fingerprint
                && statuses.get(*i).is_some_and(|s| {
                    ["queued", "running", "completed"]
                        .iter()
                        .any(|name| named(s, name))
                })
        })
        .map_or(-1.0, |(i, _)| i as f64))
}
pub fn spoken_review_index(statuses: Vec<Vec<u16>>, stale: Vec<bool>) -> Result<f64, String> {
    // Missing array slots are undefined in JavaScript; !undefined is true.
    Ok(statuses
        .iter()
        .enumerate()
        .rev()
        .find(|(i, s)| named(s, "completed") && !stale.get(*i).copied().unwrap_or(false))
        .map_or(-1.0, |(i, _)| i as f64))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }
    #[test]
    fn stale_numbers() {
        assert_eq!(review_is_stale(1.0, 2.0, 1.0, 2.0).ok(), Some(false));
        assert_eq!(
            review_is_stale(f64::NAN, 2.0, f64::NAN, 2.0).ok(),
            Some(true)
        );
        assert_eq!(
            review_is_stale(-0.0, f64::INFINITY, 0.0, f64::INFINITY).ok(),
            Some(false)
        );
    }
    #[test]
    fn cache_order() {
        assert_eq!(
            cached_review_index(
                vec![u("x"), u("x")],
                vec![u("failed"), u("completed")],
                u("x")
            )
            .ok(),
            Some(1.0)
        );
        assert_eq!(
            cached_review_index(vec![u("x")], vec![], u("x")).ok(),
            Some(-1.0)
        );
    }
    #[test]
    fn spoken_order() {
        assert_eq!(
            spoken_review_index(vec![u("completed"), u("completed")], vec![false, true]).ok(),
            Some(0.0)
        );
        assert_eq!(
            spoken_review_index(vec![u("completed")], vec![]).ok(),
            Some(0.0)
        );
    }
}
