mod compare;
mod files;

use files::{open, safe, File};
use pandora_core::{self as engine, Input, Problem, Type};
use pandora_photo::{Exif, Format, Keep};
use serde_json::{json, Map, Value as Json};
use std::{fs, path::Path, process::ExitCode, time::Instant};

/// The user asked for something that cannot be: 2. A file has a mistake: 1.
pub enum Stop {
    Usage(String),
    Mistake(String),
}
use Stop::{Mistake, Usage};
type Res<T> = Result<T, Stop>;

fn usage() -> String {
    format!(
        "Usage:
  pandorabox apply <photo> <file>... -o <new photo>
                                   Use Pandora files on a photo
  pandorabox check <file>...       Look for mistakes
  pandorabox values <file>         List the values you can change
  pandorabox render <file>...      Print the finished settings as JSON

For apply and render:
  --set name=value                 Change a value
  --photo name=value               Say something about the photo

For apply:
  -o, --output <new photo>         Ends in .jpg or .png
  --quality <1 to 100>             For JPEG. 90 if you leave it out
  --keep <nothing|no-location|all> What to keep of the photo's details, like the
                                   date and camera. Nothing if you leave it out

With several files, a later one replaces the settings of the ones before it, and
--set needs the name of the preset or mask: --set film.strength=30

Facts about the photo: {}",
        engine::PHOTO.map(|p| p.0).join(", ")
    )
}

fn show(e: &Problem) {
    let text = match (&e.file, e.line, e.column) {
        (Some(f), Some(l), Some(c)) => format!("{f}:{l}:{c}  {}", e.message),
        _ => e.message.clone(),
    };
    eprintln!("{}", safe(&text));
}

/// name=value items as JSON, checked against the types.
fn assign(list: &[String], types: &[(String, Type)]) -> Res<Map<String, Json>> {
    let mut out = Map::new();
    for item in list {
        let Some((k, v)) = item.split_once('=').filter(|(k, _)| !k.is_empty()) else {
            return Err(Usage(format!("Write name=value, not {item}")));
        };
        let Some((_, kind)) = types.iter().find(|(n, _)| n == k) else {
            let names: Vec<&str> = types.iter().map(|t| t.0.as_str()).collect();
            return Err(Usage(format!(
                "There is no \"{k}\". Use one of: {}",
                if names.is_empty() { "(none)".into() } else { names.join(", ") }
            )));
        };
        let value = match kind {
            Type::Number => json!(v
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or(Usage(format!("{k} must be a number")))?),
            Type::YesNo => json!(v.parse::<bool>().map_err(|_| Usage(format!("{k} must be true or false")))?),
            _ => json!(v),
        };
        out.insert(k.into(), value);
    }
    Ok(out)
}

#[derive(Default)]
struct Args {
    names: Vec<String>,
    set: Vec<String>,
    photo: Vec<String>,
    output: Option<String>,
    quality: Option<String>,
    keep: Option<String>,
}

fn read_args(command: &str, list: &[String]) -> Res<Args> {
    let mut a = Args::default();
    let mut i = list.iter();
    let (render, apply) = (command == "render" || command == "apply", command == "apply");
    while let Some(arg) = i.next() {
        let mut next = || i.next().cloned().ok_or(Usage(format!("{arg} needs something after it")));
        match arg.as_str() {
            "--set" if render => a.set.push(next()?),
            "--photo" if render => a.photo.push(next()?),
            "-o" | "--output" if apply => a.output = Some(next()?),
            "--quality" if apply => a.quality = Some(next()?),
            "--keep" if apply => a.keep = Some(next()?),
            "--" => a.names.extend(i.by_ref().cloned()),
            _ if arg.starts_with('-') && arg.len() > 1 => return Err(Usage(format!("Unknown option {arg}"))),
            _ => a.names.push(arg.clone()),
        }
    }
    Ok(a)
}

/// The files on a photo with these facts: one JSON object with settings and masks.
fn finish(files: &[File], set: &[String], known: &Json, said: &[String]) -> Res<Json> {
    let presets: Vec<_> = files.iter().map(|f| engine::compile(&f.text, &f.name, &|p| f.load(p)).ok()).collect();
    let one = files.len() == 1;
    let types: Vec<(String, Type)> = presets
        .iter()
        .flatten()
        .flat_map(|p| {
            p.values
                .iter()
                .map(|d| (if one { d.key.clone() } else { format!("{}.{}", p.name, d.key) }, d.kind))
        })
        .collect();
    // With a mistake in a file its values are not known: show the mistake instead.
    let set = if presets.iter().all(Option::is_some) {
        assign(set, &types)?
    } else {
        Map::new()
    };
    let own: Vec<Json> = presets
        .iter()
        .map(|p| {
            let before = p.as_ref().filter(|_| !one).map_or(String::new(), |p| format!("{}.", p.name));
            set.iter()
                .filter_map(|(k, v)| Some((k.strip_prefix(&before)?.to_string(), v.clone())))
                .collect::<Map<_, _>>()
                .into()
        })
        .collect();
    let mut photo = known.as_object().cloned().unwrap_or_default();
    photo.extend(assign(said, &engine::PHOTO.map(|(k, t)| (k.to_string(), t)))?);

    let loads: Vec<_> = files.iter().map(|f| |p: &str| f.load(p)).collect();
    let list: Vec<Input> = files
        .iter()
        .zip(&loads)
        .zip(&own)
        .map(|((f, load), values)| Input {
            file: &f.name,
            text: &f.text,
            values,
            load,
        })
        .collect();
    let r = engine::apply(&list, &photo.into());
    r.errors.iter().for_each(show);
    let Some(mut look) = r.look else { return Err(Mistake(String::new())) };
    if !r.masks.is_empty() {
        look.insert(
            "masks".into(),
            r.masks
                .iter()
                .map(|m| json!({ "name": m.name, "shape": m.shape.json(), "look": m.look }))
                .collect(),
        );
    }
    Ok(look.into())
}

fn apply(a: &Args) -> Res<()> {
    let [photo, files @ ..] = &a.names[..] else { return Err(Usage(usage())) };
    if files.is_empty() {
        return Err(Usage(usage()));
    }
    let output = a.output.as_deref().ok_or(Usage("Say where the new photo goes, like: -o new.jpg".into()))?;
    let format = match Path::new(output).extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
        Some("jpg" | "jpeg") => Format::Jpeg,
        Some("png") => Format::Png,
        _ => return Err(Usage(format!("The new photo has to end in .jpg or .png, not {output}"))),
    };
    let quality = match &a.quality {
        None => 90,
        Some(q) => q
            .parse::<u8>()
            .ok()
            .filter(|q| (1..=100).contains(q))
            .ok_or(Usage("--quality goes from 1 to 100".into()))?,
    };
    let keep = match a.keep.as_deref() {
        None | Some("nothing") => Keep::Nothing,
        Some("no-location") => Keep::NoLocation,
        Some("all") => Keep::All,
        Some(k) => return Err(Usage(format!("--keep is nothing, no-location or all, not {k}"))),
    };
    // Never write over what this photo is made from.
    if let Ok(there) = fs::canonicalize(output) {
        if a.names.iter().any(|n| fs::canonicalize(n).is_ok_and(|n| n == there)) {
            return Err(Usage(format!("{output} is one of the files you started with. Pick another name.")));
        }
    }
    let files = files.iter().map(|f| open(f)).collect::<Res<Vec<File>>>()?;
    let start = Instant::now();
    let p = fs::metadata(photo)
        .map_err(|_| Usage(format!("Cannot find {photo}")))
        .and_then(|m| {
            if m.is_file() && m.len() <= pandora_photo::MAX_BYTES {
                fs::read(photo).map_err(|e| Usage(format!("Cannot read {photo}: {e}")))
            } else {
                Err(Usage(format!("{photo} must be a file of at most 200 MB.")))
            }
        })
        .and_then(|b| pandora_photo::open(&b).map_err(|e| Mistake(format!("{photo}: {e}"))))?;
    let look = finish(&files, &a.set, &Exif::facts(p.exif.as_ref(), p.w, p.h), &a.photo)?;
    let look = pandora_draw::Look::read(&look, p.w, p.h).map_err(Mistake)?;
    let px = pandora_draw::draw(&pandora_draw::Photo::new(p.w, p.h, p.rgba), &look);
    let bytes = pandora_photo::save(p.w, p.h, px, format, quality, p.exif.as_ref(), keep).map_err(Mistake)?;
    fs::write(output, bytes).map_err(|e| Mistake(format!("Cannot write {output}: {e}")))?;
    println!("{}: {} x {}, {:.1} s", safe(output), p.w, p.h, start.elapsed().as_secs_f32());
    Ok(())
}

fn describe(a: &Args, values: bool) -> Res<()> {
    let mut failed = false;
    for name in &a.names {
        let f = open(name)?;
        let errors = match engine::compile(&f.text, &f.name, &|p| f.load(p)) {
            Err(e) => e,
            Ok(p) => {
                let e = p.render(&Json::Null, &Json::Null).errors;
                if e.is_empty() && !values {
                    println!("{}: fine", safe(name));
                }
                for d in p.values.iter().filter(|_| e.is_empty() && values) {
                    let v = d.json();
                    let plain = |v: &Json| v.as_str().map_or_else(|| v.to_string(), String::from);
                    let range = if d.kind == Type::Number {
                        format!(", {} to {}", plain(&v["min"]), plain(&v["max"]))
                    } else {
                        d.options.as_ref().map_or(String::new(), |o| format!(", one of: {}", o.join(", ")))
                    };
                    println!(
                        "{}",
                        safe(&format!(
                            "{} ({}) = {}{range}{}{}",
                            d.key,
                            d.kind.name(),
                            plain(&v["default"]),
                            if d.label.is_empty() { "" } else { "  " },
                            d.label
                        ))
                    );
                }
                e
            }
        };
        errors.iter().for_each(show);
        failed |= !errors.is_empty();
    }
    if failed {
        Err(Mistake(String::new()))
    } else {
        Ok(())
    }
}

fn run(args: &[String]) -> Res<()> {
    let Some((command, rest)) = args.split_first() else {
        println!("{}", usage());
        return Ok(());
    };
    match command.as_str() {
        "help" | "--help" | "-h" => {
            println!("{}", usage());
            return Ok(());
        }
        "--version" => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        // For the tests: how far two pictures differ, and a look from JSON on a photo.
        "test-compare" => return compare::compare(rest).map_err(Mistake),
        "test-draw" => return compare::draw(rest).map_err(Mistake),
        "check" | "values" | "render" | "apply" => {}
        _ => return Err(Usage(usage())),
    }
    let a = read_args(command, rest)?;
    if a.names.is_empty() || (command == "values" && a.names.len() > 1) {
        return Err(Usage(usage()));
    }
    match command.as_str() {
        "apply" => apply(&a),
        "render" => {
            let files = a.names.iter().map(|f| open(f)).collect::<Res<Vec<File>>>()?;
            let look = finish(&files, &a.set, &Json::Null, &a.photo)?;
            println!("{}", serde_json::to_string_pretty(&look).unwrap_or_default());
            Ok(())
        }
        _ => describe(&a, command == "values"),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let (message, code) = match run(&args) {
        Ok(()) => return ExitCode::SUCCESS,
        Err(Usage(m)) => (m, 2),
        Err(Mistake(m)) => (m, 1),
    };
    if !message.is_empty() {
        eprintln!("{}", message.lines().map(safe).collect::<Vec<_>>().join("\n"));
    }
    ExitCode::from(code)
}
