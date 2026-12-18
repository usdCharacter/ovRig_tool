//! The viewport's picture as a PNG, for the assistant to look at.

use ovrig_render::raster::Image;

/// `image` scaled down by a whole number until it is at most `most` pixels
/// wide, each pixel the mean of those it covers.
pub fn shrink(image: &Image, most: u32) -> Image {
    let by = image.width.div_ceil(most.max(1)).max(1);
    if by == 1 {
        return image.clone();
    }
    let mut out = Image::new(image.width / by, image.height / by);
    for y in 0..out.height {
        for x in 0..out.width {
            let mut sum = [0u32; 3];
            for sy in 0..by {
                for sx in 0..by {
                    let at = (y * by + sy) * image.width + x * by + sx;
                    let pixel = image.pixels[at as usize];
                    for (c, shift) in sum.iter_mut().zip([16, 8, 0]) {
                        *c += (pixel >> shift) & 255;
                    }
                }
            }
            let [r, g, b] = sum.map(|c| c / (by * by));
            out.pixels[(y * out.width + x) as usize] = (r << 16) | (g << 8) | b;
        }
    }
    out
}

/// `image` as a PNG file's bytes: 8 bits of red, green and blue.
pub fn encode(image: &Image) -> Vec<u8> {
    // Each row as its difference from the one above, which packs well.
    let row = image.width as usize * 3;
    let mut raw = Vec::with_capacity((row + 1) * image.height as usize);
    let mut above = vec![0u8; row];
    for line in image.pixels.chunks_exact(image.width.max(1) as usize) {
        let now: Vec<u8> = line
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
            .collect();
        raw.push(2);
        raw.extend(now.iter().zip(&above).map(|(a, b)| a.wrapping_sub(*b)));
        above = now;
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut head = Vec::new();
    head.extend(image.width.to_be_bytes());
    head.extend(image.height.to_be_bytes());
    head.extend([8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &head);
    let mut data = vec![0x78, 0x01];
    data.extend(deflate(&raw));
    data.extend(adler(&raw).to_be_bytes());
    chunk(&mut out, b"IDAT", &data);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// Bytes as base64.
pub fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let at = |i: usize| u32::from(three.get(i).copied().unwrap_or(0));
        let bits = (at(0) << 16) | (at(1) << 8) | at(2);
        for i in 0..4 {
            if i <= three.len() {
                out.push(DIGITS[((bits >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(kind);
    out.extend(data);
    let mut crc = !0u32;
    for byte in &out[start..] {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    out.extend((!crc).to_be_bytes());
}

fn adler(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for byte in data {
        a = (a + u32::from(*byte)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

/// Bits, the lowest first, as deflate packs them.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    held: u64,
    count: u32,
}

impl Bits {
    fn push(&mut self, value: u32, count: u32) {
        self.held |= u64::from(value) << self.count;
        self.count += count;
        while self.count >= 8 {
            self.out.push(self.held as u8);
            self.held >>= 8;
            self.count -= 8;
        }
    }

    /// A Huffman code, which goes highest bit first.
    fn code(&mut self, code: u32, count: u32) {
        self.push(code.reverse_bits() >> (32 - count), count);
    }

    /// A literal or length symbol, in deflate's fixed code.
    fn symbol(&mut self, symbol: u32) {
        match symbol {
            0..=143 => self.code(0x30 + symbol, 8),
            144..=255 => self.code(0x190 + symbol - 144, 9),
            256..=279 => self.code(symbol - 256, 7),
            _ => self.code(0xc0 + symbol - 280, 8),
        }
    }
}

/// A run's length or distance as its code, its extra bits and how many.
/// `step` is how many codes share a count of extra bits.
fn bucket(value: u32, step: u32) -> (u32, u32, u32) {
    if value < 2 * step {
        return (value, 0, 0);
    }
    let extra = value.ilog2() - step.ilog2();
    let code = step * extra + (value >> extra);
    (code, value & ((1 << extra) - 1), extra)
}

/// One deflate block in the fixed codes, its repeats found by a table of
/// where each three bytes were last seen.
fn deflate(data: &[u8]) -> Vec<u8> {
    const WINDOW: usize = 32768;
    const LONGEST: usize = 258;
    let mut bits = Bits::default();
    bits.push(0b011, 3);
    let mut seen = vec![usize::MAX; 1 << 15];
    let mut at = 0;
    while at < data.len() {
        let mut run = 0;
        let mut from = 0;
        if let [a, b, c, ..] = data[at..] {
            let three = u32::from_le_bytes([a, b, c, 0]);
            let slot = (three.wrapping_mul(0x9e37_79b1) >> 17) as usize;
            let last = std::mem::replace(&mut seen[slot], at);
            if last != usize::MAX && at - last <= WINDOW {
                from = last;
                run = data[at..]
                    .iter()
                    .take(LONGEST)
                    .zip(&data[last..])
                    .take_while(|(a, b)| a == b)
                    .count();
            }
        }
        if run < 3 {
            bits.symbol(u32::from(data[at]));
            at += 1;
            continue;
        }
        // The longest run has a code to itself.
        let (code, extra, count) = if run == LONGEST {
            (28, 0, 0)
        } else {
            bucket(run as u32 - 3, 4)
        };
        bits.symbol(257 + code);
        bits.push(extra, count);
        let (code, extra, count) = bucket((at - from) as u32 - 1, 2);
        bits.code(code, 5);
        bits.push(extra, count);
        at += run;
    }
    bits.symbol(256);
    bits.push(0, 7);
    bits.out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads back a block in the fixed codes, as RFC 1951 gives them.
    fn inflate(data: &[u8]) -> Vec<u8> {
        const LENGTHS: [usize; 29] = [
            3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99,
            115, 131, 163, 195, 227, 258,
        ];
        let mut at = 0usize;
        let mut bit = || {
            let value = (data[at / 8] >> (at % 8)) & 1;
            at += 1;
            u32::from(value)
        };
        assert_eq!((bit(), bit(), bit()), (1, 1, 0));
        let mut out: Vec<u8> = Vec::new();
        loop {
            let mut code = (0..7).fold(0, |c, _| (c << 1) | bit());
            let symbol = if code < 24 {
                256 + code
            } else {
                code = (code << 1) | bit();
                match code {
                    0x30..=0xbf => code - 0x30,
                    0xc0..=0xc7 => 280 + code - 0xc0,
                    _ => 144 + ((code << 1) | bit()) - 0x190,
                }
            };
            if symbol < 256 {
                out.push(symbol as u8);
                continue;
            }
            if symbol == 256 {
                return out;
            }
            let code = symbol as usize - 257;
            let extra = if (8..28).contains(&code) {
                code / 4 - 1
            } else {
                0
            };
            let length = LENGTHS[code] + (0..extra).map(|i| (bit() as usize) << i).sum::<usize>();
            let code = (0..5).fold(0, |c, _| (c << 1) | bit()) as usize;
            let distance = if code < 4 {
                code + 1
            } else {
                let extra = code / 2 - 1;
                let base = ((2 + (code & 1)) << extra) + 1;
                base + (0..extra).map(|i| (bit() as usize) << i).sum::<usize>()
            };
            for _ in 0..length {
                out.push(out[out.len() - distance]);
            }
        }
    }

    #[test]
    fn deflate_reads_back() {
        let mut noise = 1u32;
        let mut data: Vec<u8> = (0..50_000)
            .map(|i| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                if i % 700 < 400 {
                    (i / 700) as u8
                } else {
                    (noise >> 24) as u8
                }
            })
            .collect();
        data.extend_from_within(10_000..45_000);
        for n in 3..300 {
            data.extend(vec![n as u8; n]);
        }
        let packed = deflate(&data);
        assert!(packed.len() < data.len());
        assert!(inflate(&packed) == data);
        assert_eq!(inflate(&deflate(&[])), Vec::<u8>::new());
    }

    #[test]
    fn a_picture_is_shrunk_by_its_mean() {
        let mut image = Image::new(4, 2);
        image.pixels = vec![0x100000, 0x300000, 8, 8, 0x100000, 0x300000, 8, 8];
        let small = shrink(&image, 2);
        assert_eq!((small.width, small.height), (2, 1));
        assert_eq!(small.pixels, vec![0x200000, 8]);
    }

    #[test]
    fn base64_pads() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
    }
}
