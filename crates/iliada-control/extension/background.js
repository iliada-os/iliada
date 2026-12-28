// Keeps the line to Homer open. He asks, this browser answers; nothing is
// ever sent without a question, and only this computer is spoken to.
import { answer } from './homer.js';

const api = globalThis.browser ?? globalThis.chrome;
let port = null;

function connect() {
  if (port) return;
  const mine = api.runtime.connectNative('org.iliada.homer');
  port = mine;
  mine.onMessage.addListener(async (request) => {
    const reply = await answer(api, request);
    try { mine.postMessage(reply); } catch { /* the line went down meanwhile */ }
  });
  mine.onDisconnect.addListener(() => {
    void api.runtime.lastError;
    if (port === mine) port = null;
  });
}

// Not on Iliada, or Homer is not running yet: tried again now and then.
api.alarms.create('connect', { periodInMinutes: 0.5 });
api.alarms.onAlarm.addListener(connect);
api.runtime.onStartup.addListener(connect);
api.runtime.onInstalled.addListener(connect);
connect();
