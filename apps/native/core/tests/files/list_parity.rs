//! Checks the words about a file against recorded results (`fixtures/list.json`) for the same
//! sizes.

use northroom_core::list::format_size;
use serde_json::Value;

#[test]
fn writes_sizes_as_recorded() {
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/list.json")).expect("fixture");

    for pair in fixture["sizes"].as_array().expect("sizes") {
        let bytes = pair[0].as_f64().expect("bytes") as u64;
        assert_eq!(
            format_size(Some(bytes)),
            pair[1].as_str().expect("text"),
            "{bytes} bytes"
        );
    }
    assert_eq!(format_size(None), "--");
}
