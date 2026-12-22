//! Characters that are in a text and are not seen in it (T11).

/// What draws nothing, or moves what is drawn. Code points by number, sorted, each range with both
/// ends; from the Unicode Character Database 15.0: DerivedGeneralCategory.txt (Cc, Cf, Zl, Zp) and
/// DerivedCoreProperties.txt (Default_Ignorable_Code_Point, which has the variation selectors, the
/// tags and the Hangul fillers); and four that are drawn as a blank though they are letters, marks
/// or symbols: U+2800, U+16FE4, U+1D159, U+1DA9B.
const HIDDEN: &[(u32, u32)] = &[
    (0x00, 0x1f),
    (0x7f, 0x9f),
    (0xad, 0xad),
    (0x34f, 0x34f),
    (0x600, 0x605),
    (0x61c, 0x61c),
    (0x6dd, 0x6dd),
    (0x70f, 0x70f),
    (0x890, 0x891),
    (0x8e2, 0x8e2),
    (0x115f, 0x1160),
    (0x17b4, 0x17b5),
    (0x180b, 0x180f),
    (0x200b, 0x200f),
    (0x2028, 0x202e),
    (0x2060, 0x206f),
    (0x2800, 0x2800),
    (0x3164, 0x3164),
    (0xfe00, 0xfe0f),
    (0xfeff, 0xfeff),
    (0xffa0, 0xffa0),
    (0xfff0, 0xfffb),
    (0x110bd, 0x110bd),
    (0x110cd, 0x110cd),
    (0x13430, 0x1343f),
    (0x16fe4, 0x16fe4),
    (0x1bca0, 0x1bca3),
    (0x1d159, 0x1d159),
    (0x1d173, 0x1d17a),
    (0x1da9b, 0x1da9b),
    (0xe0000, 0xe0fff),
];

pub fn hidden(c: char) -> bool {
    within(c, HIDDEN)
}

/// One that is hidden, and makes one emoji or one word of what stands around it.
pub fn joins(before: char, c: char) -> bool {
    match c {
        '\u{200c}' | '\u{200d}' => word(before) || emoji(before) || before == '\u{fe0f}',
        '\u{fe0e}' | '\u{fe0f}' => emoji(before) || "0123456789#*".contains(before),
        _ => false,
    }
}

/// Letters of the scripts in which a joiner, or its opposite, changes the word.
fn word(c: char) -> bool {
    within(
        c,
        &[(0x600, 0x8ff), (0x900, 0xdff), (0x1000, 0x109f), (0x1800, 0x18af), (0xfb50, 0xfefc)],
    )
}
fn emoji(c: char) -> bool {
    within(c, &[(0xa9, 0xa9), (0xae, 0xae), (0x203c, 0x3299), (0x1f000, 0x1faff)])
}

fn within(c: char, ranges: &[(u32, u32)]) -> bool {
    let c = c as u32;
    let after = ranges.partition_point(|(_, last)| *last < c);
    ranges.get(after).is_some_and(|(first, _)| *first <= c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_can_be_searched() {
        assert!(HIDDEN.windows(2).all(|w| w[0].0 <= w[0].1 && w[0].1 < w[1].0), "sorted");
    }
}
