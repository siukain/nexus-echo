#[test]
fn approved_size_cap() {
    let lines = include_str!("../src/port.rs")
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with("//"))
        .count();
    assert!(
        lines <= 150,
        "Only this agenda unit has an approved absolute cap of 150 lines, got {lines}"
    );
}
