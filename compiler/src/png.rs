//! PNG images for the packager: read any PNG, resize it, write it back (docs/proposals/platforms.md,
//! section 7). `uni build --app` makes an app's icons at every size its platform shows from the
//! one image a project gives.
//!
//! The compiler has no dependencies, so this is its own: an inflater for the zlib stream, every
//! colour type and bit depth with transparency and interlacing; a resampler that weighs pixels
//! with Mitchell and Netravali's filter, their colours premultiplied by their alpha so that transparent
//! pixels do not darken the edges they meet; and an encoder that writes 8-bit RGBA, each row
//! with the filter that suits it, compressed with LZ77 and deflate's fixed codes.

/// An image of `width` by `height` pixels, each four bytes: red, green, blue and alpha, the
/// colour not premultiplied.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// The most pixels an image may have, so that a damaged size cannot ask for gigabytes.
const MAX_PIXELS: u64 = 1 << 26;

/// Whether `bytes` start as a PNG file does.
pub fn is_png(bytes: &[u8]) -> bool {
    bytes.len() >= 8 && &bytes[..8] == SIGNATURE
}

// ---------- checksums ----------

fn crc_table() -> &'static [u32; 256] {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (n, e) in t.iter_mut().enumerate() {
            let mut c = n as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *e = c;
        }
        t
    })
}

/// The CRC-32 of the parts, one after another, as PNG's chunks carry it.
pub fn crc32(parts: &[&[u8]]) -> u32 {
    let t = crc_table();
    let mut c = 0xffff_ffffu32;
    for p in parts {
        for &b in *p {
            c = t[((c ^ b as u32) & 0xff) as usize] ^ (c >> 8);
        }
    }
    c ^ 0xffff_ffff
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

// ---------- inflate ----------

const LENGTH_BASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LENGTH_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DIST_EXTRA: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

const ENDS_EARLY: &str = "the image data ends early";

/// Reads bits from the lowest of each byte up, as deflate packs them.
struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u32,
    count: u32,
}

impl Bits<'_> {
    fn get(&mut self, n: u32) -> Result<u32, String> {
        while self.count < n {
            let Some(&b) = self.data.get(self.pos) else { return Err(ENDS_EARLY.into()) };
            self.buf |= (b as u32) << self.count;
            self.pos += 1;
            self.count += 8;
        }
        let v = self.buf & ((1u64 << n) - 1) as u32;
        self.buf = if n == 32 { 0 } else { self.buf >> n };
        self.count -= n;
        Ok(v)
    }

    /// Skips to the next whole byte. Bytes are loaded only as they are needed, so none is
    /// left in the buffer afterwards.
    fn align(&mut self) {
        self.buf = 0;
        self.count = 0;
    }
}

/// A canonical Huffman code, by how many codes have each length and the symbols in their
/// codes' order.
struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Result<Huffman, String> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            counts[l as usize] += 1;
        }
        counts[0] = 0;
        let mut left = 1i32;
        for &c in &counts[1..] {
            left = (left << 1) - c as i32;
            if left < 0 {
                return Err("the image data is damaged (a code table is over-full)".into());
            }
        }
        let mut offsets = [0u16; 16];
        for l in 1..15 {
            offsets[l + 1] = offsets[l] + counts[l];
        }
        let mut symbols = vec![0u16; lengths.len()];
        for (s, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[offsets[l as usize] as usize] = s as u16;
                offsets[l as usize] += 1;
            }
        }
        Ok(Huffman { counts, symbols })
    }

    fn decode(&self, bits: &mut Bits) -> Result<u16, String> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= bits.get(1)? as i32;
            let count = self.counts[len] as i32;
            if code - count < first {
                return Ok(self.symbols[(index + code - first) as usize]);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("the image data is damaged (a code is not in its table)".into())
    }
}

fn fixed_codes() -> (Huffman, Huffman) {
    let mut lit = [0u8; 288];
    for (s, l) in lit.iter_mut().enumerate() {
        *l = match s {
            0..=143 => 8,
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
    }
    (Huffman::new(&lit).unwrap(), Huffman::new(&[5u8; 30]).unwrap())
}

fn dynamic_codes(bits: &mut Bits) -> Result<(Huffman, Huffman), String> {
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    let nlit = bits.get(5)? as usize + 257;
    let ndist = bits.get(5)? as usize + 1;
    let ncode = bits.get(4)? as usize + 4;
    if nlit > 286 || ndist > 30 {
        return Err("the image data is damaged (too many codes)".into());
    }
    let mut lengths = [0u8; 19];
    for &i in &ORDER[..ncode] {
        lengths[i] = bits.get(3)? as u8;
    }
    let lencode = Huffman::new(&lengths)?;
    let mut all = Vec::with_capacity(nlit + ndist);
    while all.len() < nlit + ndist {
        let sym = lencode.decode(bits)?;
        let (value, times) = match sym {
            0..=15 => (sym as u8, 1),
            16 => {
                let Some(&prev) = all.last() else { return Err("the image data is damaged (a repeat with nothing before it)".into()) };
                (prev, 3 + bits.get(2)? as usize)
            }
            17 => (0, 3 + bits.get(3)? as usize),
            _ => (0, 11 + bits.get(7)? as usize),
        };
        if all.len() + times > nlit + ndist {
            return Err("the image data is damaged (code lengths run over)".into());
        }
        all.extend(std::iter::repeat_n(value, times));
    }
    if all[256] == 0 {
        return Err("the image data is damaged (no end code)".into());
    }
    Ok((Huffman::new(&all[..nlit])?, Huffman::new(&all[nlit..])?))
}

/// The bytes of a zlib stream, which must come to `size` bytes.
fn inflate_zlib(data: &[u8], size: usize) -> Result<Vec<u8>, String> {
    if data.len() < 6 || data[0] & 0x0f != 8 || (data[0] as u32 * 256 + data[1] as u32) % 31 != 0 || data[1] & 0x20 != 0 {
        return Err("the image data is not a zlib stream".into());
    }
    let mut bits = Bits { data: &data[2..], pos: 0, buf: 0, count: 0 };
    let mut out: Vec<u8> = Vec::with_capacity(size);
    let too_long = || "the image data is longer than the image".to_string();
    loop {
        let last = bits.get(1)? == 1;
        match bits.get(2)? {
            0 => {
                bits.align();
                let len = bits.get(16)? as usize;
                let nlen = bits.get(16)? as usize;
                if len != !nlen & 0xffff {
                    return Err("the image data is damaged (a stored block's length)".into());
                }
                let start = bits.pos;
                let Some(block) = bits.data.get(start..start + len) else { return Err(ENDS_EARLY.into()) };
                if out.len() + len > size {
                    return Err(too_long());
                }
                out.extend_from_slice(block);
                bits.pos += len;
            }
            kind @ (1 | 2) => {
                let (lit, dist) = if kind == 1 { fixed_codes() } else { dynamic_codes(&mut bits)? };
                loop {
                    let sym = lit.decode(&mut bits)? as usize;
                    if sym < 256 {
                        if out.len() >= size {
                            return Err(too_long());
                        }
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let i = sym - 257;
                        if i >= 29 {
                            return Err("the image data is damaged (a length code)".into());
                        }
                        let len = LENGTH_BASE[i] as usize + bits.get(LENGTH_EXTRA[i] as u32)? as usize;
                        let d = dist.decode(&mut bits)? as usize;
                        if d >= 30 {
                            return Err("the image data is damaged (a distance code)".into());
                        }
                        let back = DIST_BASE[d] as usize + bits.get(DIST_EXTRA[d] as u32)? as usize;
                        if back > out.len() {
                            return Err("the image data is damaged (a distance before its start)".into());
                        }
                        if out.len() + len > size {
                            return Err(too_long());
                        }
                        let from = out.len() - back;
                        for k in 0..len {
                            out.push(out[from + k]);
                        }
                    }
                }
            }
            _ => return Err("the image data is damaged (a block of an unknown kind)".into()),
        }
        if last {
            break;
        }
    }
    bits.align();
    if let Some(sum) = bits.data.get(bits.pos..bits.pos + 4) {
        if u32::from_be_bytes([sum[0], sum[1], sum[2], sum[3]]) != adler32(&out) {
            return Err("the image data is damaged (its checksum does not match)".into());
        }
    }
    if out.len() != size {
        return Err(ENDS_EARLY.into());
    }
    Ok(out)
}

// ---------- decoding ----------

/// Adam7's passes: where each starts, and its steps across and down.
const ADAM7: [(u32, u32, u32, u32); 7] = [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)];

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i16 + b as i16 - c as i16;
    let (pa, pb, pc) = ((p - a as i16).abs(), (p - b as i16).abs(), (p - c as i16).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Undoes the filters of `rows` rows of `stride` bytes, each after its filter byte: the rows,
/// without their filter bytes.
fn unfilter(data: &[u8], rows: usize, stride: usize, bpp: usize) -> Result<Vec<u8>, String> {
    let mut out = vec![0u8; rows * stride];
    for y in 0..rows {
        let kind = data[y * (stride + 1)];
        let src = &data[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        let (done, rest) = out.split_at_mut(y * stride);
        let prev = if y == 0 { None } else { Some(&done[(y - 1) * stride..]) };
        let row = &mut rest[..stride];
        for x in 0..stride {
            let a = if x >= bpp { row[x - bpp] } else { 0 };
            let b = prev.map_or(0, |p| p[x]);
            let c = if x >= bpp { prev.map_or(0, |p| p[x - bpp]) } else { 0 };
            row[x] = src[x].wrapping_add(match kind {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((a as u16 + b as u16) / 2) as u8,
                4 => paeth(a, b, c),
                _ => return Err(format!("the image data is damaged (row filter {})", kind)),
            });
        }
    }
    Ok(out)
}

struct Header {
    width: u32,
    height: u32,
    depth: u8,
    color: u8,
    interlaced: bool,
}

impl Header {
    fn channels(&self) -> usize {
        match self.color {
            0 | 3 => 1,
            2 => 3,
            4 => 2,
            _ => 4,
        }
    }

    fn bits_per_pixel(&self) -> usize {
        self.channels() * self.depth as usize
    }

    fn stride(&self, width: u32) -> usize {
        (width as usize * self.bits_per_pixel()).div_ceil(8)
    }

    /// The passes: for each, where its pixels start and step, and its size.
    fn passes(&self) -> Vec<(u32, u32, u32, u32, u32, u32)> {
        if !self.interlaced {
            return vec![(0, 0, 1, 1, self.width, self.height)];
        }
        ADAM7
            .iter()
            .map(|&(x0, y0, dx, dy)| {
                let w = if self.width > x0 { (self.width - x0).div_ceil(dx) } else { 0 };
                let h = if self.height > y0 { (self.height - y0).div_ceil(dy) } else { 0 };
                (x0, y0, dx, dy, w, h)
            })
            .collect()
    }
}

/// Reads a PNG file into 8-bit RGBA.
pub fn decode(bytes: &[u8]) -> Result<Image, String> {
    if !is_png(bytes) {
        return Err("it is not a PNG file".into());
    }
    let mut pos = 8;
    let mut header: Option<Header> = None;
    let mut palette: Vec<[u8; 4]> = vec![];
    let mut transparent: Option<Vec<u8>> = None;
    let mut idat: Vec<u8> = vec![];
    let mut ended = false;
    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]) as usize;
        let kind = &bytes[pos + 4..pos + 8];
        let Some(data) = bytes.get(pos + 8..pos + 8 + len) else { return Err("the file ends inside a chunk".into()) };
        let Some(crc) = bytes.get(pos + 8 + len..pos + 12 + len) else { return Err("the file ends inside a chunk".into()) };
        if u32::from_be_bytes([crc[0], crc[1], crc[2], crc[3]]) != crc32(&[kind, data]) {
            return Err(format!("the file is damaged (the checksum of its {} chunk does not match)", String::from_utf8_lossy(kind)));
        }
        pos += 12 + len;
        match kind {
            b"IHDR" => {
                if len != 13 {
                    return Err("the file is damaged (its header)".into());
                }
                let width = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
                let height = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
                let (depth, color) = (data[8], data[9]);
                let fits = match color {
                    0 => [1, 2, 4, 8, 16].contains(&depth),
                    3 => [1, 2, 4, 8].contains(&depth),
                    2 | 4 | 6 => [8, 16].contains(&depth),
                    _ => false,
                };
                if !fits {
                    return Err(format!("the file is damaged (colour type {} at {} bits)", color, depth));
                }
                if data[10] != 0 || data[11] != 0 || data[12] > 1 {
                    return Err("the file uses a compression, filtering or interlacing PNG does not have".into());
                }
                if width == 0 || height == 0 || width as u64 * height as u64 > MAX_PIXELS {
                    return Err(format!("the image is {} by {} pixels, which is not a size this reads", width, height));
                }
                header = Some(Header { width, height, depth, color, interlaced: data[12] == 1 });
            }
            b"PLTE" => {
                if len % 3 != 0 || len > 768 {
                    return Err("the file is damaged (its palette)".into());
                }
                palette = data.chunks(3).map(|c| [c[0], c[1], c[2], 255]).collect();
            }
            b"tRNS" => transparent = Some(data.to_vec()),
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => {
                ended = true;
                break;
            }
            _ => {}
        }
    }
    let Some(h) = header else { return Err("the file has no header".into()) };
    if !ended {
        return Err("the file ends early".into());
    }
    if h.color == 3 {
        if palette.is_empty() {
            return Err("the file is damaged (it has no palette)".into());
        }
        if let Some(t) = &transparent {
            for (entry, &a) in palette.iter_mut().zip(t) {
                entry[3] = a;
            }
        }
    }
    let passes = h.passes();
    let size: usize = passes.iter().filter(|p| p.4 > 0 && p.5 > 0).map(|p| p.5 as usize * (h.stride(p.4) + 1)).sum();
    let raw = inflate_zlib(&idat, size)?;
    let bpp = h.bits_per_pixel().div_ceil(8);
    let max = ((1u32 << h.depth) - 1) as u32;
    // The transparent colour of a grey or RGB image, in its own samples.
    let key: Option<Vec<u16>> = match (h.color, &transparent) {
        (0, Some(t)) if t.len() >= 2 => Some(vec![u16::from_be_bytes([t[0], t[1]])]),
        (2, Some(t)) if t.len() >= 6 => Some((0..3).map(|i| u16::from_be_bytes([t[2 * i], t[2 * i + 1]])).collect()),
        _ => None,
    };
    let to8 = |v: u32| -> u8 {
        if h.depth == 16 {
            ((v * 255 + 32767) / 65535) as u8
        } else {
            (v * 255 / max) as u8
        }
    };
    let mut rgba = vec![0u8; h.width as usize * h.height as usize * 4];
    let mut at = 0;
    for &(x0, y0, dx, dy, w, ph) in &passes {
        if w == 0 || ph == 0 {
            continue;
        }
        let stride = h.stride(w);
        let len = ph as usize * (stride + 1);
        let rows = unfilter(&raw[at..at + len], ph as usize, stride, bpp)?;
        at += len;
        let channels = h.channels();
        let sample = |row: &[u8], i: usize| -> u32 {
            match h.depth {
                16 => u16::from_be_bytes([row[2 * i], row[2 * i + 1]]) as u32,
                8 => row[i] as u32,
                d => {
                    let bit = i * d as usize;
                    ((row[bit / 8] >> (8 - d as usize - bit % 8)) as u32) & max
                }
            }
        };
        for py in 0..ph as usize {
            let row = &rows[py * stride..(py + 1) * stride];
            let y = y0 as usize + py * dy as usize;
            for px in 0..w as usize {
                let x = x0 as usize + px * dx as usize;
                let s: Vec<u32> = (0..channels).map(|c| sample(row, px * channels + c)).collect();
                let pixel: [u8; 4] = match h.color {
                    0 => {
                        let g = to8(s[0]);
                        let a = if key.as_ref().is_some_and(|k| k[0] as u32 == s[0]) { 0 } else { 255 };
                        [g, g, g, a]
                    }
                    2 => {
                        let a = if key.as_ref().is_some_and(|k| k.iter().zip(&s).all(|(k, s)| *k as u32 == *s)) { 0 } else { 255 };
                        [to8(s[0]), to8(s[1]), to8(s[2]), a]
                    }
                    3 => *palette.get(s[0] as usize).ok_or("the file is damaged (a colour not in its palette)")?,
                    4 => {
                        let g = to8(s[0]);
                        [g, g, g, to8(s[1])]
                    }
                    _ => [to8(s[0]), to8(s[1]), to8(s[2]), to8(s[3])],
                };
                let o = (y * h.width as usize + x) * 4;
                rgba[o..o + 4].copy_from_slice(&pixel);
            }
        }
    }
    Ok(Image { width: h.width, height: h.height, rgba })
}

// ---------- resizing ----------

/// The Mitchell–Netravali filter with B and C a third, as Mitchell and Netravali found best:
/// sharper than a box or a triangle, with less ringing than Lanczos's at edges inside a picture.
fn mitchell(x: f64) -> f64 {
    let (b, c) = (1.0 / 3.0, 1.0 / 3.0);
    let x = x.abs();
    let v = if x < 1.0 {
        (12.0 - 9.0 * b - 6.0 * c) * x * x * x + (-18.0 + 12.0 * b + 6.0 * c) * x * x + (6.0 - 2.0 * b)
    } else if x < 2.0 {
        (-b - 6.0 * c) * x * x * x + (6.0 * b + 30.0 * c) * x * x + (-12.0 * b - 48.0 * c) * x + (8.0 * b + 24.0 * c)
    } else {
        0.0
    };
    v / 6.0
}

/// For each of `to` pixels, the pixels of `from` it is made of, and their weights.
fn weights(from: u32, to: u32) -> Vec<Vec<(usize, f32)>> {
    let scale = from as f64 / to as f64;
    let width = scale.max(1.0);
    let support = 2.0 * width;
    (0..to)
        .map(|i| {
            let center = (i as f64 + 0.5) * scale;
            let lo = (center - support).floor().max(0.0) as usize;
            let hi = ((center + support).ceil() as usize).min(from as usize);
            let mut taps: Vec<(usize, f64)> = (lo..hi).map(|j| (j, mitchell((j as f64 + 0.5 - center) / width))).filter(|t| t.1 != 0.0).collect();
            let sum: f64 = taps.iter().map(|t| t.1).sum();
            if sum.abs() < 1e-12 {
                let near = (center as usize).min(from as usize - 1);
                taps = vec![(near, 1.0)];
            } else {
                for t in &mut taps {
                    t.1 /= sum;
                }
            }
            taps.into_iter().map(|(j, w)| (j, w as f32)).collect()
        })
        .collect()
}

/// The image at `width` by `height` pixels.
pub fn resize(img: &Image, width: u32, height: u32) -> Image {
    if width == img.width && height == img.height {
        return img.clone();
    }
    let (sw, sh) = (img.width as usize, img.height as usize);
    // Premultiplied, from 0 to 1.
    let src: Vec<f32> = img
        .rgba
        .chunks(4)
        .flat_map(|p| {
            let a = p[3] as f32 / 255.0;
            [p[0] as f32 / 255.0 * a, p[1] as f32 / 255.0 * a, p[2] as f32 / 255.0 * a, a]
        })
        .collect();
    let across = weights(img.width, width);
    let down = weights(img.height, height);
    let w = width as usize;
    let mut mid = vec![0f32; w * sh * 4];
    for y in 0..sh {
        for (x, taps) in across.iter().enumerate() {
            let mut acc = [0f32; 4];
            for &(j, k) in taps {
                let s = &src[(y * sw + j) * 4..(y * sw + j) * 4 + 4];
                for c in 0..4 {
                    acc[c] += s[c] * k;
                }
            }
            mid[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&acc);
        }
    }
    let mut rgba = vec![0u8; w * height as usize * 4];
    for (y, taps) in down.iter().enumerate() {
        for x in 0..w {
            let mut acc = [0f32; 4];
            for &(j, k) in taps {
                let s = &mid[(j * w + x) * 4..(j * w + x) * 4 + 4];
                for c in 0..4 {
                    acc[c] += s[c] * k;
                }
            }
            // The colour is the premultiplied sums over the alpha's, before the alpha is
            // clamped: where the filter overshoots, both overshoot together.
            let o = (y * w + x) * 4;
            if acc[3] > 1e-6 {
                for c in 0..3 {
                    rgba[o + c] = ((acc[c] / acc[3]).clamp(0.0, 1.0) * 255.0).round() as u8;
                }
            }
            rgba[o + 3] = (acc[3].clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    Image { width, height, rgba }
}

// ---------- encoding ----------

/// Writes bits from the lowest of each byte up.
struct BitWriter {
    out: Vec<u8>,
    buf: u64,
    count: u32,
}

impl BitWriter {
    fn put(&mut self, value: u32, n: u32) {
        self.buf |= (value as u64) << self.count;
        self.count += n;
        while self.count >= 8 {
            self.out.push(self.buf as u8);
            self.buf >>= 8;
            self.count -= 8;
        }
    }

    /// A Huffman code, whose bits go first to last.
    fn code(&mut self, code: u32, n: u32) {
        let rev = code.reverse_bits() >> (32 - n);
        self.put(rev, n);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.count > 0 {
            self.out.push(self.buf as u8);
        }
        self.out
    }
}

fn fixed_literal(w: &mut BitWriter, sym: u32) {
    match sym {
        0..=143 => w.code(0x30 + sym, 8),
        144..=255 => w.code(0x190 + sym - 144, 9),
        256..=279 => w.code(sym - 256, 7),
        _ => w.code(0xc0 + sym - 280, 8),
    }
}

/// `data` as a zlib stream: LZ77 over a 32 KB window, found through chains of the places
/// each three bytes were seen, in one block of deflate's fixed codes.
fn deflate_zlib(data: &[u8]) -> Vec<u8> {
    const WINDOW: usize = 32768;
    const HASH: usize = 1 << 15;
    const CHAIN: usize = 128;
    let mut w = BitWriter { out: vec![0x78, 0xda], buf: 0, count: 0 };
    w.put(1, 1);
    w.put(1, 2);
    let mut head = vec![usize::MAX; HASH];
    let mut prev = vec![usize::MAX; data.len()];
    let hash = |i: usize| -> usize { ((data[i] as usize) << 10 ^ (data[i + 1] as usize) << 5 ^ data[i + 2] as usize) & (HASH - 1) };
    let insert = |i: usize, head: &mut [usize], prev: &mut [usize]| {
        if i + 2 < data.len() {
            let h = hash(i);
            prev[i] = head[h];
            head[h] = i;
        }
    };
    let mut i = 0;
    while i < data.len() {
        let (mut best_len, mut best_dist) = (0, 0);
        if i + 2 < data.len() {
            let mut cand = head[hash(i)];
            let mut steps = 0;
            let limit = (data.len() - i).min(258);
            while cand != usize::MAX && i - cand <= WINDOW && steps < CHAIN {
                if data[cand + best_len.min(limit - 1)] == data[i + best_len.min(limit - 1)] {
                    let mut l = 0;
                    while l < limit && data[cand + l] == data[i + l] {
                        l += 1;
                    }
                    if l > best_len {
                        best_len = l;
                        best_dist = i - cand;
                        if l == limit {
                            break;
                        }
                    }
                }
                cand = prev[cand];
                steps += 1;
            }
        }
        if best_len >= 3 {
            let li = LENGTH_BASE.iter().rposition(|&b| b as usize <= best_len).unwrap();
            fixed_literal(&mut w, 257 + li as u32);
            w.put((best_len - LENGTH_BASE[li] as usize) as u32, LENGTH_EXTRA[li] as u32);
            let di = DIST_BASE.iter().rposition(|&b| b as usize <= best_dist).unwrap();
            w.code(di as u32, 5);
            w.put((best_dist - DIST_BASE[di] as usize) as u32, DIST_EXTRA[di] as u32);
            for k in i..i + best_len {
                insert(k, &mut head, &mut prev);
            }
            i += best_len;
        } else {
            fixed_literal(&mut w, data[i] as u32);
            insert(i, &mut head, &mut prev);
            i += 1;
        }
    }
    fixed_literal(&mut w, 256);
    let mut out = w.finish();
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc32(&[kind, data]).to_be_bytes());
}

/// The image as a PNG file of 8-bit RGBA. Each row has the filter whose bytes are smallest,
/// counted as signed, which is what makes them compress best for most images.
pub fn encode(img: &Image) -> Vec<u8> {
    encode_samples(img.width, img.height, &img.rgba, 4)
}

/// The image as a PNG with no transparency channel at all, over black: what the App Store asks of
/// an app's icon, and what the Home Screen shows of one with transparent parts.
pub fn encode_opaque(img: &Image) -> Vec<u8> {
    let over = |v: u8, a: u8| ((v as u32 * a as u32 + 127) / 255) as u8;
    let rgb: Vec<u8> = img.rgba.chunks_exact(4).flat_map(|p| [over(p[0], p[3]), over(p[1], p[3]), over(p[2], p[3])]).collect();
    encode_samples(img.width, img.height, &rgb, 3)
}

/// A PNG of `samples`, `per` bytes a pixel: 4 with transparency and 3 without.
fn encode_samples(width: u32, height: u32, samples: &[u8], per: usize) -> Vec<u8> {
    let stride = width as usize * per;
    let mut raw = Vec::with_capacity((stride + 1) * height as usize);
    let zero = vec![0u8; stride];
    let mut candidate = vec![0u8; stride];
    let mut best = vec![0u8; stride];
    for y in 0..height as usize {
        let row = &samples[y * stride..(y + 1) * stride];
        let up = if y == 0 { &zero[..] } else { &samples[(y - 1) * stride..y * stride] };
        let mut best_kind = 0u8;
        let mut best_cost = u64::MAX;
        for kind in 0..5u8 {
            let mut cost = 0u64;
            for x in 0..stride {
                let a = if x >= per { row[x - per] } else { 0 };
                let b = up[x];
                let c = if x >= per { up[x - per] } else { 0 };
                let v = row[x].wrapping_sub(match kind {
                    0 => 0,
                    1 => a,
                    2 => b,
                    3 => ((a as u16 + b as u16) / 2) as u8,
                    _ => paeth(a, b, c),
                });
                candidate[x] = v;
                cost += (v as i8).unsigned_abs() as u64;
            }
            if cost < best_cost {
                best_cost = cost;
                best_kind = kind;
                std::mem::swap(&mut best, &mut candidate);
            }
        }
        raw.push(best_kind);
        raw.extend_from_slice(&best);
    }
    let mut out = SIGNATURE.to_vec();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, if per == 4 { 6 } else { 2 }, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &deflate_zlib(&raw));
    chunk(&mut out, b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn fixtures() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/png")
    }

    /// Every colour type, bit depth, transparency and interlacing, compressed in each of
    /// deflate's kinds of block, against what Pillow reads from the same files
    /// (tests/png/make.py).
    #[test]
    fn decodes_every_kind_of_png() {
        let mut names: Vec<String> = std::fs::read_dir(fixtures()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".png")).collect();
        names.sort();
        assert!(names.len() >= 20, "{:?}", names);
        for name in names {
            let png = std::fs::read(fixtures().join(&name)).unwrap();
            let want = std::fs::read(fixtures().join(name.replace(".png", ".rgba"))).unwrap();
            let img = decode(&png).unwrap_or_else(|e| panic!("{}: {}", name, e));
            assert_eq!((img.width, img.height), (13, 11), "{}", name);
            for (i, (g, w)) in img.rgba.iter().zip(&want).enumerate() {
                // Pillow takes the high byte of 16-bit samples; this rounds.
                assert!((*g as i16 - *w as i16).abs() <= 1, "{}: byte {} is {}, want {}", name, i, g, w);
            }
        }
    }

    fn pattern(width: u32, height: u32) -> Image {
        let mut rgba = vec![];
        for y in 0..height {
            for x in 0..width {
                let a = if (x / 3 + y / 5) % 4 == 0 { 0 } else { (x * 7 + y * 3) as u8 | 0x80 };
                rgba.extend_from_slice(&[(x * 255 / width) as u8, (y * 255 / height) as u8, ((x ^ y) * 9) as u8, a]);
            }
        }
        Image { width, height, rgba }
    }

    #[test]
    fn encodes_what_it_decodes() {
        for (w, h) in [(1, 1), (5, 3), (64, 64), (300, 17)] {
            let img = pattern(w, h);
            let png = encode(&img);
            assert_eq!(decode(&png).unwrap(), img, "{}x{}", w, h);
        }
        // Long runs compress: a 512 by 512 picture of one colour is far smaller than its pixels.
        let flat = Image { width: 512, height: 512, rgba: [30, 60, 90, 255].repeat(512 * 512) };
        let png = encode(&flat);
        assert!(png.len() < 20_000, "{}", png.len());
        assert_eq!(decode(&png).unwrap(), flat);
    }

    #[test]
    fn damage_is_an_error() {
        let png = encode(&pattern(20, 20));
        assert_eq!(decode(b"GIF89a").unwrap_err(), "it is not a PNG file");
        let mut bad = png.clone();
        bad[40] ^= 1;
        assert!(decode(&bad).unwrap_err().contains("damaged"));
        assert!(decode(&png[..png.len() - 30]).is_err());
    }

    #[test]
    fn resizing_keeps_colours_and_edges() {
        // One colour stays that colour, at any size.
        let flat = Image { width: 100, height: 100, rgba: [200, 40, 10, 255].repeat(100 * 100) };
        let small = resize(&flat, 16, 16);
        assert!(small.rgba.chunks(4).all(|p| p == [200, 40, 10, 255]), "{:?}", &small.rgba[..8]);
        // A fine checkerboard averages to grey.
        let mut checks = vec![];
        for y in 0..64 {
            for x in 0..64 {
                let v = if (x + y) % 2 == 0 { 255 } else { 0 };
                checks.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let grey = resize(&Image { width: 64, height: 64, rgba: checks }, 8, 8);
        assert!(grey.rgba.chunks(4).all(|p| (p[0] as i32 - 128).abs() <= 2 && p[3] == 255), "{:?}", &grey.rgba[..8]);
        // Red beside transparent black stays red where it is half covered, not darkened.
        let mut edge = vec![];
        for _ in 0..32 {
            for x in 0..32 {
                edge.extend_from_slice(if x < 16 { &[255, 0, 0, 255] } else { &[0, 0, 0, 0] });
            }
        }
        let half = resize(&Image { width: 32, height: 32, rgba: edge }, 4, 4);
        for p in half.rgba.chunks(4) {
            if p[3] > 0 {
                assert_eq!(&p[..3], &[255, 0, 0], "{:?}", half.rgba);
            }
        }
        // Not square, and larger.
        let wide = resize(&pattern(40, 10), 80, 5);
        assert_eq!((wide.width, wide.height, wide.rgba.len()), (80, 5, 80 * 5 * 4));
    }
}
