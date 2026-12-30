//! Questions: { ask: "compile" | "render" | "apply" | "update" | ..., ... }.
//! A file that `extends` needs and that did not come along is asked for:
//! { need: ["base/film.yaml"] }. Ask again with it in `files`, null if there is none.
use aureliano_core::{self as engine, formula, Input, Part, Preset, Problem, Rendered, Shape, Type};
use serde_json::{json, Map, Value as Json};
use std::cell::RefCell;

fn text<'a>(q: &'a Json, k: &str) -> &'a str {
    q[k].as_str().unwrap_or("")
}
fn file(q: &Json) -> &str {
    q["file"].as_str().unwrap_or("preset.yaml")
}
fn problems(list: &[Problem]) -> Json {
    list.iter().map(Problem::json).collect()
}
fn preset(p: &Preset) -> Json {
    json!({
        "kind": p.kind.name(), "name": p.name, "description": p.description, "process": p.process, "values": p.values.iter().map(engine::Def::json).collect::<Json>(),
        "sets": p.sets(), "at": { "line": p.at.0, "column": p.at.1 },
    })
}
fn rendered(r: &Rendered) -> Json {
    json!({ "look": r.look, "shape": r.shape.as_ref().map(Shape::json), "errors": problems(&r.errors) })
}
fn applied(a: &engine::Applied) -> Json {
    json!({
        "look": a.look,
        "masks": a.look.is_some().then(|| a.masks.iter().map(|m| json!({ "file": m.file, "name": m.name, "shape": m.shape.json(), "look": m.look })).collect::<Json>()),
        "errors": problems(&a.errors),
        "files": a.files.iter().map(|f| json!({ "file": f.file, "preset": f.preset.as_ref().map(preset), "look": f.look, "shape": f.shape.as_ref().map(Shape::json), "errors": problems(&f.errors) })).collect::<Json>(),
        "from": a.from.iter().map(|(k, i)| (k.clone(), json!(i))).collect::<Map<_, _>>(),
    })
}
fn answer(q: &Json) -> Json {
    let need = RefCell::new(vec![]);
    // Files are kept per place: two people's presets can extend one name.
    let load = |files: &Json, path: &str| {
        let found = files.get(path);
        if found.is_none() {
            need.borrow_mut().push(path.to_string());
        }
        found.and_then(Json::as_str).map(String::from)
    };
    let own = |p: &str| load(&q["files"], p);
    let empty = Map::new();
    let look = q["look"].as_object().unwrap_or(&empty);

    let out = match text(q, "ask") {
        "about" => about(),
        "compile" => match engine::compile(text(q, "text"), file(q), &own) {
            Ok(p) => json!({ "preset": preset(&p), "errors": [] }),
            Err(e) => json!({ "preset": null, "errors": problems(&e) }),
        },
        "render" => match engine::compile(text(q, "text"), file(q), &own) {
            Ok(p) => rendered(&p.render(&q["values"], &q["photo"])),
            Err(e) => json!({ "look": null, "shape": null, "errors": problems(&e) }),
        },
        "apply" => {
            let list = q["list"].as_array().map_or(&[][..], Vec::as_slice);
            let loads: Vec<_> = list.iter().map(|f| |p: &str| load(&f["files"], p)).collect();
            let inputs: Vec<Input> = list
                .iter()
                .zip(&loads)
                .map(|(f, load)| Input {
                    file: file(f),
                    text: text(f, "text"),
                    values: &f["values"],
                    load,
                })
                .collect();
            let a = engine::apply(&inputs, &q["photo"]);
            applied(&a)
        }
        "update" => json!({ "text": engine::update(text(q, "text"), &q["changes"], file(q), &own, &q["values"], &q["photo"]) }),
        "rename" => json!({ "text": engine::rename(text(q, "text"), text(q, "name")) }),
        "name" => json!({ "text": engine::to_name(text(q, "name")) }),
        "path" => json!({ "text": engine::resolve_path(text(q, "from"), text(q, "to")) }),
        "write" => json!({ "text": engine::write(text(q, "name"), text(q, "description"), look) }),
        "writeMask" => json!({ "text": Shape::read(&q["shape"]).map(|s| engine::write_mask(text(q, "name"), &s, look)) }),
        "writeManifest" => match engine::Manifest::write_json(&q["edit"]) {
            Ok(t) => json!({ "text": t, "errors": [] }),
            Err(e) => json!({ "text": null, "errors": problems(&e) }),
        },
        "readManifest" => match engine::Manifest::read(text(q, "text"), file(q)) {
            Ok(m) => json!({ "manifest": m.json(), "errors": [] }),
            Err(e) => json!({ "manifest": null, "errors": problems(&e) }),
        },
        "readPipeline" => match engine::Pipeline::read(text(q, "text"), file(q), &own) {
            Ok(p) => json!({ "pipeline": p.json(), "errors": [], "skipped": problems(&p.idle()) }),
            Err(e) => json!({ "pipeline": null, "errors": problems(&e), "skipped": [] }),
        },
        // A job on the picture it starts from. photo: about that picture.
        "applyJob" => match engine::Pipeline::read(text(q, "text"), file(q), &own) {
            Ok(p) => match p.jobs.iter().find(|j| j.name == text(q, "job")) {
                Some(j) => {
                    let mut out = applied(&j.apply(&q["photo"], &own));
                    out["runs"] = j.runs(&q["photo"]).into();
                    out
                }
                None => json!({ "look": null, "errors": [{ "message": "There is no such job." }] }),
            },
            Err(e) => json!({ "look": null, "errors": problems(&e) }),
        },
        "updatePipeline" => json!({ "text": engine::update_pipeline(text(q, "text"), text(q, "job"), &q["changes"], file(q), &own) }),
        "shapeValue" => {
            let v = &q["value"];
            let part = match (v.as_f64(), v[0].as_f64(), v[1].as_f64()) {
                (Some(v), ..) => Some(Part::One(v)),
                (_, Some(a), Some(b)) => Some(Part::Pair([a, b])),
                _ => None,
            };
            json!({ "text": part.map(|p| engine::shape_value(text(q, "type"), text(q, "name"), p)) })
        }
        "formula" => ask_formula(q),
        _ => json!({ "error": "This question is not known." }),
    };
    let need = need.into_inner();
    if need.is_empty() {
        out
    } else {
        json!({ "need": need })
    }
}

/// { text, values: { name: type }, photo: { name: type }, facts: { values, photo } }
fn ask_formula(q: &Json) -> Json {
    let types = |v: &Json| -> Vec<(String, Type)> {
        v.as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, t)| Some((k.clone(), Type::ALL.into_iter().find(|x| *t == x.name())?)))
            .collect()
    };
    let scope = formula::Scope {
        values: types(&q["values"]),
        photo: types(&q["photo"]),
    };
    match formula::compile_formula(text(q, "text"), &scope) {
        Err(e) => json!({ "message": e.message, "at": e.at }),
        Ok(f) => {
            let of = |v: &Json| v.as_object().cloned().unwrap_or_default();
            let facts = formula::Facts {
                values: of(&q["facts"]["values"])
                    .iter()
                    .filter_map(|(k, v)| Some((k.clone(), formula::Val::read(v)?)))
                    .collect(),
                photo: of(&q["facts"]["photo"]).iter().map(|(k, v)| (k.clone(), formula::Val::read(v))).collect(),
            };
            json!({ "type": f.kind.name(), "maybe": f.maybe, "value": f.run(&facts).map(|v| v.json()) })
        }
    }
}

/// Names, ranges and limits, for an interface to show.
fn about() -> Json {
    let list = |l: &mut dyn Iterator<Item = &engine::Setting>| {
        l.map(|s| {
            let mut out = json!({ "path": s.path, "key": s.key, "min": formula::number_json(s.min), "max": formula::number_json(s.max) });
            if s.is_new() {
                out["rest"] = formula::number_json(s.rest);
                out["process"] = s.process.into();
            }
            out
        })
        .collect::<Json>()
    };
    // Those of every look, and those that only a file with process 2 can have.
    let every = |new: bool| list(&mut engine::settings().iter().filter(|s| s.is_new() == new));
    let part = |p: &engine::ShapePart| {
        let mut m = Map::new();
        m.insert("min".into(), formula::number_json(p.min));
        m.insert("max".into(), formula::number_json(p.max));
        for (k, on) in [("pair", p.pair), ("one", p.one)] {
            if on {
                m.insert(k.into(), true.into());
            }
        }
        if p.percent {
            m.insert("unit".into(), "%".into());
        }
        if let Some([a, b]) = p.default.map(|d| d.map(formula::number_json)) {
            m.insert("default".into(), if p.pair { json!([a, b]) } else { a });
        }
        (p.name.to_string(), Json::from(m))
    };
    let l = &engine::LIMITS;
    json!({
        "apiVersion": engine::API_VERSION, "kinds": engine::Kind::ALL.map(engine::Kind::name),
        "limits": { "fileSize": l.file_size, "nesting": l.nesting, "files": l.files, "masks": l.masks, "moreFiles": l.more_files, "moreMasks": l.more_masks, "extends": l.extends, "values": l.values, "options": l.options, "text": l.text, "points": l.points, "spots": l.spots, "strokes": l.strokes, "strokePoints": l.stroke_points, "manifestSize": l.manifest_size, "jobs": l.jobs, "blends": l.blends, "gap": l.gap, "errors": l.errors },
        "settings": every(false), "moreSettings": every(true), "maskSettings": list(&mut engine::mask_settings(1).iter()), "moreMaskSettings": list(&mut engine::mask_settings(2).iter()),
        "curves": engine::CURVES.iter().map(|(k, v)| ((*k).to_string(), json!(v))).collect::<Map<_, _>>(),
        "photo": engine::PHOTO.iter().map(|(k, t)| ((*k).to_string(), json!(t.name()))).collect::<Map<_, _>>(),
        "shapes": engine::SHAPE_NAMES.iter().map(|k| ((*k).to_string(), Json::from(engine::shapes(k).iter().map(part).collect::<Map<_, _>>()))).collect::<Map<_, _>>(),
        "functions": formula::functions(), "formulaLength": formula::MAX_LENGTH,
    })
}

pub fn ask(question: &[u8]) -> Vec<u8> {
    let out = match serde_json::from_slice(question) {
        Ok(q) => answer(&q),
        Err(e) => json!({ "error": e.to_string() }),
    };
    out.to_string().into_bytes()
}
