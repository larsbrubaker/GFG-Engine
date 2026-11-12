//! Base64 encoding (the standard alphabet, padded with `=`): the form an image block's bytes take
//! inside a JSON reply. `tool` is its only caller; it is written here because the crate takes no
//! dependency beyond `serde_json`.

#[cfg(test)]
mod tests;

/// The standard alphabet: a 6-bit value indexes its character.
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `bytes` as base64 text: four characters for every three bytes, the last group padded with `=`.
pub(crate) fn encode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        // The group's bytes side by side in the top 24 bits' worth of a word, missing ones zero.
        let word = group.iter().enumerate().fold(0u32, |word, (index, byte)| {
            word | u32::from(*byte) << (16 - 8 * index)
        });
        // One byte fills two characters, two fill three, three fill all four.
        let characters = group.len() + 1;
        for position in 0..4 {
            if position < characters {
                let sextet = (word >> (18 - 6 * position)) & 0x3f;
                text.push(char::from(ALPHABET[sextet as usize]));
            } else {
                text.push('=');
            }
        }
    }
    text
}
