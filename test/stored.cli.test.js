// Manifests stored in the photos themselves. test/stored: made by the web app's own code
// (version 0.10.0, with the names of 0.18.0) from phone.jpg, to see that the command reads what the app writes.
import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { crc32 } from 'node:zlib';
import { file } from './kit.js';
import { bin, root } from './made.mjs';

const phone = join(root, 'rust/crates/cli/tests/app/phone.jpg'), stored = (f) => join(root, 'test/stored', f);

test('manifests stored in photos', () => {
  const dir = mkdtempSync(join(tmpdir(), 'aureliano-')), run = (...args) => spawnSync(bin, args, { cwd: dir, encoding: 'utf8' });
  const bytes = (f) => readFileSync(join(dir, f)), same = (a, b) => assert.ok(bytes(a).equals(bytes(b)), `${a} and ${b}`), write = (f, t) => writeFileSync(join(dir, f), t);
  const ok = (...args) => { const r = run(...args); assert.equal(r.status, 0, `${args.join(' ')}\n${r.stderr}`); return r.stdout; };
  const no = (status, message, ...args) => { const r = run(...args); assert.equal(r.status, status, `${args.join(' ')}\n${r.stdout}${r.stderr}`); assert.match(r.stderr, message); };
  try {
    copyFileSync(phone, join(dir, 'p.jpg'));
    write('look.yaml', file('process: 2\nlook:\n  contrast: 20\n', 'look'));
    // Photos from the app: each says how to make the picture, not what came out.
    for (const f of ['app.jpg', 'app.png', 'app.webp', 'app.tif']) {
      assert.match(ok('check', stored(f)), /its manifest is fine\. The original photo is Phone é & <1>\.jpg/);
      no(2, /nothing to compare with/, 'reproduce', stored(f), 'p.jpg');
      assert.match(ok('reproduce', stored(f), 'p.jpg', '-o', `${f}.${f === 'app.png' || f === 'app.tif' ? 'png' : 'jpg'}`), /Made\. There was nothing to compare it with/);
    }
    // With what came out in it.
    ok('reproduce', stored('app.jpg'), 'p.jpg', '-o', 'full.jpg', '--store-manifest');
    assert.match(ok('reproduce', 'full.jpg', 'p.jpg'), /The same picture, and the same file but for the manifest in it/);

    for (const ext of ['jpg', 'png']) for (const keep of ['nothing', 'all']) {
      const as = (n) => `${n}-${keep}.${ext}`, how = ['p.jpg', 'look.yaml', '--long-side', '100', '--keep', keep];
      ok('apply', ...how, '-o', as('bare'));
      ok('apply', ...how, '-o', as('new'), '--store-manifest', '--manifest', `${ext}-${keep}.yaml`);
      assert.ok(bytes(as('new')).length > bytes(as('bare')).length && bytes(as('new')).includes('kind: Edit') && !bytes(as('bare')).includes('kind: Edit'));
      assert.match(ok('reproduce', as('new'), 'p.jpg', '-o', as('again')), /same file but for the manifest/); same(as('again'), as('bare'));
      assert.match(ok('reproduce', as('new'), 'p.jpg', '-o', as('whole'), '--store-manifest'), /The same file, to the last byte/); same(as('whole'), as('new'));
      // The one beside it is about the whole file.
      const beside = `${ext}-${keep}.yaml`;
      assert.match(ok('reproduce', beside, 'p.jpg', '-o', as('beside'), '--store-manifest'), /The same file, to the last byte/); same(as('beside'), as('new'));
      assert.match(ok('reproduce', beside, 'p.jpg'), /pixel for pixel\. The file around it differs/);
      ok('check', as('new'));
      assert.match(ok('apply', as('new'), 'look.yaml', '-o', as('twice')), /x/); // a photo like any other
      assert.ok(!bytes(as('twice')).includes('kind: Edit'), 'it is about the picture before');
    }
    // The exposure is only in it when the photo keeps its details.
    write('two.yaml', file('jobs:\n  a: { use: [look.yaml] }\noutputs:\n  bare: { from: a }\n  kept: { from: a, keep: no-location }\n', 'two', 'Pipeline'));
    mkdirSync(join(dir, 'iso'));
    ok('run', 'two.yaml', 'p.jpg', '-o', 'iso', '--photo', 'iso=800', '--store-manifest', '--manifests');
    for (const [f, there] of [['p-bare.yaml', true], ['p-bare.jpg', false], ['p-kept.jpg', true]]) assert.equal(bytes(`iso/${f}`).includes('iso: 800'), there, f);
    assert.match(ok('reproduce', 'iso/p-bare.yaml', 'p.jpg', '-o', 'iso.jpg', '--store-manifest'), /to the last byte/); same('iso.jpg', 'iso/p-bare.jpg');

    // Every picture of a pipeline holds its own jobs.
    write('pipe.yaml', file('jobs:\n  base: { use: [look.yaml] }\n  end: { from: base, use: [look.yaml] }\noutputs:\n  one: { from: base }\n  two: { from: end, format: png, longSide: 90 }\n', 'pipe', 'Pipeline'));
    for (const d of ['plain', 'held', 'both']) mkdirSync(join(dir, d));
    ok('run', 'pipe.yaml', 'p.jpg', '-o', 'plain'); ok('run', 'pipe.yaml', 'p.jpg', '-o', 'held', '--store-manifest'); ok('run', 'pipe.yaml', 'p.jpg', '-o', 'both', '--store-manifest', '--manifests');
    for (const f of ['p-one.jpg', 'p-two.png']) {
      same(`held/${f}`, `both/${f}`); assert.ok(!existsSync(join(dir, 'held', f.replace(/\..*/, '.yaml'))));
      assert.ok(bytes(`held/${f}`).includes('jobs:'));
      ok('reproduce', `held/${f}`, 'p.jpg', '-o', `x-${f}`); same(`x-${f}`, `plain/${f}`);
      ok('reproduce', `held/${f}`, 'p.jpg', '-o', `y-${f}`, '--store-manifest'); same(`y-${f}`, `held/${f}`);
      assert.match(ok('reproduce', `both/${f.replace(/\..*/, '.yaml')}`, 'p.jpg', '-o', `z-${f}`, '--store-manifest'), /to the last byte/); same(`z-${f}`, `held/${f}`);
    }

    // Mistakes.
    no(1, /holds no manifest\. The first file is the finished photo, the second the original/, 'reproduce', 'p.jpg', 'new-all.jpg');
    no(1, /not the photo this was made from/, 'reproduce', 'new-all.jpg', 'new-all.jpg');
    no(1, /p\.jpg: this photo holds no manifest/, 'check', 'p.jpg', 'new-all.jpg');
    no(2, /new-all\.jpg is a photo, not an Aureliano file.*aureliano reproduce/, 'values', 'new-all.jpg');
    no(2, /is a photo, not an Aureliano file/, 'apply', 'p.jpg', 'new-all.jpg', '-o', 'no.jpg');
    no(2, /started with/, 'reproduce', 'new-all.jpg', 'p.jpg', '-o', 'new-all.jpg');
    no(2, /where the photo with the manifest goes/, 'reproduce', 'new-all.jpg', 'p.jpg', '--store-manifest');
    no(2, /Unknown option/, 'render', 'look.yaml', '--store-manifest');
    // Changed by hand: the sums in it no longer fit; and a manifest that is none.
    const changed = Buffer.from(bytes('new-all.jpg').toString('latin1').replace('contrast: 20', 'contrast: 21'), 'latin1'); write('changed.jpg', changed);
    no(1, /Not the same picture\. Was the manifest changed/, 'reproduce', 'changed.jpg', 'p.jpg');
    write('wrong.jpg', Buffer.from(changed.toString('latin1').replace('contrast: 21', 'contrast: rm'), 'latin1'));
    no(1, /wrong\.jpg:\d+:\d+/, 'reproduce', 'wrong.jpg', 'p.jpg'); no(1, /wrong\.jpg:\d+:\d+/, 'check', 'wrong.jpg');
    assert.ok(!existsSync(join(dir, 'no.jpg')));
  } finally { rmSync(dir, { recursive: true }); }
});

// Before 0.18.0 the manifest in a photo had another name. It is not read any more, but whoever
// takes the metadata out of a photo has to be rid of it too: it names files and settings.
test('a manifest of before 0.18.0 does not stay in a new photo', () => {
  const dir = mkdtempSync(join(tmpdir(), 'aureliano-')), run = (...args) => spawnSync(bin, args, { cwd: dir, encoding: 'utf8' });
  const old = '<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:pandora="https://pandora.spelvia.com/ns/manifest/1.0/"><pandora:Manifest>apiVersion: pandora/v1\nkind: Edit\nmetadata:\n  name: secret\n</pandora:Manifest></rdf:Description></rdf:RDF></x:xmpmeta>';
  const be = (n, size) => { const b = Buffer.alloc(size); b.writeUIntBE(n, 0, size); return b; };
  const segment = Buffer.from(`http://ns.adobe.com/xap/1.0/\0${old}`), chunk = Buffer.from(`iTXtXML:com.adobe.xmp\0\0\0\0\0${old}`);
  const put = (b, at, ...parts) => Buffer.concat([b.subarray(0, at), ...parts, b.subarray(at)]);
  try {
    writeFileSync(join(dir, 'look.yaml'), file('process: 2\nlook:\n  contrast: 20\n', 'look'));
    writeFileSync(join(dir, 'old.jpg'), put(readFileSync(phone), 2, be(0xffe1, 2), be(segment.length + 2, 2), segment));
    writeFileSync(join(dir, 'old.png'), put(readFileSync(join(root, 'rust/crates/cli/tests/app/picture.png')), 33, be(chunk.length - 4, 4), chunk, be(crc32(chunk), 4)));
    for (const from of ['old.jpg', 'old.png']) {
      const none = run('check', from);
      assert.equal(none.status, 1); assert.match(none.stderr, /holds no manifest/);
      for (const ext of ['jpg', 'png']) for (const keep of ['nothing', 'no-location', 'all']) for (const store of [[], ['--store-manifest']]) {
        const to = `${from}-${keep}-${store.length}.${ext}`, r = run('apply', from, 'look.yaml', '-o', to, '--keep', keep, ...store);
        assert.equal(r.status, 0, r.stderr);
        const text = readFileSync(join(dir, to)).toString('latin1');
        assert.ok(!/pandora|secret/i.test(text), to);
        assert.equal(text.split('ns.adobe.com/xap/1.0/').length + text.split('XML:com.adobe.xmp').length - 2, store.length, `${to}: only the new one, when asked for`);
      }
    }
  } finally { rmSync(dir, { recursive: true }); }
});
