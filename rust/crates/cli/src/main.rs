mod compare;
mod files;
mod manifest;
mod run;

use aureliano_core::manifest::{file_name, LookFile, Manifest, PhotoFile, DEVELOP};
use aureliano_core::{self as engine, Input, Problem, Type};
use aureliano_photo::{Format, Keep};
use files::{open, safe, File};
use manifest::{find, make, read_photo, sha256, Settings, COLOURS, KEEP};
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
  aureliano apply <photo> <file>... -o <new photo>
                                   Use Aureliano files on a photo
  aureliano reproduce <manifest> <photo> [-o <new photo>] [--manifest <new file>]
                                   Make a photo again, and see if it is the same. The
                                   manifest is a file, or a finished photo that holds one
  aureliano run <pipeline> <photo> -o <folder>
                                   Make every picture of a pipeline
  aureliano check <file>...        Look for mistakes, also in the manifest a photo holds
  aureliano values <file>          List the values you can change
  aureliano render <file>...       Print the finished settings as JSON

For apply and render:
  --set name=value                 Change a value
  --photo name=value               Say something about the photo
  --long-side <pixels>             Make it smaller: its longer side. Needs process 2
  --process <1|2>                  How the photo is drawn. A file can say it too

For run:
  --only <job>                     Show the picture after this job, not the outputs
  --photo name=value               Say something about the photo
  --manifests                      Write down how each picture was made

For apply:
  -o, --output <new photo>         Ends in .jpg or .png
  --quality <1 to 100>             For JPEG. 90 if you leave it out
  --keep <nothing|no-location|all> What to keep of the photo's details, like the
                                   date and camera. Nothing if you leave it out
  --colours <srgb|p3>              The colours of the new photo. Those of the photo
                                   itself if you leave it out. Needs process 2
  --bits <8|16>                    16 for a PNG with all detail. Needs process 2
  --manifest <new file>            Write down how the photo was made, for reproduce
                                   (reproduce writes it again, with what came out)

For apply, run and reproduce:
  --store-manifest                 Store how it was made in the new photo itself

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
    process: Option<String>,
    colours: Option<String>,
    bits: Option<String>,
    long_side: Option<String>,
    manifest: Option<String>,
    only: Vec<String>,
    manifests: bool,
    store: bool,
}

fn read_args(command: &str, list: &[String]) -> Res<Args> {
    let mut a = Args::default();
    let mut i = list.iter();
    let (render, apply) = (command == "render" || command == "apply", command == "apply");
    let run = command == "run";
    let (output, manifest) = (apply || run || command == "reproduce", apply || command == "reproduce");
    while let Some(arg) = i.next() {
        let mut next = || i.next().cloned().ok_or(Usage(format!("{arg} needs something after it")));
        match arg.as_str() {
            "--set" if render => a.set.push(next()?),
            "--photo" if render || run => a.photo.push(next()?),
            "-o" | "--output" if output => a.output = Some(next()?),
            "--quality" if apply => a.quality = Some(next()?),
            "--keep" if apply => a.keep = Some(next()?),
            "--process" if render => a.process = Some(next()?),
            "--colours" if apply => a.colours = Some(next()?),
            "--bits" if apply => a.bits = Some(next()?),
            "--long-side" if render => a.long_side = Some(next()?),
            "--only" if run => a.only.push(next()?),
            "--manifests" if run => a.manifests = true,
            "--store-manifest" if output => a.store = true,
            "--manifest" if manifest => a.manifest = Some(next()?),
            "--" => a.names.extend(i.by_ref().cloned()),
            _ if arg.starts_with('-') && arg.len() > 1 => return Err(Usage(format!("Unknown option {arg}"))),
            _ => a.names.push(arg.clone()),
        }
    }
    Ok(a)
}

/// The files on a photo with these facts: one JSON object with settings and masks.
fn finish(files: &[File], a: &Args, known: &Json) -> Res<Json> {
    let (set, said) = (&a.set, &a.photo);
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
    match a.process.as_deref() {
        None | Some("1") if look.contains_key("process") && a.process.is_some() => {
            return Err(Usage("One of these files needs process 2.".into()));
        }
        None | Some("1") => {}
        Some("2") => _ = look.insert("process".into(), json!(2)),
        Some(p) => return Err(Usage(format!("--process is 1 or 2, not {p}"))),
    }
    if let Some(n) = &a.long_side {
        let n = n.parse::<u16>().ok().filter(|n| *n > 0);
        let n = n.ok_or(Usage("--long-side is a number of pixels, from 1 to 65535".into()))?;
        if look.get("process") != Some(&json!(2)) {
            return Err(Usage("--long-side needs \"process: 2\" in a file, or --process 2".into()));
        }
        let mut geometry = look.get("geometry").and_then(Json::as_object).cloned().unwrap_or_default();
        geometry.insert("longSide".into(), n.into());
        look.insert("geometry".into(), geometry.into());
    }
    Ok(with_masks(look, &r.masks))
}

fn with_masks(mut look: Map<String, Json>, masks: &[engine::AppliedMask]) -> Json {
    if !masks.is_empty() {
        let one = |m: &engine::AppliedMask| json!({ "name": m.name, "shape": m.shape.json(), "look": m.look });
        look.insert("masks".into(), masks.iter().map(one).collect());
    }
    look.into()
}
/// Settings and masks in one object. None when a file has a mistake.
fn whole_look(r: engine::Applied) -> Option<Json> {
    Some(with_masks(r.look?, &r.masks))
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
        None => Keep::Nothing,
        Some(k) => find(&KEEP, k).ok_or(Usage(format!("--keep is nothing, no-location or all, not {k}")))?,
    };
    let colours = match a.colours.as_deref() {
        None => None,
        Some(c) => Some(find(&COLOURS, c).ok_or(Usage(format!("--colours is srgb or p3, not {c}")))?),
    };
    let bits = match a.bits.as_deref() {
        None | Some("8") => 8,
        Some("16") if format == Format::Png => 16,
        Some("16") => return Err(Usage("Only a PNG can have 16 bits.".into())),
        Some(b) => return Err(Usage(format!("--bits is 8 or 16, not {b}"))),
    };
    not_over(output, &a.names)?;
    if let Some(m) = &a.manifest {
        manifest::free(m, Some(output))?;
    }
    let files = files.iter().map(|f| open(f)).collect::<Res<Vec<File>>>()?;
    let start = Instant::now();
    let bytes = read_photo(photo)?;
    let s = Settings {
        format,
        quality,
        colours,
        bits,
        keep,
    };
    let mut facts = Json::Null;
    let (made, look) = make(
        photo,
        &bytes,
        DEVELOP,
        |known| {
            facts = known.clone();
            finish(&files, a, known)
        },
        &s,
    )?;
    let mut m = if a.store || a.manifest.is_some() {
        Some(describe_edit(photo, &bytes, &files, look, &facts, manifest::output(output, &s, &made), &made))
    } else {
        None
    };
    let file = m.as_ref().filter(|_| a.store).map(|m| manifest::store(&made, m)).transpose()?;
    let file = file.as_ref().unwrap_or(&made.bytes);
    fs::write(output, file).map_err(|e| Mistake(format!("Cannot write {output}: {e}")))?;
    println!("{}: {} x {}, {:.1} s", safe(output), made.w, made.h, start.elapsed().as_secs_f32());
    if let (Some(to), Some(m)) = (&a.manifest, &mut m) {
        m.output.sha256 = sha256(file);
        fs::write(to, manifest::summary(m)?).map_err(|e| Mistake(format!("Cannot write {to}: {e}")))?;
        println!("{}: how it was made", safe(to));
    }
    Ok(())
}

/// Never write over what a photo is made from.
fn not_over(output: &str, names: &[String]) -> Res<()> {
    if let Ok(there) = fs::canonicalize(output) {
        if names.iter().any(|n| fs::canonicalize(n).is_ok_and(|n| n == there)) {
            return Err(Usage(format!("{output} is one of the files you started with. Pick another name.")));
        }
    }
    Ok(())
}

fn describe_edit(photo: &str, bytes: &[u8], files: &[File], look: Json, facts: &Json, output: engine::manifest::Output, made: &manifest::Made) -> Manifest {
    let process = look["process"].as_u64().unwrap_or(1) as u8;
    let masks = look["masks"].as_array().into_iter().flatten().filter_map(|m| {
        Some((
            m["name"].as_str()?.to_string(),
            engine::manifest::Area::Drawn(engine::Shape::read(&m["shape"])?),
            m["look"].as_object()?.clone(),
        ))
    });
    let name = file_name(photo);
    Manifest {
        name: engine::to_name(name.rsplit_once('.').map_or(&name, |n| n.0)),
        engine: env!("CARGO_PKG_VERSION").into(),
        process,
        develop: manifest::develop_of(bytes, process),
        photo: PhotoFile {
            file: name,
            sha256: sha256(bytes),
            width: made.from.0 as u32,
            height: made.from.1 as u32,
            facts: Manifest::facts_from(facts),
        },
        files: files
            .iter()
            .map(|f| LookFile {
                file: file_name(&f.name),
                sha256: sha256(f.text.as_bytes()),
            })
            .collect(),
        masks: masks.collect(),
        heal: vec![],
        geometry: Manifest::geometry_of(&look),
        look: look.as_object().cloned().unwrap_or_default(),
        jobs: vec![],
        output,
    }
}

fn describe(a: &Args, values: bool) -> Res<()> {
    let mut failed = false;
    for name in &a.names {
        if let Some(photo) = files::photo(name).filter(|_| !values) {
            failed |= !manifest::check(name, &photo);
            continue;
        }
        let f = open(name)?;
        if engine::is_pipeline(&f.text) {
            match engine::Pipeline::read(&f.text, &f.name, &|p| f.load(p)) {
                Ok(_) if values => return Err(Usage("A pipeline sets the values of its files itself.".into())),
                Ok(p) => {
                    p.idle().iter().for_each(show);
                    println!("{}: fine", safe(name));
                }
                Err(e) => {
                    e.iter().for_each(show);
                    failed = true;
                }
            }
            continue;
        }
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
        "check" | "values" | "render" | "apply" | "reproduce" | "run" => {}
        _ => return Err(Usage(usage())),
    }
    let a = read_args(command, rest)?;
    if a.names.is_empty() || (command == "values" && a.names.len() > 1) {
        return Err(Usage(usage()));
    }
    match command.as_str() {
        "apply" => apply(&a),
        "reproduce" => match &a.names[..] {
            [m, photo] => {
                if let Some(to) = &a.output {
                    not_over(to, &a.names)?;
                }
                if let Some(to) = &a.manifest {
                    manifest::free(to, a.output.as_deref())?;
                }
                if a.store && a.output.is_none() {
                    return Err(Usage("Say where the photo with the manifest goes, like: -o new.jpg".into()));
                }
                manifest::reproduce(m, photo, a.output.as_deref(), a.manifest.as_deref(), a.store)
            }
            _ => Err(Usage(usage())),
        },
        "run" => match &a.names[..] {
            [pipeline, photo] => {
                let to = a
                    .output
                    .as_deref()
                    .ok_or(Usage("Say which folder the new photos go in, like: -o finished".into()))?;
                let said = assign(&a.photo, &engine::PHOTO.map(|(k, t)| (k.to_string(), t)))?;
                run::run(pipeline, photo, to, &said.into(), &a.only, a.manifests, a.store)
            }
            _ => Err(Usage(usage())),
        },
        "render" => {
            let files = a.names.iter().map(|f| open(f)).collect::<Res<Vec<File>>>()?;
            let look = finish(&files, &a, &Json::Null)?;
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
