//! The optional shadow record immediately precedes the field or button tag.
pub fn shadow<'a>(bytes: &'a [u8], at: &mut usize) -> Option<(bool, &'a str)> {
    let tag = bytes[*at];
    if !matches!(tag, 0x80 | 0x81) {
        return None;
    }
    let len = u32::from_le_bytes(bytes[*at + 1..*at + 5].try_into().unwrap()) as usize;
    *at += 5;
    let wire = std::str::from_utf8(&bytes[*at..*at + len]).unwrap();
    *at += len;
    Some((tag == 0x81, wire))
}

pub fn skip_hints(bytes: &[u8], at: &mut usize) {
    shadow(bytes, at);
    *at += 1 + match bytes[*at] {
        0 => 0,
        1 | 2 => 8,
        3 | 7 => 24,
        4 | 5 => 16,
        6 => 32,
        tag => panic!("unexpected field hints tag {tag}"),
    };
}
