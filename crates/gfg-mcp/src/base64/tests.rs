//! Tests of `base64::encode` against the published vectors and the alphabet's edges. They sit
//! beside the code because the encoder is private to the crate.

use super::encode;

#[test]
fn encodes_the_rfc_4648_vectors() {
    let vectors = [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ];
    for (plain, encoded) in vectors {
        assert_eq!(encode(plain.as_bytes()), encoded, "encoding {plain:?}");
    }
}

#[test]
fn uses_plus_and_slash_for_the_last_two_values() {
    // 0xfb 0xff is the sextets 62, 63, 60: the two characters that differ from the URL alphabet.
    assert_eq!(encode(&[0xfb, 0xff]), "+/8=");
    assert_eq!(encode(&[0xff, 0xff, 0xff]), "////");
    assert_eq!(encode(&[0x00, 0x00, 0x00]), "AAAA");
}

#[test]
fn encodes_every_byte_value() {
    let bytes: Vec<u8> = (0..=255).collect();
    let encoded = encode(&bytes);
    assert_eq!(
        encoded,
        "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8gISIjJCUmJygpKissLS4vMDEyMzQ1Njc4OTo7PD0+P0BB\
QkNERUZHSElKS0xNTk9QUVJTVFVWV1hZWltcXV5fYGFiY2RlZmdoaWprbG1ub3BxcnN0dXZ3eHl6e3x9fn+AgYKDhIWG\
h4iJiouMjY6PkJGSk5SVlpeYmZqbnJ2en6ChoqOkpaanqKmqq6ytrq+wsbKztLW2t7i5uru8vb6/wMHCw8TFxsfIycrL\
zM3Oz9DR0tPU1dbX2Nna29zd3t/g4eLj5OXm5+jp6uvs7e7v8PHy8/T19vf4+fr7/P3+/w=="
    );
}

#[test]
fn pads_to_a_multiple_of_four_characters() {
    for length in 0..32usize {
        let encoded = encode(&vec![0xa5; length]);
        assert_eq!(encoded.len(), length.div_ceil(3) * 4, "{length} bytes");
        let padding = encoded.bytes().filter(|byte| *byte == b'=').count();
        assert_eq!(padding, (3 - length % 3) % 3, "{length} bytes");
    }
}
