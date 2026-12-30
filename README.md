# Aureliano

The engine for **Aureliano files**: photo presets in YAML, with values and formulas.

A normal preset is a list of fixed numbers. An Aureliano preset can have values you
change, formulas, and rules that depend on the photo:

```yaml
apiVersion: aureliano/v1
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

Aureliano reads the files, checks them, and works out the finished settings.
It is written in Rust. As a command it also draws the photo, without a browser or
a graphics card. Web pages and Node.js use it as WebAssembly.

There are two more kinds of file: `kind: Mask` changes a part of the photo, such as
the sky, and `kind: Geometry` takes out the faults of the lens, turns it, crops it and
makes it smaller. `kind: Pipeline` puts files in jobs, one on top of another, and makes
several pictures of one photo, or one picture of several.

- [Aureliano file reference](docs/reference.md)
- [Examples](examples), with eight [film looks](examples/film)

## Try it

You need [Rust](https://rustup.rs), and Node.js 22 or newer for the build scripts.

```sh
git clone https://github.com/spelvia/aureliano.git
cd aureliano
npm run rust:build

rust/target/release/aureliano check examples/*.yaml
rust/target/release/aureliano values examples/night-street.yaml
rust/target/release/aureliano render examples/night-street.yaml --photo iso=6400 --set mood=80

# several files on one photo
rust/target/release/aureliano render examples/base/film.yaml examples/clean-raw.yaml --photo iso=6400 --set film.strength=80
```

## Use it on a photo

```sh
rust/target/release/aureliano apply photo.jpg examples/base/film.yaml examples/masks/darken-sky.yaml -o new.jpg
rust/target/release/aureliano apply photo.jpg examples/night-street.yaml -o new.png --set mood=80
rust/target/release/aureliano apply photo.jpg examples/base/film.yaml examples/square.yaml -o small.jpg --long-side 800
```

It opens JPEG, PNG and [RAW photos](docs/reference.md#raw-photos), turns them upright, and
saves them as JPEG or PNG.
With `process: 2` in a file, or `--process 2`, a P3 photo keeps its colours
(`--colours srgb` for sRGB), and a PNG can have `--bits 16`. Camera details and location are left out unless you ask for them with
`--keep`. Formulas can use what the camera wrote in the photo, like its ISO. It
never writes over a file you started with. `check`, `values` and `render` work as above.

WebP and HEIC cannot be opened yet.

### Several pictures in one go

```sh
mkdir finished
rust/target/release/aureliano run examples/two-versions.yaml photo.jpg -o finished
rust/target/release/aureliano run examples/two-versions.yaml photo.jpg -o finished --only base
```

A [pipeline](docs/reference.md#pipelines) says which files make which picture. `--only` shows
the picture after one job, to see what it does. A job can also
[put two pictures in one](docs/reference.md#two-pictures-in-one), as in `examples/bright-and-dark.yaml`.

### Make the same picture again

```sh
rust/target/release/aureliano apply photo.jpg examples/masks/cold-shadows.yaml -o new.jpg --manifest new.yaml
rust/target/release/aureliano reproduce new.yaml photo.jpg
```

A [manifest](docs/reference.md#manifests) has everything that went into one picture,
and `reproduce` gives the same file, to the last byte, on any computer. CI checks
that on Linux and macOS. It is not tested on Windows.

For a RAW photo it also says [how the photo starts](docs/reference.md#how-a-raw-photo-starts), so
that edits from before a correction in version 0.16 keep their look.

A finished photo can [hold its manifest](docs/reference.md#stored-in-the-photo) itself, also
one exported from [Diego Studio](https://diego.spelvia.com), the editor in the browser
that uses this engine ([manual](https://docs.diego.spelvia.com)):

```sh
rust/target/release/aureliano apply photo.jpg examples/masks/cold-shadows.yaml -o new.jpg --store-manifest
rust/target/release/aureliano reproduce new.jpg photo.jpg
```

## Use it in a program

```js
import { apply, applyJob, compile, readManifest, readPipeline, update, updatePipeline, write, writeManifest } from 'aureliano';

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

const { manifest } = readManifest(edit); // a manifest as plain data
writeManifest(manifest);                 // { text, errors }: and back, for edits made in your program

readPipeline(text, { file: 'two-versions.yaml', load }); // { pipeline: { jobs, outputs }, errors, skipped }
updatePipeline(text, 'base', { off: true });            // or { from }, or { use: 0, values: { mood: 20 } }
updatePipeline(text, 'new', { add: { from: 'base', file: 'square.yaml' } }); // a new job; also { remove: true }, { output: 'web' }, { removeOutput: 'web' }
applyJob(text, 'base', { file: 'two-versions.yaml', photo, load }); // { runs, look, masks, errors }: what one job does to this photo
```

Install it from the package of a [release](https://github.com/spelvia/aureliano/releases): it has the
WebAssembly in it, and no dependencies. The code above is for Node.js. In a
browser, load the bytes of `aureliano/aureliano.wasm` yourself:

```js
import { createEngine } from 'aureliano/engine';

const { apply, compile, update, write } = createEngine(bytes);
```

A page needs `'wasm-unsafe-eval'` in its `script-src` for it. CI builds the package from the tagged commit; check that with
`gh attestation verify aureliano-*.tgz --repo spelvia/aureliano`.

## Safety

A preset from a stranger is only data. Formulas are read by a small parser made
just for them and never run as JavaScript. They have no loops, cannot define
functions, and can only see the preset's values and a fixed list of facts about
the photo. The engine opens no files or connections itself: `extends` goes
through the `load` function you pass in. File size, nesting and formula length
have limits, at most 50 mistakes are looked for, and YAML tags, anchors and aliases are refused.

As WebAssembly the engine imports nothing, so it can only answer. It may use 64 MB. When a file makes it stop, that
file gets a mistake and the next question a new engine.

## Tests

```sh
npm run build          # the command and the WebAssembly, before the tests
npm test               # unit tests, the command, the examples in these documents
npm run test:package   # packs it, installs it in an empty project, uses it from there
npm run fuzz           # 30 seconds of damaged and random files (SEED=n repeats a run)
npm run golden         # writes the expected result of every example again: look at the diff
```

The Rust code has tests of its own. They also check that it draws the same as the
photo editor does on a graphics card (`rust/crates/cli/tests/app`):

```sh
cd rust && cargo test --release
```

RAW photos are read in a [sandbox](docs/reference.md#raw-photos), which is made during the
build. That takes some minutes, and needs the target `wasm32-unknown-unknown`: `rustup` gets
it by itself. To test it with a decoder that is broken on purpose, and to see how long such
a one can run:

```sh
cd rust && cargo test --release -p aureliano-raw-box --features broken
cd rust && cargo test --release -p aureliano-raw-box --features broken -- --ignored --nocapture
```

CI runs all of this on Linux with every supported Node.js, and weekly on macOS, with a minimum
for coverage, a check for known holes in dependencies, and CodeQL. It is not tested on Windows.

## Licence

[Apache 2.0](LICENSE)

## Versions

[Semantic versioning](https://semver.org), one number for the engine and the command. Before 1.0:

- **Minor** (0.5.0 to 0.6.0): something works differently: a file that was valid is not any more, a photo looks different, or a function changed.
- **Patch** (0.5.0 to 0.5.1): fixes and additions that leave existing files and photos as they were.

To release, change `version` in `package.json`, `package-lock.json` and `rust/Cargo.toml` (a test checks that they agree) and merge.
CI then makes the tag and the release. The version of the file format, `aureliano/v1`, is separate.

Before 0.18.0 this was called Pandorabox, and files said `pandora/v1`. Those are not read any
more: change that line to `apiVersion: aureliano/v1`, and the rest can stay. A manifest that such
a version stored in a photo is not found either.
