#!/usr/bin/env node
// Packs Homer's browser extension (crates/iliada-control/extension) into the
// signed file that Chrome installs: extension/homer.crx.
//
//   SIGN='openssl dgst -sha256 -sign key.pem' scripts/pack-extension.mjs
//
// SIGN gets what is to be signed on its standard input and gives back the
// signature. Raise the version in manifest.json first: Chrome only takes a
// changed extension with a new version.
import { execSync } from 'node:child_process';
import { createHash, createPublicKey, verify } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { crc32 } from 'node:zlib';

const crate = new URL('../crates/iliada-control/', import.meta.url);
const read = (f) => readFileSync(new URL(f, crate));
const files = { 'manifest.json': 'extension/manifest.json', 'background.js': 'extension/background.js', 'homer.js': 'extension/homer.js', 'page.js': 'src/page.js' };
const manifest = JSON.parse(read('extension/manifest.json'));

const le = (size, ...ns) => Buffer.concat(ns.map((n) => { const b = Buffer.alloc(size); b.writeUIntLE(n, 0, size); return b; }));

// Stored, not compressed, and always the same date: the same files give the
// same archive, and a test can find them in it.
const parts = [], list = [];
let at = 0;
for (const [name, from] of Object.entries(files)) {
  const data = read(from), n = Buffer.from(name);
  const about = Buffer.concat([le(2, 20, 0, 0, 0, 0x21), le(4, crc32(data), data.length, data.length), le(2, n.length, 0)]);
  parts.push(le(4, 0x04034b50), about, n, data);
  list.push(Buffer.concat([le(4, 0x02014b50), le(2, 20), about, le(2, 0, 0, 0), le(4, 0, at), n]));
  at += 4 + about.length + n.length + data.length;
}
const dir = Buffer.concat(list);
const zip = Buffer.concat([...parts, dir, le(4, 0x06054b50), le(2, 0, 0, list.length, list.length), le(4, dir.length, at), le(2, 0)]);

const crx = new URL('extension/homer.crx', crate);
if (existsSync(crx)) {
  const old = readFileSync(crx);
  if (old.subarray(old.length - zip.length).equals(zip)) { console.log('nothing changed'); process.exit(0); }
  if (old.includes(`"version": "${manifest.version}"`)) { console.error(`changed: raise the version (${manifest.version}) in manifest.json first`); process.exit(1); }
}

const varint = (n) => { const b = []; while (n > 127) { b.push((n & 127) | 128); n = Math.floor(n / 128); } return Buffer.from([...b, n]); };
const field = (no, bytes) => Buffer.concat([varint(no * 8 + 2), varint(bytes.length), bytes]);
const key = Buffer.from(manifest.key, 'base64');
const signed = field(1, createHash('sha256').update(key).digest().subarray(0, 16));
const payload = Buffer.concat([Buffer.from('CRX3 SignedData\0'), le(4, signed.length), signed, zip]);
if (!process.env.SIGN) { console.error('set SIGN to the command that signs'); process.exit(2); }
const signature = execSync(process.env.SIGN, { input: payload });
if (!verify('sha256', payload, createPublicKey({ key, format: 'der', type: 'spki' }), signature)) { console.error('signed with another key than the one in manifest.json'); process.exit(1); }
const header = Buffer.concat([field(2, Buffer.concat([field(1, key), field(2, signature)])), field(10000, signed)]);
writeFileSync(crx, Buffer.concat([Buffer.from('Cr24'), le(4, 3, header.length), header, zip]));
console.log(`homer.crx ${manifest.version}`);
