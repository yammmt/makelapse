import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';

function setup() {
  const html = readFileSync('ui/index.html', 'utf8');
  const elements = {};
  for (const [, tag, id] of html.matchAll(/<([^>]*?id="([^"]+)"[^>]*)>/g)) {
    elements[id] = { checked: tag.includes('checked'), disabled: tag.includes('disabled') };
  }
  const listeners = {};
  const listen = (name, callback) => { listeners[name] = callback; };
  const calls = [];
  const invoke = async (command, args) => {
    calls.push([command, args]);
    if (command === 'choose') return '/test/01';
    if (command === 'inspect') return {
      count: 200, output: '/test/01.mov', original: [4024, 6048], hd: [1080, 1624], gps: true,
    };
    if (command === 'save_as') return '/test/new.mov';
    if (command === 'create') listeners.frames({payload: 200});
  };
  const fps = { value: '30' };
  runInNewContext(readFileSync('ui/app.js', 'utf8'), {
    window: { __TAURI__: {
      core: { invoke }, event: { listen }, webview: { getCurrentWebview: () => ({ listen }) }
    } },
    document: { getElementById: id => elements[id], querySelector: () => fps },
  });
  return { elements, calls, fps };
}

test('folder selection, metadata defaults and completion', async () => {
  const { elements, calls } = setup();
  await elements.folder.onclick();
  assert.match(elements.summary.textContent, /1080 × 1624.*6.67 秒/);
  await elements.create.onclick();
  const [name, args] = calls.at(-1);
  assert.equal(name, 'create');
  assert.equal(args.dest, '/test/01.mov');
  assert.equal(args.settings.metadata, true);
  assert.equal(args.settings.gps, false);
  assert.equal(elements.play.hidden, false);
  assert.equal(elements.finder.hidden, false);
});

test('resolution, frame rate and custom destination reach the encoder', async () => {
  const { elements, calls, fps } = setup();
  await elements.folder.onclick();
  elements.original.checked = true;
  fps.value = '60';
  elements.options.onchange();
  assert.match(elements.summary.textContent, /4024 × 6048.*3.33 秒/);
  await elements.save.onclick();
  await elements.create.onclick();
  const [, args] = calls.at(-1);
  assert.equal(args.dest, '/test/new.mov');
  assert.equal(args.settings.original, true);
  assert.equal(args.settings.fps, 60);
});
