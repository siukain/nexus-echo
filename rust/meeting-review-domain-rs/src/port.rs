#![forbid(unsafe_code)]
pub fn partition_segment_indexes(lengths: Vec<f64>) -> Result<Vec<Vec<f64>>, String> {
    let mut blocks = Vec::new();
    let mut block = Vec::new();
    let mut size = 0.0;
    for (index, length) in lengths.into_iter().enumerate() {
        if size + length > 24000.0 && !block.is_empty() {
            blocks.push(block);
            block = Vec::new();
            size = 0.0;
        }
        block.push(index as f64);
        size += length;
    }
    blocks.push(block);
    Ok(blocks)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundary_and_oversized_segments() {
        assert_eq!(
            partition_segment_indexes(vec![12000.0, 12000.0, 1.0, 24001.0, 0.0]).ok(),
            Some(vec![vec![0.0, 1.0], vec![2.0], vec![3.0], vec![4.0]])
        );
        assert_eq!(partition_segment_indexes(vec![]).ok(), Some(vec![vec![]]));
    }
    #[test]
    fn ieee_arithmetic_matches_js() {
        assert_eq!(
            partition_segment_indexes(vec![f64::NAN, 24001.0]).ok(),
            Some(vec![vec![0.0, 1.0]])
        );
        assert_eq!(
            partition_segment_indexes(vec![f64::INFINITY, 0.0, 2.0]).ok(),
            Some(vec![vec![0.0], vec![1.0, 2.0]])
        );
    }
}
