//! Writes a picture as a PNG file, uncompressed, which keeps this short and needs no dependency.

/// `pixels` are 0xRRGGBB, row by row from the top.
pub fn encode(width: usize, pixels: &[u32]) -> Vec<u8> {
    let mut rows = vec![];
    for row in pixels.chunks_exact(width.max(1)) {
        rows.push(0);
        for pixel in row {
            rows.extend(pixel.to_be_bytes().iter().skip(1));
        }
    }
    let number = |n: usize| u32::try_from(n).unwrap_or(0).to_be_bytes();
    let mut head = vec![];
    head.extend(number(width));
    head.extend(number(pixels.len() / width.max(1)));
    head.extend([8, 2, 0, 0, 0]);

    let mut data = vec![0x78, 0x01];
    let mut blocks = rows.chunks(0xFFFF).peekable();
    while let Some(block) = blocks.next() {
        let size = u16::try_from(block.len()).unwrap_or(0);
        data.push(u8::from(blocks.peek().is_none()));
        data.extend(size.to_le_bytes());
        data.extend((!size).to_le_bytes());
        data.extend(block);
    }
    data.extend(adler(&rows).to_be_bytes());

    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, body) in [(b"IHDR", head), (b"IDAT", data), (b"IEND", vec![])] {
        file.extend(number(body.len()));
        let mut part = kind.to_vec();
        part.extend(body);
        let check = crc(&part);
        file.extend(part);
        file.extend(check.to_be_bytes());
    }
    file
}

fn adler(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1, 0);
    for byte in bytes {
        a = (a + u32::from(*byte)) % 65521;
        b = (b + a) % 65521;
    }
    b << 16 | a
}

fn crc(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = crc >> 1 ^ if crc & 1 == 1 { 0xEDB8_8320 } else { 0 };
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_match_known_values() {
        assert_eq!(crc(b"IEND"), 0xAE42_6082);
        assert_eq!(adler(b"Wikipedia"), 0x11E6_0398);
    }
}
