//! Several presets on one photo, in order. A later one replaces the settings it
//! has itself and leaves the others alone. Masks go on top of all of them, and
//! add up.
use crate::preset::{compile, straight, Kind, Load, Preset, Problem, Shape, LIMITS};
use crate::settings::settings;
use serde_json::{json, Map, Value as Json};

pub struct Input<'a> {
    pub file: &'a str,
    pub text: &'a str,
    /// A JSON object, or null.
    pub values: &'a Json,
    pub load: Load<'a>,
}
pub struct AppliedFile {
    pub file: String,
    pub preset: Option<Preset>,
    pub look: Option<Map<String, Json>>,
    pub shape: Option<Shape>,
    pub errors: Vec<Problem>,
}
pub struct AppliedMask {
    /// Its number in the list.
    pub file: usize,
    pub name: String,
    pub shape: Shape,
    pub look: Map<String, Json>,
}
/// look is None when any file has a mistake.
pub struct Applied {
    pub look: Option<Map<String, Json>>,
    pub masks: Vec<AppliedMask>,
    pub errors: Vec<Problem>,
    pub files: Vec<AppliedFile>,
    /// Which file a setting comes from.
    pub from: Vec<(String, usize)>,
}

pub fn apply(list: &[Input], photo: &Json) -> Applied {
    let mut names: Vec<(Kind, String, &str)> = vec![];
    let mut files: Vec<AppliedFile> = vec![];
    for i in list {
        let file = i.file.to_string();
        files.push(match compile(i.text, i.file, i.load) {
            Err(errors) => AppliedFile {
                file,
                preset: None,
                look: None,
                shape: None,
                errors,
            },
            Ok(p) => {
                let mut r = p.render(i.values, photo);
                for e in &mut r.errors {
                    e.file.get_or_insert_with(|| file.clone());
                }
                match names.iter().find(|(k, n, _)| *k == p.kind && *n == p.name) {
                    Some((.., first)) => r.errors.push(Problem {
                        message: format!("\"{}\" is already the name in {first}. Give one of them another name.", p.name),
                        file: Some(file.clone()),
                        line: Some(p.at.0),
                        column: Some(p.at.1),
                    }),
                    None => names.push((p.kind, p.name.clone(), i.file)),
                }
                AppliedFile {
                    file,
                    look: r.look,
                    shape: r.shape,
                    errors: r.errors,
                    preset: Some(p),
                }
            }
        });
    }
    let mut errors: Vec<Problem> = files.iter().flat_map(|f| f.errors.clone()).collect();
    // One file that needs the newer way is enough: the older one cannot do it.
    let process = files.iter().filter_map(|f| f.preset.as_ref()).map(|p| p.process).max().unwrap_or(1);
    let (most, most_masks) = if process > 1 {
        (LIMITS.more_files, LIMITS.more_masks)
    } else {
        (LIMITS.files, LIMITS.masks)
    };
    if list.len() > most {
        errors.push(Problem::plain(format!("At most {most} files fit on one photo.")));
    }
    if files.iter().filter(|f| f.preset.as_ref().is_some_and(|p| p.kind == Kind::Mask)).count() > most_masks {
        errors.push(Problem::plain(format!("At most {most_masks} masks fit on one photo.")));
    }
    if !errors.is_empty() {
        return Applied {
            look: None,
            masks: vec![],
            errors,
            files,
            from: vec![],
        };
    }

    let mut look: Map<String, Json> = settings()
        .iter()
        .filter(|s| !s.is_new())
        .map(|s| (s.key.clone(), json!(0)))
        .chain([("curves".into(), Json::Null)])
        .collect();
    if process > 1 {
        look.insert("process".into(), process.into());
    }
    let (mut masks, mut from): (Vec<AppliedMask>, Vec<(String, usize)>) = (vec![], vec![]);
    for (i, f) in files.iter().enumerate() {
        let (Some(p), Some(own)) = (&f.preset, &f.look) else { continue };
        if let Some(shape) = &f.shape {
            masks.push(AppliedMask {
                file: i,
                name: p.name.clone(),
                shape: shape.clone(),
                look: own.clone(),
            });
            continue;
        }
        for id in p.sets() {
            if let Some(g) = id.strip_prefix("geometry.") {
                if !look.contains_key("geometry") {
                    look.insert("geometry".into(), json!({}));
                }
                look["geometry"][g] = own["geometry"][g].clone();
            } else {
                match id.strip_prefix("curves.") {
                    None => {
                        look.insert(id.clone(), own[&id].clone());
                    }
                    Some(c) => {
                        if look["curves"].is_null() {
                            look.insert("curves".into(), straight().into());
                        }
                        look["curves"][c] = own["curves"][c].clone();
                    }
                }
            }
            match from.iter_mut().find(|(k, _)| *k == id) {
                Some(slot) => slot.1 = i,
                None => from.push((id, i)),
            }
        }
    }
    Applied {
        look: Some(look),
        masks,
        errors,
        files,
        from,
    }
}
