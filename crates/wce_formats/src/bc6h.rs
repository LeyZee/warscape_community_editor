//! CPU decoding of BC6H (half-float) DDS files, by Direct3D 11's description of the format: Warhammer III keeps its campaign maps' heights
//! in one (`full_height_map.dds`). The renderer uploads such files as they are; this is for code that reads the values, which are not
//! limited to 0..1.

use rayon::prelude::*;

/// Where the bits of a block's header go, in the order they are read: (endpoint, channel, first bit, count). A negative count reads the
/// bits from the highest down.
type Bits = &'static [(u8, u8, u8, i8)];

const R: u8 = 0;
const G: u8 = 1;
const B: u8 = 2;

struct Mode {
    /// The mode's number: its low 2 bits alone when they are 0 or 1, else 5 bits.
    id: u8,

    two_regions: bool,

    /// The other endpoints are differences from the first.
    transformed: bool,

    /// The bits of the first endpoint, and of the others for each channel.
    precision: u8,
    delta: [u8; 3],
    bits: Bits,
}

const fn mode(id: u8, two_regions: bool, transformed: bool, precision: u8, delta: [u8; 3], bits: Bits) -> Mode {
    Mode { id, two_regions, transformed, precision, delta, bits }
}

#[rustfmt::skip]
const MODES: [Mode; 14] = [
    mode(0b00, true, true, 10, [5, 5, 5], &[
        (2, G, 4, 1), (2, B, 4, 1), (3, B, 4, 1), (0, R, 0, 10), (0, G, 0, 10), (0, B, 0, 10), (1, R, 0, 5), (3, G, 4, 1), (2, G, 0, 4),
        (1, G, 0, 5), (3, B, 0, 1), (3, G, 0, 4), (1, B, 0, 5), (3, B, 1, 1), (2, B, 0, 4), (2, R, 0, 5), (3, B, 2, 1), (3, R, 0, 5),
        (3, B, 3, 1),
    ]),
    mode(0b01, true, true, 7, [6, 6, 6], &[
        (2, G, 5, 1), (3, G, 4, 2), (0, R, 0, 7), (3, B, 0, 2), (2, B, 4, 1), (0, G, 0, 7), (2, B, 5, 1), (3, B, 2, 1), (2, G, 4, 1),
        (0, B, 0, 7), (3, B, 3, 1), (3, B, 5, 1), (3, B, 4, 1), (1, R, 0, 6), (2, G, 0, 4), (1, G, 0, 6), (3, G, 0, 4), (1, B, 0, 6),
        (2, B, 0, 4), (2, R, 0, 6), (3, R, 0, 6),
    ]),
    mode(0b00010, true, true, 11, [5, 4, 4], &[
        (0, R, 0, 10), (0, G, 0, 10), (0, B, 0, 10), (1, R, 0, 5), (0, R, 10, 1), (2, G, 0, 4), (1, G, 0, 4), (0, G, 10, 1), (3, B, 0, 1),
        (3, G, 0, 4), (1, B, 0, 4), (0, B, 10, 1), (3, B, 1, 1), (2, B, 0, 4), (2, R, 0, 5), (3, B, 2, 1), (3, R, 0, 5), (3, B, 3, 1),
    ]),
    mode(0b00110, true, true, 11, [4, 5, 4], &[
        (0, R, 0, 10), (0, G, 0, 10), (0, B, 0, 10), (1, R, 0, 4), (0, R, 10, 1), (3, G, 4, 1), (2, G, 0, 4), (1, G, 0, 5), (0, G, 10, 1),
        (3, G, 0, 4), (1, B, 0, 4), (0, B, 10, 1), (3, B, 1, 1), (2, B, 0, 4), (2, R, 0, 4), (3, B, 0, 1), (3, B, 2, 1), (3, R, 0, 4),
        (2, G, 4, 1), (3, B, 3, 1),
    ]),
    mode(0b01010, true, true, 11, [4, 4, 5], &[
        (0, R, 0, 10), (0, G, 0, 10), (0, B, 0, 10), (1, R, 0, 4), (0, R, 10, 1), (2, B, 4, 1), (2, G, 0, 4), (1, G, 0, 4), (0, G, 10, 1),
        (3, B, 0, 1), (3, G, 0, 4), (1, B, 0, 5), (0, B, 10, 1), (2, B, 0, 4), (2, R, 0, 4), (3, B, 1, 2), (3, R, 0, 4), (3, B, 4, 1),
        (3, B, 3, 1),
    ]),
    mode(0b01110, true, true, 9, [5, 5, 5], &[
        (0, R, 0, 9), (2, B, 4, 1), (0, G, 0, 9), (2, G, 4, 1), (0, B, 0, 9), (3, B, 4, 1), (1, R, 0, 5), (3, G, 4, 1), (2, G, 0, 4),
        (1, G, 0, 5), (3, B, 0, 1), (3, G, 0, 4), (1, B, 0, 5), (3, B, 1, 1), (2, B, 0, 4), (2, R, 0, 5), (3, B, 2, 1), (3, R, 0, 5),
        (3, B, 3, 1),
    ]),
    mode(0b10010, true, true, 8, [6, 5, 5], &[
        (0, R, 0, 8), (3, G, 4, 1), (2, B, 4, 1), (0, G, 0, 8), (3, B, 2, 1), (2, G, 4, 1), (0, B, 0, 8), (3, B, 3, 2), (1, R, 0, 6),
        (2, G, 0, 4), (1, G, 0, 5), (3, B, 0, 1), (3, G, 0, 4), (1, B, 0, 5), (3, B, 1, 1), (2, B, 0, 4), (2, R, 0, 6), (3, R, 0, 6),
    ]),
    mode(0b10110, true, true, 8, [5, 6, 5], &[
        (0, R, 0, 8), (3, B, 0, 1), (2, B, 4, 1), (0, G, 0, 8), (2, G, 5, 1), (2, G, 4, 1), (0, B, 0, 8), (3, G, 5, 1), (3, B, 4, 1),
        (1, R, 0, 5), (3, G, 4, 1), (2, G, 0, 4), (1, G, 0, 6), (3, G, 0, 4), (1, B, 0, 5), (3, B, 1, 1), (2, B, 0, 4), (2, R, 0, 5),
        (3, B, 2, 1), (3, R, 0, 5), (3, B, 3, 1),
    ]),
    mode(0b11010, true, true, 8, [5, 5, 6], &[
        (0, R, 0, 8), (3, B, 1, 1), (2, B, 4, 1), (0, G, 0, 8), (2, B, 5, 1), (2, G, 4, 1), (0, B, 0, 8), (3, B, 5, 1), (3, B, 4, 1),
        (1, R, 0, 5), (3, G, 4, 1), (2, G, 0, 4), (1, G, 0, 5), (3, B, 0, 1), (3, G, 0, 4), (1, B, 0, 6), (2, B, 0, 4), (2, R, 0, 5),
        (3, B, 2, 1), (3, R, 0, 5), (3, B, 3, 1),
    ]),
    mode(0b11110, true, false, 6, [6, 6, 6], &[
        (0, R, 0, 6), (3, G, 4, 1), (3, B, 0, 2), (2, B, 4, 1), (0, G, 0, 6), (2, G, 5, 1), (2, B, 5, 1), (3, B, 2, 1), (2, G, 4, 1),
        (0, B, 0, 6), (3, G, 5, 1), (3, B, 3, 1), (3, B, 5, 1), (3, B, 4, 1), (1, R, 0, 6), (2, G, 0, 4), (1, G, 0, 6), (3, G, 0, 4),
        (1, B, 0, 6), (2, B, 0, 4), (2, R, 0, 6), (3, R, 0, 6),
    ]),
    mode(0b00011, false, false, 10, [10, 10, 10], &[
        (0, R, 0, 10), (0, G, 0, 10), (0, B, 0, 10), (1, R, 0, 10), (1, G, 0, 10), (1, B, 0, 10),
    ]),
    mode(0b00111, false, true, 11, [9, 9, 9], &[
        (0, R, 0, 10), (0, G, 0, 10), (0, B, 0, 10), (1, R, 0, 9), (0, R, 10, 1), (1, G, 0, 9), (0, G, 10, 1), (1, B, 0, 9), (0, B, 10, 1),
    ]),
    mode(0b01011, false, true, 12, [8, 8, 8], &[
        (0, R, 0, 10), (0, G, 0, 10), (0, B, 0, 10), (1, R, 0, 8), (0, R, 10, -2), (1, G, 0, 8), (0, G, 10, -2), (1, B, 0, 8),
        (0, B, 10, -2),
    ]),
    mode(0b01111, false, true, 16, [4, 4, 4], &[
        (0, R, 0, 10), (0, G, 0, 10), (0, B, 0, 10), (1, R, 0, 4), (0, R, 10, -6), (1, G, 0, 4), (0, G, 10, -6), (1, B, 0, 4),
        (0, B, 10, -6),
    ]),
];

/// The 32 ways a block is parted in two regions: bit `i` is set for a texel of the second.
#[rustfmt::skip]
const PARTITIONS: [u16; 32] = [
    0xcccc, 0x8888, 0xeeee, 0xecc8, 0xc880, 0xfeec, 0xfec8, 0xec80, 0xc800, 0xffec, 0xfe80, 0xe800, 0xffe8, 0xff00, 0xfff0, 0xf000,
    0xf710, 0x008e, 0x7100, 0x08ce, 0x008c, 0x7310, 0x3100, 0x8cce, 0x088c, 0x3110, 0x6666, 0x366c, 0x17e8, 0x0ff0, 0x718e, 0x399c,
];

/// The second region's texel whose index is written without its top bit (the first region's is texel 0).
const ANCHORS: [u8; 32] =
    [15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 2, 8, 2, 2, 8, 8, 15, 2, 8, 2, 2, 8, 8, 2, 2];

const WEIGHTS_3: [i32; 8] = [0, 9, 18, 27, 37, 46, 55, 64];
const WEIGHTS_4: [i32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

fn sign_extend(v: i32, bits: u8) -> i32 {
    let shift = 32 - u32::from(bits);
    (v << shift) >> shift
}

/// An endpoint's value over the 16 bits the interpolation works in.
fn unquantize(v: i32, precision: u8, signed: bool) -> i32 {
    let bits = i32::from(precision);
    if signed {
        if bits >= 16 {
            return v;
        }

        let (neg, a) = (v < 0, v.abs());
        let out = match a {
            0 => 0,
            a if a >= (1 << (bits - 1)) - 1 => 0x7fff,
            a => ((a << 15) + 0x4000) >> (bits - 1),
        };
        return if neg { -out } else { out };
    }

    match v {
        v if bits >= 15 => v,
        0 => 0,
        v if v == (1 << bits) - 1 => 0xffff,
        v => ((v << 16) + 0x8000) >> bits,
    }
}

/// An interpolated value as the bits of a half float.
fn to_half(v: i32, signed: bool) -> u16 {
    if !signed {
        return ((v * 31) >> 6) as u16;
    }

    let size = ((v.abs() * 31) >> 5) as u16;
    if v < 0 && size != 0 { 0x8000 | size } else { size }
}

/// A half float's value.
pub fn half_to_float(h: u16) -> f32 {
    let (sign, exp, frac) = (u32::from(h >> 15) << 31, u32::from(h >> 10) & 31, u32::from(h) & 0x3ff);
    match (exp, frac) {
        (0, _) => f32::from_bits(sign | (frac as f32 / 16_777_216.0).to_bits()),
        (31, _) => f32::from_bits(sign | 0x7f80_0000 | (frac << 13)),
        _ => f32::from_bits(sign | ((exp + 112) << 23) | (frac << 13)),
    }
}

/// A block's 16 texels (rows from its first), each its red, green and blue as half-float bits. A block of a reserved mode is black, as the
/// format has it.
pub fn decode_block(block: &[u8; 16], signed: bool) -> [[u16; 3]; 16] {
    let all = u128::from_le_bytes(*block);
    let low = (all & 3) as u8;
    let (id, mut at) = if low < 2 { (low, 2) } else { ((all & 31) as u8, 5) };
    let Some(mode) = MODES.iter().find(|m| m.id == id) else { return [[0; 3]; 16] };
    let mut take = |n: u32| {
        let v = (all >> at) as u32 & ((1 << n) - 1);
        at += n;
        v as i32
    };

    let mut ends = [[0i32; 3]; 4];
    for &(end, channel, first, count) in mode.bits {
        let v = &mut ends[usize::from(end)][usize::from(channel)];
        if count > 0 {
            *v |= take(count as u32) << first;
        } else {
            for bit in (0..-count).rev() {
                *v |= take(1) << (first + bit as u8);
            }
        }
    }

    let partition = if mode.two_regions { take(5) as usize } else { 0 };
    let used = if mode.two_regions { 4 } else { 2 };
    for c in 0..3 {
        if signed {
            ends[0][c] = sign_extend(ends[0][c], mode.precision);
        }

        for e in 1..used {
            if mode.transformed || signed {
                ends[e][c] = sign_extend(ends[e][c], mode.delta[c]);
            }

            if mode.transformed {
                ends[e][c] = (ends[0][c] + ends[e][c]) & ((1 << mode.precision) - 1);
                if signed {
                    ends[e][c] = sign_extend(ends[e][c], mode.precision);
                }
            }
        }
    }

    for v in ends[..used].iter_mut().flatten() {
        *v = unquantize(*v, mode.precision, signed);
    }

    let mut out = [[0u16; 3]; 16];
    for (i, texel) in out.iter_mut().enumerate() {
        let second = mode.two_regions && PARTITIONS[partition] >> i & 1 == 1;
        let anchor = i == 0 || (mode.two_regions && i == usize::from(ANCHORS[partition]));
        let weight = if mode.two_regions {
            WEIGHTS_3[take(3 - u32::from(anchor)) as usize]
        } else {
            WEIGHTS_4[take(4 - u32::from(anchor)) as usize]
        };
        let (a, b) = if second { (ends[2], ends[3]) } else { (ends[0], ends[1]) };
        for c in 0..3 {
            texel[c] = to_half((a[c] * (64 - weight) + b[c] * weight + 32) >> 6, signed);
        }
    }

    out
}

/// A BC6H DDS file's largest level, read block by block.
pub struct Bc6hDds<'a> {
    pub width: u32,
    pub height: u32,
    signed: bool,
    blocks: &'a [u8],
}

const DX10_HEADER: usize = 148;

impl<'a> Bc6hDds<'a> {
    /// The file's size and blocks.
    ///
    /// # Errors
    ///
    /// Not a DDS file with a DX10 header of a BC6H format, or cut short.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, String> {
        let u = |at: usize| bytes.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        if bytes.get(..4) != Some(b"DDS ") || bytes.get(84..88) != Some(b"DX10") {
            return Err("not a DDS file with a DX10 header".to_owned());
        }

        // DXGI_FORMAT_BC6H_UF16 and _SF16.
        let format = u(128);
        if !matches!(format, 95 | 96) {
            return Err(format!("DXGI format {format} is not BC6H"));
        }

        let (height, width) = (u(12), u(16));
        let size = (width.div_ceil(4) as usize * 16).checked_mul(height.div_ceil(4) as usize).ok_or("too large")?;
        let blocks = bytes
            .get(DX10_HEADER..)
            .and_then(|b| b.get(..size))
            .ok_or_else(|| format!("cut short: {width} x {height} takes {size} bytes"))?;
        if size == 0 {
            return Err("empty picture".to_owned());
        }

        Ok(Self { width, height, signed: format == 96, blocks })
    }

    /// The red channel, rows in the file's order. A height map has the same value in its three channels.
    pub fn red(&self) -> Vec<f32> {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut out = vec![0f32; w * h];
        let row_bytes = w.div_ceil(4) * 16;
        out.par_chunks_mut(w * 4).zip(self.blocks.par_chunks(row_bytes)).for_each(|(rows, blocks)| {
            for (bx, block) in blocks.as_chunks::<16>().0.iter().enumerate() {
                for (i, texel) in decode_block(block, self.signed).iter().enumerate() {
                    let (x, y) = (bx * 4 + i % 4, i / 4);
                    if x < w && y * w + x < rows.len() {
                        rows[y * w + x] = half_to_float(texel[0]);
                    }
                }
            }
        });

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block of each mode (random bits), with a sum of its 48 values, unsigned and signed, as another decoder has them.
    const BLOCKS: [(u128, u32, u32); 14] = [
        (0x64f0eeb9026e6076dc1b77ae0bf34dac, 0x0b17c426, 0x58a3d716),
        (0x305f050c368dcc747b07ce91e5906135, 0xe83d9d08, 0xfb77f213),
        (0x97101dce4e7bfb792ceb16e0a1c54ae2, 0xba2af428, 0x3564fd36),
        (0xd9aa792e1af470ea9ad2e144d6e8f2c6, 0x75b4d4dc, 0x52da0f9d),
        (0x8f8ea9d349428d8eddaa4e85b0d6e28a, 0x14e12659, 0x189e42f2),
        (0x2ead854756d71f0308f474ffb8e8ab0e, 0x7e10e933, 0x7ccd4ddc),
        (0x0e1fc49bd63b809e55bc79f8ada711f2, 0x4adf2afc, 0xc6cf8c02),
        (0xc5765079fc5d43ffb92199e83f5a1016, 0x91ba2062, 0xca3efbfe),
        (0xa32edabf5585bd75353cfc387dfae6ba, 0x0583ac7f, 0x259a12e5),
        (0x92fb2dcfc8ae9a19fc5639b16b714b5e, 0xec4e4bfd, 0x9f67a7ab),
        (0xbcbb9b7e9a319aef544b0ec76d006163, 0x99666c9d, 0x204afd1c),
        (0x80ae2120826571de0f1a50d59c0aa207, 0x1cedc592, 0x8e97efb9),
        (0x0d0981e8c1fa7be40e1ecd02ed7c0cab, 0xe1888b3a, 0x005a2c81),
        (0x6d0844c269e7693fdc86b3d3cdbdf60f, 0xfa71a647, 0xe37164f5),
    ];

    #[test]
    fn every_mode_decodes_as_another_decoder_does() {
        let sum = |b: u128, signed| {
            let texels = decode_block(&b.to_le_bytes(), signed);
            texels.iter().flatten().fold(0u32, |h, &v| h.wrapping_mul(31).wrapping_add(u32::from(v)))
        };
        for (i, (block, unsigned, signed)) in BLOCKS.into_iter().enumerate() {
            assert_eq!((sum(block, false), sum(block, true)), (unsigned, signed), "mode {i}");
        }
    }

    #[test]
    fn half_floats() {
        for (bits, value) in [(0, 0.0), (0x3c00, 1.0), (0xc000, -2.0), (0x4a40, 12.5), (0x0001, 5.960_464_5e-8), (0x7bff, 65504.0)] {
            assert_eq!(half_to_float(bits), value);
        }

        assert!(half_to_float(0x7c00).is_infinite() && half_to_float(0x7e00).is_nan());
    }

    /// A file of `w` x `h` whose blocks are all `block`.
    fn dds(w: u32, h: u32, format: u32, block: u128) -> Vec<u8> {
        let mut out = vec![0u8; DX10_HEADER];
        out[..4].copy_from_slice(b"DDS ");
        out[84..88].copy_from_slice(b"DX10");
        for (at, v) in [(12, h), (16, w), (128, format)] {
            out[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }

        for _ in 0..w.div_ceil(4) * h.div_ceil(4) {
            out.extend(block.to_le_bytes());
        }

        out
    }

    #[test]
    fn a_file_is_read_in_blocks_and_a_wrong_one_refused() {
        let block = BLOCKS[10].0;
        let texels = decode_block(&block.to_le_bytes(), false);
        let red = |x: usize, y: usize| half_to_float(texels[y % 4 * 4 + x % 4][0]);
        // A width and a height that are no multiple of 4: the last blocks are cut.
        let file = dds(6, 5, 95, block);
        let out = Bc6hDds::parse(&file).unwrap().red();
        assert_eq!(out, (0..30).map(|i| red(i % 6, i / 6)).collect::<Vec<_>>());

        assert!(Bc6hDds::parse(&file[..file.len() - 1]).is_err_and(|e| e.contains("cut short")));
        assert!(Bc6hDds::parse(&dds(4, 4, 98, block)).is_err_and(|e| e.contains("98")));
        assert!(Bc6hDds::parse(&dds(0, 0, 95, block)).is_err());
        assert!(Bc6hDds::parse(b"DDS ").is_err());
        let mut huge = dds(4, 4, 95, block);
        huge[12..20].fill(0xff);
        assert!(Bc6hDds::parse(&huge).is_err());
    }
}
