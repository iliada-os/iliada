// node --test crates/iliada-control/extension/homer.test.mjs
import test from 'node:test';
import assert from 'node:assert/strict';
import { answer } from './homer.js';

function browser(run = () => [{ result: true }]) {
  const tabs = new Map([
    [1, { id: 1, title: 'Mail', url: 'https://mail.example/', status: 'complete', active: true }],
    [2, { id: 2, title: 'Secret', url: 'https://secret.example/', status: 'complete', incognito: true }],
    [3, { id: 3, title: 'Settings', url: 'chrome://settings/', status: 'complete' }],
  ]);
  const ran = [];
  return { ran, tabs: {
    query: async () => [...tabs.values()],
    get: async (id) => tabs.get(id) ?? Promise.reject(new Error('No tab')),
    create: async ({ url }) => { const t = { id: 9, url, title: 'New', status: 'complete' }; tabs.set(9, t); return t; },
    update: async (id, { url }) => { tabs.get(id).url = url; },
    remove: async (id) => { tabs.delete(id); },
  }, scripting: { executeScript: async (x) => { ran.push(x); return run(x); } } };
}

test('private windows are never seen or used', async () => {
  const b = browser();
  const list = await answer(b, { id: 1, do: 'tabs' });
  assert.deepEqual(list.value.map((t) => t.title), ['Mail', 'Settings']);
  for (const what of ['read', 'click', 'fill', 'type', 'key', 'close', 'navigate', 'element', 'in_form'])
    assert.match((await answer(b, { id: 2, do: what, tab: 2, url: 'https://x.example' })).error, /not open/, what);
  assert.equal(b.ran.length, 0);
});

test('the browser\'s own pages and other kinds of address are refused', async () => {
  const b = browser();
  assert.match((await answer(b, { id: 1, do: 'read', tab: 3 })).error, /browser itself/);
  for (const url of ['javascript:alert(1)', 'file:///etc/passwd', 'chrome://settings', undefined]) {
    assert.match((await answer(b, { id: 1, do: 'open', url })).error, /http/);
    assert.match((await answer(b, { id: 1, do: 'navigate', tab: 1, url })).error, /http/);
  }
});

test('every question gets an answer with its number', async () => {
  const b = browser();
  assert.deepEqual(await answer(b, { id: 7, do: 'open', url: 'https://a.example/' }),
    { id: 7, value: { id: 9, title: 'New', url: 'https://a.example/', active: false } });
  assert.match((await answer(b, { id: 8, do: 'constructor' })).error, /cannot/);
  assert.match((await answer(b, { id: 8, do: 'cookies' })).error, /update it/);
  const refused = browser(() => [{ result: { refused: 'read it again' } }]);
  assert.deepEqual(await answer(refused, { id: 9, do: 'click', tab: 1, element: 4 }), { id: 9, error: 'read it again' });
  const store = browser(() => { throw new Error('cannot be scripted'); });
  assert.match((await answer(store, { id: 9, do: 'read', tab: 1 })).error, /does not let/);
});
