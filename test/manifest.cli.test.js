import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { file } from './kit.js';
import { MADE, bin, root } from './made.mjs';

const sh = (cwd) => (...args) => spawnSync(bin, args, { cwd, encoding: 'utf8' });

for (const [name, { photo }] of Object.entries(MADE)) {
  test(`the same picture on every computer: ${name}`, () => {
    const r = sh(root)('reproduce', `test/made/${name}.yaml`, photo);
    assert.equal(r.status, 0, r.stderr);
    assert.match(r.stdout, /The same file, to the last byte/);
  });
}

test('manifest: written, read back, and never fooled', () => {
  const dir = mkdtempSync(join(tmpdir(), 'pandorabox-')), run = sh(dir);
  const read = (f) => readFileSync(join(dir, f), 'utf8'), write = (f, t) => writeFileSync(join(dir, f), t);
  try {
    copyFileSync(join(root, 'rust/crates/cli/tests/app/phone.jpg'), join(dir, 'My photo.jpg'));
    // A third is not a round number: it has to come back all the same.
    write('look.yaml', file('process: 2\nvalues:\n  much: 10\nlook:\n  contrast: = values.much\n  curves:\n    rgb: [[0, = 1 / 3], [= 2 / 3, 0.9], [1, 1]]\n'));
    write('sky.yaml', file('process: 2\nlinear:\n  from: [= 100 / 3, 0%]\n  to: [50%, 40%]\ninvert: true\nlook:\n  hue: 12\n', 'sky', 'Mask'));
    let r = run('apply', 'My photo.jpg', 'look.yaml', 'sky.yaml', '--set', 'test.much=33', '-o', 'out.jpg', '--manifest', 'edit.yaml');
    assert.equal(r.status, 0, r.stderr);
    const text = read('edit.yaml');
    assert.match(text, /^apiVersion: pandora\/v1\nkind: Edit\nmetadata:\n {2}name: my-photo\nspec:\n {2}engine: "\d/);
    for (const part of [/process: 2/, /contrast: 33/, /- \[0, 0\.33333333/, /from: \[33\.3333%, 0%\]/, /hue: 12/, /colours: p3/, /keep: nothing/]) assert.match(text, part);
    assert.ok(!text.includes(dir) && !text.includes('much'), 'no folders and no formulas');

    r = run('reproduce', 'edit.yaml', 'My photo.jpg', '-o', 'again.jpg');
    assert.equal(r.status, 0, r.stderr);
    assert.deepEqual(readFileSync(join(dir, 'again.jpg')), readFileSync(join(dir, 'out.jpg')));

    // How the photo lies goes in too, with the size asked for on the command line.
    write('lie.yaml', file('turn: = if(photo.height > photo.width, 90, 0)\nstraighten: = 7 / 3\ncrop:\n  from: [= 100 / 3, 0%]\n', 'lie', 'Geometry'));
    r = run('apply', 'My photo.jpg', 'look.yaml', 'sky.yaml', 'lie.yaml', '--long-side', '90', '-o', 'lie.png', '--manifest', 'lie-edit.yaml');
    assert.equal(r.status, 0, r.stderr);
    assert.match(r.stdout, /lie\.png: 90 x \d\d,/);
    assert.match(read('lie-edit.yaml'), /width: 160\n {4}height: 240\n[^]*geometry:\n {4}turn: 90\n {4}straighten: 2\.3333\n {4}crop:\n {6}from: \[33\.3333%, 0%\]\n {6}to: \[100%, 100%\]\n {4}longSide: 90\n {2}look:/);
    r = run('reproduce', 'lie-edit.yaml', 'My photo.jpg');
    assert.match(r.stdout, /to the last byte/, r.stderr);
    write('flat.yaml', read('lie-edit.yaml').replace('turn: 90', 'turn: 0'));
    assert.match(run('reproduce', 'flat.yaml', 'My photo.jpg').stderr, /Not the same picture/);

    // Spots and a manifest from elsewhere: nobody made that picture yet.
    const spot = '    - at: [30%, 0.00000012345678901%]\n      size: 5%\n      from: [60.123456789012344%, 50%]\n', plan = text.replace(/ {4}(sha256|pixels): .*\n(?=( {4}pixels: .*\n)?$)/g, '');
    assert.doesNotMatch(plan.split('output:')[1], /sha256|pixels/);
    write('plan.yaml', plan.replace('  look:\n', `  heal:\n${spot}${spot}      method: clone\n  geometry:\n    lens:\n      darkCorners: 30\n  look:\n`));
    r = run('reproduce', 'plan.yaml', 'My photo.jpg');
    assert.equal(r.status, 2); assert.match(r.stderr, /nothing to compare with.*-o new\.jpg/);
    r = run('reproduce', 'plan.yaml', 'My photo.jpg', '-o', 'healed.jpg', '--manifest', 'done.yaml');
    assert.equal(r.status, 0, r.stderr); assert.match(r.stdout, /healed\.jpg: Made\. There was nothing to compare it with\.\ndone\.yaml: how it was made/);
    assert.ok(read('done.yaml').includes(`  heal:\n${spot}${spot}      method: clone\n  geometry:\n    lens:\n      darkCorners: 30\n  look:`), read('done.yaml'));
    assert.match(read('done.yaml'), /output:\n {4}file: "healed\.jpg"/);
    r = run('reproduce', 'done.yaml', 'My photo.jpg');
    assert.match(r.stdout, /to the last byte/, r.stderr);
    write('unhealed.yaml', read('done.yaml').replace(/  heal:\n[^]*?(?=  geometry)/, ''));
    assert.match(run('reproduce', 'unhealed.yaml', 'My photo.jpg').stderr, /Not the same picture/);
    assert.match(run('reproduce', 'done.yaml', 'My photo.jpg', '--manifest', 'plan.yaml').stderr, /already there/);
    r = run('reproduce', 'done.yaml', 'My photo.jpg', '-o', 'one.jpg', '--manifest', 'one.jpg');
    assert.equal(r.status, 2); assert.match(r.stderr, /name of the new photo/);
    const healing = (s) => { write('heal.yaml', plan.replace('  look:\n', `  heal:\n${s}  look:\n`)); return run('reproduce', 'heal.yaml', 'My photo.jpg', '-o', 'no.jpg').stderr; };
    for (const [s, message] of [
      [spot.replace('30%', '30'), /"at" is a place: across and down/],
      [spot.replace('30%', '900%'), /"at" is a place/],
      [spot.replace(/ +from.*\n/, ''), /"from" is a place/],
      [spot.replace('5%', '20%'), /"size" is a radius from 0\.1% to 15%/],
      [`${spot}      method: magic\n`, /The method is one of: heal, clone/],
      [`${spot}      brush: 1\n`, /A spot has no "brush"/],
      [spot.repeat(101), /at most 100 spots/],
      ['    much: 1\n', /at most 100 spots/],
    ]) assert.match(healing(s), message, s);

    const brush = '    - name: "Face"\n      brush:\n        - size: 8%\n          soft: 50\n          path: "20,30 40.123456789,35"\n        - size: 2.5%\n          soft: 0\n          erase: true\n          path: "-5,50"\n      invert: true\n      look:\n        exposure: 30\n';
    const paint = (s, from = plan, name = 'paint.yaml') => { write(name, from.replace(/( {2}masks:\n[^]*?)?(?= {2}output:\n)/, () => `  masks:\n${s}`)); return run('reproduce', name, 'My photo.jpg', '-o', 'painted.jpg', '--manifest', `done-${name}`); };
    r = paint(brush);
    assert.equal(r.status, 0, r.stderr); assert.ok(read('done-paint.yaml').includes(`  masks:\n${brush}`), read('done-paint.yaml'));
    assert.match(run('reproduce', 'done-paint.yaml', 'My photo.jpg').stdout, /to the last byte/);
    write('moved.yaml', read('done-paint.yaml').replace('20,30', '25,30'));
    assert.match(run('reproduce', 'moved.yaml', 'My photo.jpg').stderr, /Not the same picture/);
    // Hours of painting are longer than any preset can be.
    const long = `          path: "${'12.345678,23.456789 '.repeat(2000).trim()}"\n`, much = brush.replace(/ +path: "20.*\n/, long);
    r = paint(much + much.replace('Face', 'Hair'), plan, 'long.yaml'); assert.equal(r.status, 0, r.stderr);
    for (const [s, message] of [
      [brush.replace('8%', '8'), /"size" is a radius from 0\.01% to 100%/],
      [brush.replace('soft: 50', 'soft: 101'), /"soft" is a number from 0 to 100/],
      [brush.replace('erase: true', 'erase: 1'), /"erase" is true or false/],
      [brush.replace('20,30', '20'), /"path" has 1 to 2000 points/],
      [brush.replace('20,30', '1e3,30'), /"path" has/],
      [brush.replace(/20,30[^"]*/, ''), /"path" has/],
      [brush.replace(/20,30[^"]*/, '1,1 '.repeat(2001)), /"path" has/],
      [brush.replace('soft: 50', 'soft: 50\n          flow: 3'), /A stroke has no "flow"/],
      [brush.replace('      invert', '      radial: { at: [50%, 50%], size: 20% }\n      invert'), /one shape: "linear", "radial" or "brush"/],
      [brush.replace('invert: true', 'invert: 1'), /"invert" is true or false/],
      ['    - name: "a"\n      look: {}\n', /needs a whole shape/],
      [`    - name: "a"\n      brush:\n${'        - { size: 1%, soft: 0, path: "1,1" }\n'.repeat(501)}      look: {}\n`, /at most 500 strokes/],
    ]) assert.match(paint(s, plan, 'bad.yaml').stderr, message, s.slice(0, 200));
    assert.match(paint(brush, plan.replace('process: 2', 'process: 1'), 'bad.yaml').stderr, /"brush" needs "process: 2"/);
    write('file.yaml', file(`process: 2\n${brush.split('\n').slice(1).map((l) => l.slice(6)).join('\n')}`, 'face', 'Mask'));
    assert.match(run('check', 'file.yaml').stdout + run('check', 'file.yaml').stderr, /"brush"/);
    write('early.yaml', plan.replace('process: 2', 'process: 1').replace('  look:\n', `  heal:\n${spot}  look:\n`));
    assert.match(run('reproduce', 'early.yaml', 'My photo.jpg', '-o', 'no.jpg').stderr, /"heal" needs "process: 2"/);

    write('changed.yaml', text.replace('contrast: 33', 'contrast: 34'));
    write('other.yaml', text.replace(/engine: .*/, 'engine: "0.0.1"').replace('contrast: 33', 'contrast: 34'));
    write('formula.yaml', text.replace('contrast: 33', 'contrast: = values.much'));
    write('newer.yaml', text.replace('process: 2', 'process: 3'));
    write('half.yaml', text.replace(/ {4}pixels: .*\n/, ''));
    write('other-half.yaml', text.replace(/ {4}sha256: .*\n(?= {4}pixels)/, ''));
    write('extra.yaml', `${text}  command: rm\n`);
    copyFileSync(join(root, 'rust/crates/cli/tests/app/picture.png'), join(dir, 'x.png'));
    for (const [args, status, message] of [
      [['reproduce', 'changed.yaml', 'My photo.jpg'], 1, /Not the same picture\. Was the manifest changed/],
      [['reproduce', 'other.yaml', 'My photo.jpg'], 1, /made with Pandorabox 0\.0\.1/],
      [['reproduce', 'formula.yaml', 'My photo.jpg'], 1, /formula\.yaml:\d+:\d+/],
      [['reproduce', 'newer.yaml', 'My photo.jpg'], 1, /newer Pandorabox/],
      [['reproduce', 'half.yaml', 'My photo.jpg'], 1, /sha256 of the pixels/],
      [['reproduce', 'other-half.yaml', 'My photo.jpg'], 1, /sha256 of the picture/],
      [['reproduce', 'extra.yaml', 'My photo.jpg'], 1, /no "command"/],
      [['reproduce', 'look.yaml', 'My photo.jpg'], 1, /kind: Edit/],
      [['reproduce', 'edit.yaml', 'x.png'], 1, /not the photo this was made from/],
      [['reproduce', 'gone.yaml', 'x.png'], 2, /Cannot read/],
      [['reproduce', 'edit.yaml'], 2, /Usage/],
      [['reproduce', 'edit.yaml', 'My photo.jpg', '-o', 'My photo.jpg'], 2, /started with/],
      [['apply', 'x.png', 'look.yaml', '-o', 'no.jpg', '--manifest', 'edit.yaml'], 2, /already there/],
      [['apply', 'x.png', 'look.yaml', '-o', 'no.jpg', '--bits', '16'], 2, /Only a PNG/],
      [['apply', 'x.png', 'look.yaml', '-o', 'no.jpg', '--colours', 'cmyk'], 2, /srgb or p3/],
      [['apply', 'x.png', 'look.yaml', '-o', 'no.jpg', '--process', '1'], 2, /needs process 2/],
      [['apply', 'x.png', 'look.yaml', '-o', 'no.jpg', '--long-side', '0'], 2, /from 1 to 65535/],
    ]) { r = run(...args); assert.equal(r.status, status, `${args.join(' ')}\n${r.stderr}`); assert.match(r.stderr, message); }
    assert.ok(!existsSync(join(dir, 'no.jpg')));
    write('old.yaml', file('look:\n  contrast: 5\n'));
    assert.match(run('apply', 'x.png', 'old.yaml', '-o', 'no.png', '--long-side', '50').stderr, /needs "process: 2"/);
    assert.match(run('apply', 'x.png', 'old.yaml', '-o', 'no.png', '--colours', 'p3').stderr, /need "process: 2"/);
    assert.equal(run('apply', 'x.png', 'old.yaml', '-o', 'yes.png', '--colours', 'p3', '--bits', '16', '--process', '2').status, 0);
  } finally { rmSync(dir, { recursive: true }); }
});
