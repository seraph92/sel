use sel::text::*;
#[test]
fn wide() {
    set_ambiguous_wide(true);
    assert_eq!(display_width("…"), 2);
    assert_eq!(ellipsis(), "...")
}
