// Decodes each PNG named on the command line with the png crate and prints
// `name width height crc32` of its pixels as RGBA8 (16-bit samples by their high byte,
// transparency applied), or `name error`.
use std::fs::File;

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for i in 0..256u32 {
        let mut c = i;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xedb88320 ^ (c >> 1) } else { c >> 1 };
        }
        table[i as usize] = c;
    }
    let mut c = 0xffffffffu32;
    for &b in data {
        c = table[((c ^ b as u32) & 255) as usize] ^ (c >> 8);
    }
    !c
}

fn decode(path: &str) -> Result<(u32, u32, Vec<u8>), String> {
    let f = File::open(path).map_err(|e| e.to_string())?;
    let mut d = png::Decoder::new(f);
    d.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = d.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let (ct, _) = r.output_color_type();
    let n = (info.width * info.height) as usize;
    let mut out = Vec::with_capacity(n * 4);
    for i in 0..n {
        match ct {
            png::ColorType::Grayscale => {
                let g = buf[i];
                out.extend_from_slice(&[g, g, g, 255]);
            }
            png::ColorType::GrayscaleAlpha => {
                let g = buf[i * 2];
                out.extend_from_slice(&[g, g, g, buf[i * 2 + 1]]);
            }
            png::ColorType::Rgb => {
                out.extend_from_slice(&[buf[i * 3], buf[i * 3 + 1], buf[i * 3 + 2], 255]);
            }
            png::ColorType::Rgba => out.extend_from_slice(&buf[i * 4..i * 4 + 4]),
            png::ColorType::Indexed => return Err("indexed after expand".into()),
        }
    }
    Ok((info.width, info.height, out))
}

fn main() {
    for path in std::env::args().skip(1) {
        let name = std::path::Path::new(&path).file_stem().unwrap().to_string_lossy().to_string();
        match decode(&path) {
            Ok((w, h, px)) => println!("{} {} {} {:08x}", name, w, h, crc32(&px)),
            Err(e) => println!("{} error {}", name, e),
        }
    }
}
