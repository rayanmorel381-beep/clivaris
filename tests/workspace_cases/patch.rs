use crate::patch::{diff, DiffStyle};

#[test]
fn detects_additions_and_removals() {
    let before = "a\nb\nc\n";
    let after = "a\nB\nc\nd\n";
    let d = diff(before, after);
    let adds = d
        .iter()
        .flat_map(|h| h.lines.iter())
        .filter(|l| l.style() == DiffStyle::Add)
        .count();
    let rems = d
        .iter()
        .flat_map(|h| h.lines.iter())
        .filter(|l| l.style() == DiffStyle::Remove)
        .count();
    assert_eq!(adds, 2);
    assert_eq!(rems, 1);
}

#[test]
fn identical_files_produce_no_hunks() {
    assert!(diff("same\n", "same\n").is_empty());
}

#[test]
fn line_numbers_are_tracked() {
    let d = diff(
        "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n",
        "1\n2\n3\n4\n5\nX\n7\n8\n9\n10\n",
    );
    assert_eq!(d.len(), 1);
    let changed: Vec<_> = d[0]
        .lines
        .iter()
        .filter(|l| l.style() != DiffStyle::Context)
        .collect();
    assert_eq!(changed.len(), 2);
    assert_eq!(changed[0].old_no, Some(6));
    assert_eq!(changed[1].new_no, Some(6));
}
