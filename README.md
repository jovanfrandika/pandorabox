# Pandorabox

The engine for **Pandora files**: photo presets in YAML, with values and formulas.

A normal preset is a list of fixed numbers. A Pandora preset can have values you
change, formulas, and rules that depend on the photo:

```yaml
apiVersion: pandora/v1
kind: Preset
metadata:
  name: night-street
spec:
  extends: base/film.yaml

  values:
    mood: { default: 40, min: 0, max: 100, label: Mood }

  look:
    contrast: = 10 + values.mood * 0.3
    noise: = if(photo.iso > 3200, 50, 10)
    grading:
      shadows:
        hue: 215
        strength: = values.mood
```

The shape is that of Kubernetes. The photo is the cluster: apply as many files to
it as you like, and a later one replaces the settings it has itself.

Pandorabox reads the files, checks them, and works out the finished settings.
There are two engines that give the same result: a JavaScript one for web pages,
and a Rust one that also draws the photo, without a browser or a graphics card.

A second kind of file, `kind: Mask`, changes a part of the photo, such as the sky.

- [Pandora file reference](docs/reference.md)
- [Examples](examples)

## Try it

You need Node.js 22 or newer.

```sh
git clone https://github.com/spelvia/pandorabox.git
cd pandorabox
npm ci --ignore-scripts

node bin/pandorabox.js check examples/*.yaml
node bin/pandorabox.js values examples/night-street.yaml
node bin/pandorabox.js render examples/night-street.yaml --photo iso=6400 --set mood=80

# several files on one photo
node bin/pandorabox.js render examples/base/film.yaml examples/clean-raw.yaml --photo iso=6400 --set film.strength=80
```

## Use it on a photo

This needs the Rust engine. With [Rust](https://rustup.rs) installed:

```sh
npm run rust:build

rust/target/release/pandorabox apply photo.jpg examples/base/film.yaml examples/masks/darken-sky.yaml -o new.jpg
rust/target/release/pandorabox apply photo.jpg examples/night-street.yaml -o new.png --set mood=80
```

It opens JPEG and PNG photos, turns them upright, and saves them in sRGB as JPEG
or PNG. Camera details and location are left out unless you ask for them with
`--keep`. Formulas can use what the camera wrote in the photo, like its ISO. It
never writes over a file you started with. `check`, `values` and `render` work as above.

RAW photos, WebP and HEIC cannot be opened yet.

## Use it in a program

```js
import { apply, compile, update, write } from 'pandorabox';

const { preset, errors } = compile(text, {
  file: 'night-street.yaml',
  load: (path) => files.get(path) ?? null, // for `extends`; you decide what it can read
});
// errors: [{ message, file, line, column }]. preset is null when there are any.

preset.values; // [{ key, type, default, min, max, label, options }] for your sliders
const { look, errors: problems } = preset.render({ values: { mood: 80 }, photo: { iso: 6400 } });

apply([{ file: 'film.yaml', text: film }, { file: 'night-street.yaml', text, values: { mood: 80 } }], { photo, load });
// { look, masks, errors, files, from }. from: which file each setting comes from

write({ name: 'my-look', look }); // back to YAML
update(text, { contrast: 20 });   // change one setting, keep comments and formulas
```

It works in browsers too, including pages with a strict Content Security Policy.
It has one dependency, [yaml](https://github.com/eemeli/yaml).

The package of each [release](https://github.com/spelvia/pandorabox/releases) also has the Rust engine, as
WebAssembly, with the same functions:

```js
import { createEngine } from 'pandorabox/engine';

const { apply, compile, update, write } = createEngine(bytes); // the bytes of pandorabox/pandora.wasm
```

A page needs `'wasm-unsafe-eval'` in its `script-src` for it. CI builds the package from the tagged commit; check that with
`gh attestation verify pandorabox-*.tgz --repo spelvia/pandorabox`.

## Safety

A preset from a stranger is only data. Formulas are read by a small parser made
just for them and never run as JavaScript. They have no loops, cannot define
functions, and can only see the preset's values and a fixed list of facts about
the photo. The engine opens no files or connections itself: `extends` goes
through the `load` function you pass in. File size, nesting and formula length
have limits, at most 50 mistakes are looked for, and YAML tags, anchors and aliases are refused.

The Rust engine as WebAssembly imports nothing, so it can only answer. It may use 64 MB. When a file makes it stop, that
file gets a mistake and the next question a new engine.

## Tests

```sh
npm test               # unit tests, the command, the examples in these documents
npm run test:package   # packs it, installs it in an empty project, uses it from there
npm run fuzz           # 30 seconds of damaged and random files (SEED=n repeats a run)
npm run same           # 30 seconds of the same files in both engines: any difference is a mistake
npm run golden         # writes the expected result of every example again: look at the diff
```

The Rust engine has to pass the same tests, and to draw the same as the photo
editor does on a graphics card (`rust/crates/cli/tests/app`):

```sh
npm run rust:build && npm run rust:wasm
ENGINE=rust npm test
npm run same
cd rust && cargo test --release
```

CI runs all of this on Linux and Windows with every supported Node.js, and weekly on
macOS, with a minimum for coverage, a check for known holes in dependencies, and
CodeQL.

## Licence

[MIT](LICENSE)

## Versions

[Semantic versioning](https://semver.org), one number for both engines and the command. Before 1.0:

- **Minor** (0.5.0 to 0.6.0): something works differently: a file that was valid is not any more, a photo looks different, or a function changed.
- **Patch** (0.5.0 to 0.5.1): fixes and additions that leave existing files and photos as they were.

To release, change `version` in `package.json`, `package-lock.json` and `rust/Cargo.toml` (a test checks that they agree) and merge.
CI then makes the tag and the release. The version of the file format, `pandora/v1`, is separate.
