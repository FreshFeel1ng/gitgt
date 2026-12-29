//! Byte budgets on UTF-8 text, including on Rust 1.90.
pub(crate) fn prefix(text: &str, bytes: usize) -> &str {
    let mut end = bytes.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

pub(crate) fn suffix(text: &str, bytes: usize) -> &str {
    let mut start = text.len().saturating_sub(bytes);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

#[test]
fn slices_use_the_largest_complete_characters_that_fit() {
    for text in ["", "simple", "中文 🌏café", "💡a短"] {
        for bytes in 0..=text.len() + 2 {
            let head = prefix(text, bytes);
            let tail = suffix(text, bytes);
            assert!(text.starts_with(head) && head.len() <= bytes);
            assert!(text.ends_with(tail) && tail.len() <= bytes);
            for index in (0..=text.len()).filter(|i| text.is_char_boundary(*i)) {
                assert!(index > bytes || index <= head.len());
                let size = text.len() - index;
                assert!(size > bytes || size <= tail.len());
            }
        }
    }
}
