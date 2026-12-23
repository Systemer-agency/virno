#!/usr/bin/env node
// Takes the metadata fixtures of the client tests anew from a live server
// (README.md here): `meta.documentTypes`, `meta.catalogTypes`, `meta.reports`
// and `report.run` of every report of a demo base, rows cut to 40.
//
//   node engine/app/test/support/meta/take.js --ledgerd <build> \
//     [--year 2026] [--out <folder>] [<template> …]
//
// For each demo template (default: demo_trade demo_fop3 demo_it_diia
// demo_production) it starts `ledgerd app` of the build on a fresh data
// folder in the temporary directory, creates the demo base of the year and
// reads it through JSON-RPC; the servers stop at the end. A report runs in the
// first base that runs it; the parameters are those a bookkeeper leaves as
// they are (the first organization, March of the year of the base, the first
// record of a required reference). The files go next to this script unless
// `--out` names another folder.
'use strict';
const { spawn } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');

const ROWS = 40;
const TEMPLATES = ['demo_trade', 'demo_fop3', 'demo_it_diia', 'demo_production'];
const SERVER_PASSWORD = 'take-meta-server';
const USER = { name: 'Тестувальник', password: 'take-meta-user' };

function args(argv) {
  const out = { ledgerd: null, year: 2026, dir: __dirname, templates: [] };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--ledgerd') out.ledgerd = argv[++i];
    else if (a === '--year') out.year = Number(argv[++i]);
    else if (a === '--out') out.dir = path.resolve(argv[++i]);
    else if (a.startsWith('--')) throw new Error(`unknown flag ${a}`);
    else out.templates.push(a);
  }
  if (!out.ledgerd) {
    throw new Error('usage: take.js --ledgerd <build> [--year 2026] [--out <folder>] [<template> …]');
  }
  if (!out.templates.length) out.templates = TEMPLATES;
  return out;
}

/** Starts `ledgerd app` on a fresh data folder: `{child, url, localToken, data}`. */
function start(ledgerd) {
  const data = fs.mkdtempSync(path.join(os.tmpdir(), 'oblik-take-meta-'));
  const child = spawn(
    ledgerd,
    ['app', '--no-browser', '--exit-with-stdin', '--data-dir', data, '--port', '0'],
    {
      stdio: ['pipe', 'pipe', 'inherit'],
      env: { ...process.env, OBLIK_SERVER_ADMIN_PASSWORD: SERVER_PASSWORD },
      windowsHide: true,
    },
  );
  return new Promise((resolve, reject) => {
    let out = '';
    const timer = setTimeout(() => reject(new Error('ledgerd did not say its address in 60 s')), 60000);
    child.on('error', reject);
    child.on('exit', (code) => reject(new Error(`ledgerd exited with code ${code}`)));
    const listen = (chunk) => {
      out += chunk;
      // the line of the desktop client: the address and the token of the local clients
      for (const line of out.split('\n')) {
        let event = null;
        try {
          event = /^\{.*"event"\s*:\s*"listening"/.test(line.trim()) ? JSON.parse(line) : null;
        } catch (_) {
          // the line is not complete yet
        }
        const url = event && String(event.url || '').match(/^http:\/\/127\.0\.0\.1:\d+/);
        if (url) {
          clearTimeout(timer);
          child.removeAllListeners('exit');
          // the rest of the output is not read, only drained
          child.stdout.off('data', listen);
          child.stdout.resume();
          resolve({ child, url: url[0], localToken: event.localToken || null, data });
          return;
        }
      }
    };
    child.stdout.on('data', listen);
  });
}

function stop(server) {
  return new Promise((resolve) => {
    server.child.once('exit', resolve);
    server.child.stdin.end();
    setTimeout(() => server.child.kill(), 10000).unref();
  }).then(() => fs.rmSync(server.data, { recursive: true, force: true }));
}

/** One JSON-RPC call: `{result}` or `{error}` (its message). */
async function rpc(server, method, params) {
  const headers = { 'content-type': 'application/json' };
  if (server.token) headers.authorization = `Bearer ${server.token}`;
  if (server.localToken) headers['x-oblik-local-token'] = server.localToken;
  const response = await fetch(`${server.url}/rpc`, {
    method: 'POST',
    headers,
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params: params || {} }),
  });
  const answer = await response.json();
  return answer.error ? { error: answer.error.message } : { result: answer.result };
}

/** The demo base of `template` for `year`, the server signed in as its creator. */
async function demoBase(server, template, year) {
  const made = await rpc(server, 'infobase.create', {
    name: `Метадані ${template}`,
    template,
    year,
    firstUser: USER,
    serverPassword: SERVER_PASSWORD,
  });
  if (made.error) throw new Error(`infobase.create ${template}: ${made.error}`);
  server.token = made.result.token || null;
  // a demo base filled step by step, as «Нова база» fills it
  let seeding = made.result.seeding;
  while (seeding && !seeding.complete) {
    const next = await rpc(server, 'infobase.demo.extend', { id: made.result.id });
    if (next.error) throw new Error(`infobase.demo.extend ${template}: ${next.error}`);
    seeding = next.result.seeding;
  }
}

async function firstOf(server, type) {
  const r = await rpc(server, 'catalog.list', { type, limit: 1 });
  return r.result && r.result.items.length ? r.result.items[0].id : null;
}

async function paramsOf(server, report, org, year) {
  const p = {};
  for (const x of report.params) {
    if (!x.required) continue;
    switch (x.kind) {
      case 'REF':
        p[x.name] = x.refType === 'organization' ? org : x.refType ? await firstOf(server, x.refType) : null;
        break;
      case 'DATE':
        p[x.name] = x.name === 'from' ? `${year}-03-01` : `${year}-03-31`;
        break;
      case 'PERIOD':
        p[x.name] = `${year}-03`;
        break;
      case 'INT':
        p[x.name] = year;
        break;
      case 'ACCOUNT':
        p[x.name] = '361';
        break;
      case 'ENUM': {
        const q = (x.enumValues || []).find((v) => v.value === 'Q1');
        p[x.name] = q ? q.value : x.enumValues && x.enumValues.length ? x.enumValues[0].value : null;
        break;
      }
      default:
        break;
    }
    if (p[x.name] == null) delete p[x.name];
  }
  return p;
}

async function take({ dir, year }, servers) {
  const write = (file, value) => fs.writeFileSync(path.join(dir, file), JSON.stringify(value));
  const [first] = servers;
  for (const [method, file] of [
    ['meta.documentTypes', 'document_types.json'],
    ['meta.catalogTypes', 'catalog_types.json'],
    ['meta.reports', 'reports.json'],
  ]) {
    const r = await rpc(first, method);
    if (!r.result) throw new Error(`${method}: ${r.error}`);
    write(file, r.result);
  }
  const reports = (await rpc(first, 'meta.reports')).result;
  const runs = [];
  const missing = [];
  for (const report of reports) {
    let done = null;
    let why = '';
    for (const s of servers) {
      const org = await firstOf(s, 'organization');
      const params = await paramsOf(s, report, org, year);
      const r = await rpc(s, 'report.run', { code: report.code, params });
      if (r.result) {
        const result = { ...r.result };
        if (Array.isArray(result.rows)) result.rows = result.rows.slice(0, ROWS);
        done = { code: report.code, params, result };
        break;
      }
      why = r.error;
    }
    if (done) runs.push(done);
    else missing.push(`${report.code}: ${why}`);
  }
  write('reports_run.json', runs);
  process.stdout.write(`reports: ${runs.length} ran, ${missing.length} did not\n${missing.join('\n')}\n`);
}

async function main() {
  const opts = args(process.argv.slice(2));
  const servers = [];
  try {
    for (const template of opts.templates) {
      const server = await start(path.resolve(opts.ledgerd));
      servers.push(server);
      await demoBase(server, template, opts.year);
    }
    await take(opts, servers);
  } finally {
    await Promise.all(servers.map(stop));
  }
}

main().catch((e) => {
  process.stderr.write(`${e.message || e}\n`);
  process.exit(1);
});
