//! pandora-draw <photo> <look.json | -> <out.png>    draws a look on a photo
//! pandora-draw compare <a> <b>                      how far two pictures differ
mod draw;
mod look;
mod maps;

use std::{fs, io::Read, process::ExitCode, time::Instant};

type Pixels = (usize, usize, Vec<u8>);
/// The app has the same limit for one photo on a computer.
const MAX_PIXELS: usize = 64_000_000;

fn open(path: &str) -> Result<Pixels, String> {
    let bytes = fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let bad = |e: &dyn std::fmt::Display| format!("{path}: {e}");
    let check = |w: usize, h: usize| if w * h > MAX_PIXELS { Err(format!("{path} is too large.")) } else { Ok(()) };
    if bytes.starts_with(&[0xff, 0xd8]) {
        use zune_jpeg::{
            zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
            JpegDecoder,
        };
        let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
        let mut d = JpegDecoder::new_with_options(ZCursor::new(&bytes), options);
        d.decode_headers().map_err(|e| bad(&e))?;
        let (w, h) = d.dimensions().ok_or("no size")?;
        check(w, h)?;
        return Ok((w, h, d.decode().map_err(|e| bad(&e))?));
    }
    let mut d = png::Decoder::new(std::io::Cursor::new(&bytes));
    d.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut r = d.read_info().map_err(|e| bad(&e))?;
    let (w, h) = (r.info().width as usize, r.info().height as usize);
    check(w, h)?;
    let mut buf = vec![0; r.output_buffer_size().ok_or("too large")?];
    let info = r.next_frame(&mut buf).map_err(|e| bad(&e))?;
    buf.truncate(info.buffer_size());
    let px = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::GrayscaleAlpha => buf.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        _ => return Err(format!("{path}: this kind of PNG is not supported.")),
    };
    Ok((w, h, px))
}

fn save(path: &str, w: usize, h: usize, px: &[u8]) -> Result<(), String> {
    let mut e = png::Encoder::new(
        std::io::BufWriter::new(fs::File::create(path).map_err(|e| format!("{path}: {e}"))?),
        w as u32,
        h as u32,
    );
    e.set_color(png::ColorType::Rgba);
    e.set_compression(png::Compression::Fast);
    e.write_header().and_then(|mut w| w.write_image_data(px)).map_err(|e| format!("{path}: {e}"))
}

fn compare(a: &str, b: &str) -> Result<(), String> {
    let ((w, h, a), (w2, h2, b)) = (open(a)?, open(b)?);
    if (w, h) != (w2, h2) {
        return Err(format!("Different sizes: {w} x {h} and {w2} x {h2}."));
    }
    let (mut count, mut sum) = ([0u64; 256], 0f64);
    let mut worst = (0, 0, 0);
    for (i, (p, q)) in a.chunks_exact(4).zip(b.chunks_exact(4)).enumerate() {
        let d = (0..3).map(|c| p[c].abs_diff(q[c])).max().unwrap_or(0);
        sum += (0..3).map(|c| (p[c].abs_diff(q[c]) as f64).powi(2)).sum::<f64>();
        count[d as usize] += 1;
        if d > worst.0 {
            worst = (d, i % w, i / w);
        }
    }
    let n = (w * h) as f64;
    let over = |k: usize| count[k + 1..].iter().sum::<u64>() as f64 / n * 100.0;
    let mse = sum / n / 3.0;
    let psnr = if mse == 0.0 { 999.0 } else { 10.0 * (255.0f64.powi(2) / mse).log10() };
    println!(
        "{}",
        serde_json::json!({ "same": 100.0 - over(0), "over1": over(1), "over2": over(2), "max": worst.0, "at": [worst.1, worst.2], "psnr": psnr })
    );
    Ok(())
}

fn run(args: &[String]) -> Result<(), String> {
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["compare", a, b] => compare(a, b),
        [photo, look, out] => {
            let mut text = String::new();
            if look == "-" {
                std::io::stdin().read_to_string(&mut text).map_err(|e| e.to_string())?;
            } else {
                text = fs::read_to_string(look).map_err(|e| format!("{look}: {e}"))?;
            }
            let t = Instant::now();
            let (w, h, px) = open(photo)?;
            let look = look::Look::read(&serde_json::from_str(&text).map_err(|e| e.to_string())?, w, h)?;
            let (opened, t) = (t.elapsed(), Instant::now());
            let photo = maps::Photo::new(w, h, px);
            let px = draw::draw(&photo, &look);
            let (drawn, t) = (t.elapsed(), Instant::now());
            save(out, w, h, &px)?;
            eprintln!("{w} x {h}: opened in {opened:.0?}, drawn in {drawn:.0?}, saved in {:.0?}", t.elapsed());
            Ok(())
        }
        _ => Err("pandora-draw <photo> <look.json | -> <out.png>\npandora-draw compare <a> <b>".into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
