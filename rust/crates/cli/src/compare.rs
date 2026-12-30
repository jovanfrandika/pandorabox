//! For test/pixels in the app: the drawing next to what the app draws.
use aureliano_photo::{open, save, Format, Keep};
use std::fs;

fn read(path: &str) -> Result<aureliano_photo::Picture, String> {
    open(&fs::read(path).map_err(|e| format!("{path}: {e}"))?).map_err(|e| format!("{path}: {e}"))
}

/// <photo> <look.json> <out.png>
pub fn draw(args: &[String]) -> Result<(), String> {
    let [photo, look, out] = args else {
        return Err("test-draw <photo> <look.json> <out.png>".into());
    };
    let p = read(photo)?;
    let look = serde_json::from_str(&fs::read_to_string(look).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let px = aureliano_draw::draw(&aureliano_draw::Photo::new(p.w, p.h, p.rgba), &aureliano_draw::Look::read(&look, p.w, p.h)?);
    fs::write(out, save(p.w, p.h, px, Format::Png, 100, None, Keep::Nothing)?).map_err(|e| e.to_string())
}

/// <a> <b>: share of pixels that are the same, off by 2 or more, and the worst.
pub fn compare(args: &[String]) -> Result<(), String> {
    let [a, b] = args else { return Err("test-compare <a> <b>".into()) };
    let (a, b) = (read(a)?, read(b)?);
    if (a.w, a.h) != (b.w, b.h) {
        return Err(format!("Different sizes: {} x {} and {} x {}.", a.w, a.h, b.w, b.h));
    }
    let (mut count, mut sum, mut worst) = ([0u64; 256], 0f64, (0, 0, 0));
    for (i, (p, q)) in a.rgba.chunks_exact(4).zip(b.rgba.chunks_exact(4)).enumerate() {
        let d = (0..3).map(|c| p[c].abs_diff(q[c])).max().unwrap_or(0);
        sum += (0..3).map(|c| f64::from(p[c].abs_diff(q[c])).powi(2)).sum::<f64>();
        count[d as usize] += 1;
        if d > worst.0 {
            worst = (d, i % a.w, i / a.w);
        }
    }
    let n = (a.w * a.h) as f64;
    let over = |k: usize| count[k + 1..].iter().sum::<u64>() as f64 / n * 100.0;
    let mse = sum / n / 3.0;
    let psnr = if mse == 0.0 { 999.0 } else { 10.0 * (255.0f64.powi(2) / mse).log10() };
    println!(
        "{}",
        serde_json::json!({ "same": 100.0 - over(0), "over1": over(1), "over2": over(2), "max": worst.0, "at": [worst.1, worst.2], "psnr": psnr })
    );
    Ok(())
}
