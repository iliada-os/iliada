// What Homer can ask this browser. Pages in private windows are never seen
// (the manifest says so too) and passwords are never typed.

const web = (url) => /^https?:\/\//i.test(url || '');

async function tab(api, id) {
  const t = await api.tabs.get(id).catch(() => null);
  if (!t || t.incognito) throw new Error('that tab is not open any more: call browser_tabs');
  if (!web(t.url)) throw new Error('that page belongs to the browser itself: Homer cannot use it');
  return t;
}

async function inPage(api, id, what) {
  await tab(api, id);
  let r;
  try {
    [r] = await api.scripting.executeScript({ target: { tabId: id }, ...what });
  } catch {
    throw new Error('the browser does not let extensions use this page');
  }
  if (r?.error) throw new Error(`the page script failed: ${r.error.message ?? r.error}`);
  if (r?.result?.refused) throw new Error(r.result.refused);
  return r?.result ?? null;
}

const act = (api, r, ...args) => inPage(api, r.tab, { func: onPage, args: [r.do, ...args] });

async function loaded(api, id, wait = 15000) {
  for (const end = Date.now() + wait; Date.now() < end; await new Promise((r) => setTimeout(r, 100))) {
    const t = await api.tabs.get(id);
    if (t.status === 'complete' && t.url && t.url !== 'about:blank') return t;
  }
  return api.tabs.get(id);
}

const brief = (t) => ({ id: t.id, title: t.title || '', url: t.url || t.pendingUrl || '', active: !!t.active });

const can = {
  tabs: async (api) => (await api.tabs.query({})).filter((t) => !t.incognito).map(brief),
  open: async (api, r) => {
    if (!web(r.url)) throw new Error('only http and https addresses');
    return brief(await loaded(api, (await api.tabs.create({ url: r.url, active: true })).id));
  },
  navigate: async (api, r) => {
    if (!web(r.url)) throw new Error('only http and https addresses');
    await tab(api, r.tab);
    await api.tabs.update(r.tab, { url: r.url });
    // The old page still counts as loaded for a moment.
    await new Promise((done) => setTimeout(done, 150));
    return brief(await loaded(api, r.tab));
  },
  close: async (api, r) => { await tab(api, r.tab); await api.tabs.remove(r.tab); return true; },
  read: (api, r) => inPage(api, r.tab, { files: ['page.js'] }),
  element: (api, r) => act(api, r, String(r.element)),
  click: (api, r) => act(api, r, String(r.element)),
  fill: (api, r) => act(api, r, String(r.element), String(r.text)),
  type: (api, r) => act(api, r, String(r.text)),
  key: (api, r) => act(api, r, String(r.keys)),
  in_form: (api, r) => act(api, r),
};

export async function answer(api, request) {
  const id = request?.id;
  try {
    if (!Object.hasOwn(can, request.do)) throw new Error(`this extension cannot ${request.do}: update it`);
    return { id, value: await can[request.do](api, request) };
  } catch (e) {
    return { id, error: String(e?.message ?? e) };
  }
}

// Runs inside the page, so it can use nothing from outside itself.
export function onPage(what, a, b) {
  const docs = [document];
  for (const f of document.querySelectorAll('iframe')) {
    try { if (f.contentDocument) docs.push(f.contentDocument); } catch { /* another site's */ }
  }
  const find = (id) => {
    for (const d of docs) {
      const el = d.querySelector(`[data-homer-id="${CSS.escape(id)}"]`);
      if (el) return el;
    }
    return null;
  };
  let focus = document.activeElement;
  try { if (focus?.contentDocument) focus = focus.contentDocument.activeElement; } catch { /* another site's */ }
  const gone = { refused: 'that element is not on the page any more: read the page again' };
  const noPassword = { refused: 'Homer does not type passwords: ask the person to type it themselves' };
  const field = (el) => el && ['INPUT', 'TEXTAREA'].includes(el.tagName);

  const put = (el, text, all) => {
    el.focus();
    const doc = el.ownerDocument, win = doc.defaultView;
    if (field(el)) {
      const from = all ? 0 : (el.selectionStart ?? el.value.length), to = all ? el.value.length : (el.selectionEnd ?? from);
      const value = el.value.slice(0, from) + text + el.value.slice(to);
      // Past the page's own setter, or frameworks do not see the change.
      const proto = el.tagName === 'INPUT' ? win.HTMLInputElement : win.HTMLTextAreaElement;
      Object.getOwnPropertyDescriptor(proto.prototype, 'value').set.call(el, value);
      try { el.setSelectionRange(from + text.length, from + text.length); } catch { /* a number or a date */ }
      el.dispatchEvent(new win.InputEvent('input', { bubbles: true, inputType: 'insertText', data: text }));
      el.dispatchEvent(new win.Event('change', { bubbles: true }));
    } else {
      if (all) doc.execCommand('selectAll');
      doc.execCommand('insertText', false, text);
    }
  };

  switch (what) {
    case 'element': {
      const el = find(a);
      if (!el) return gone;
      const says = [...new Set([el.getAttribute('aria-label'), el.innerText, el.type === 'password' ? '' : el.value, el.getAttribute('title')]
        .map((t) => (typeof t === 'string' ? t : '').replace(/\s+/g, ' ').trim()).filter(Boolean))].join(' | ').slice(0, 400);
      const label = (el.getAttribute('aria-label') || el.innerText || el.value || el.getAttribute('title') ||
        el.getAttribute('placeholder') || '').replace(/\s+/g, ' ').trim().slice(0, 120);
      return {
        tag: el.tagName.toLowerCase(), type: el.type || '', label: el.type === 'password' ? '' : label,
        // All it says about itself: a page can name a button one way and show another.
        says, site: location.hostname, button: el.tagName === 'BUTTON' || el.getAttribute('role') === 'button',
        password: el.type === 'password', form: el.form ? (el.form.method || 'get').toLowerCase() : '',
        submits: !!el.form && (el.type === 'submit' || (el.tagName === 'BUTTON' && !el.getAttribute('type'))),
      };
    }
    case 'click': {
      const el = find(a);
      if (!el) return gone;
      el.scrollIntoView({ block: 'center', inline: 'center' });
      const r = el.getBoundingClientRect(), win = el.ownerDocument.defaultView;
      const at = { bubbles: true, cancelable: true, composed: true, view: win, button: 0,
        clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 };
      el.dispatchEvent(new win.PointerEvent('pointerdown', { ...at, buttons: 1, isPrimary: true }));
      el.dispatchEvent(new win.MouseEvent('mousedown', { ...at, buttons: 1 }));
      el.focus?.();
      el.dispatchEvent(new win.PointerEvent('pointerup', { ...at, isPrimary: true }));
      el.dispatchEvent(new win.MouseEvent('mouseup', at));
      el.click();
      return true;
    }
    case 'fill': {
      const el = find(a);
      if (!el) return gone;
      if (el.type === 'password') return noPassword;
      el.scrollIntoView({ block: 'center' });
      if (el.tagName === 'SELECT') {
        const before = el.selectedOptions[0]?.text ?? '';
        const o = [...el.options].find((x) => x.text.trim() === b.trim() || x.value === b);
        if (!o) return { refused: `there is no choice called ${b}; there are: ${[...el.options].map((x) => x.text.trim()).slice(0, 40).join(', ')}` };
        el.value = o.value;
        el.dispatchEvent(new el.ownerDocument.defaultView.Event('change', { bubbles: true }));
        return before;
      }
      const before = field(el) ? el.value : el.innerText;
      put(el, b, true);
      return before || '';
    }
    case 'type':
      if (!focus || !(field(focus) || focus.isContentEditable)) return { refused: 'nothing on the page takes text now: click a field first' };
      if (focus.type === 'password') return noPassword;
      put(focus, a, false);
      return true;
    case 'in_form':
      // Whatever has the focus gets the Enter: a form is sent, a chat box
      // sends its message, a button is pressed.
      return !!focus && focus !== focus.ownerDocument.body;
    case 'key': {
      if (!focus) focus = document.body;
      if (a !== 'Enter' && a !== 'Escape') return { refused: 'in this browser Homer can press only Enter and Escape: use click, fill or type' };
      const key = { key: a, code: a, keyCode: a === 'Enter' ? 13 : 27, which: a === 'Enter' ? 13 : 27, bubbles: true, cancelable: true, composed: true };
      const win = focus.ownerDocument.defaultView;
      const goesOn = focus.dispatchEvent(new win.KeyboardEvent('keydown', key));
      if (a === 'Enter' && goesOn) {
        // What the browser itself does for a real key.
        if (focus.tagName === 'INPUT' && focus.form) focus.form.requestSubmit();
        else if (focus.tagName === 'TEXTAREA') put(focus, '\n', false);
        else if (focus.isContentEditable) focus.ownerDocument.execCommand('insertParagraph');
        else if (['A', 'BUTTON'].includes(focus.tagName)) focus.click();
      }
      focus.dispatchEvent(new win.KeyboardEvent('keyup', key));
      return true;
    }
  }
  return { refused: `cannot ${what}` };
}
