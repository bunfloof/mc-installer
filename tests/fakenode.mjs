// fake wings for the THROWAWAY panel's tests only. speaks wings' msgpack api for the calls we make and acts on REAL folders under DATA (default /data/<server uuid>), following wings 1.2.11. doesn't run containers: installs get saved to DATA/_installs/<uuid>.json, rig.py runs them in the sandbox and then hits /_test/finish. test hooks live under /_test/ and speak json
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';

const DATA = process.env.DATA ?? '/data';
const PANEL = process.env.PANEL ?? 'http://web:8000';
const PORT = Number(process.env.PORT ?? 8080);
fs.mkdirSync(path.join(DATA, '_installs'), { recursive: true });

// msgpack
function enc(v) {
  if (v === null || v === undefined) return Buffer.from([0xc0]);
  if (typeof v === 'boolean') return Buffer.from([v ? 0xc3 : 0xc2]);
  if (typeof v === 'bigint') v = Number(v);
  if (typeof v === 'number') {
    if (Number.isInteger(v)) {
      if (v >= 0 && v < 128) return Buffer.from([v]);
      if (v < 0 && v >= -32) return Buffer.from([0x100 + v]);
      const b = Buffer.alloc(9);
      if (v >= 0) {
        b[0] = 0xcf;
        b.writeBigUInt64BE(BigInt(v), 1);
      } else {
        b[0] = 0xd3;
        b.writeBigInt64BE(BigInt(v), 1);
      }
      return b;
    }
    const b = Buffer.alloc(9);
    b[0] = 0xcb;
    b.writeDoubleBE(v, 1);
    return b;
  }
  if (typeof v === 'string') {
    const s = Buffer.from(v, 'utf8');
    let head;
    if (s.length < 32) head = Buffer.from([0xa0 | s.length]);
    else if (s.length < 256) head = Buffer.from([0xd9, s.length]);
    else if (s.length < 65536) head = Buffer.from([0xda, s.length >> 8, s.length & 255]);
    else {
      head = Buffer.alloc(5);
      head[0] = 0xdb;
      head.writeUInt32BE(s.length, 1);
    }
    return Buffer.concat([head, s]);
  }
  if (Array.isArray(v)) {
    let head;
    if (v.length < 16) head = Buffer.from([0x90 | v.length]);
    else if (v.length < 65536) head = Buffer.from([0xdc, v.length >> 8, v.length & 255]);
    else {
      head = Buffer.alloc(5);
      head[0] = 0xdd;
      head.writeUInt32BE(v.length, 1);
    }
    return Buffer.concat([head, ...v.map(enc)]);
  }
  const keys = Object.keys(v);
  let head;
  if (keys.length < 16) head = Buffer.from([0x80 | keys.length]);
  else head = Buffer.from([0xde, keys.length >> 8, keys.length & 255]);
  return Buffer.concat([head, ...keys.flatMap((k) => [enc(k), enc(v[k])])]);
}

function dec(buf) {
  let at = 0;
  const str = (n) => {
    const s = buf.toString('utf8', at, at + n);
    at += n;
    return s;
  };
  const arr = (n) => Array.from({ length: n }, () => one());
  const map = (n) => {
    const o = {};
    for (let i = 0; i < n; i++) {
      const k = one();
      o[k] = one();
    }
    return o;
  };
  const u = (n) => {
    const v = n === 8 ? Number(buf.readBigUInt64BE(at)) : buf.readUIntBE(at, n);
    at += n;
    return v;
  };
  const s = (n) => {
    const v = n === 8 ? Number(buf.readBigInt64BE(at)) : buf.readIntBE(at, n);
    at += n;
    return v;
  };
  function one() {
    const b = buf[at++];
    if (b < 0x80) return b;
    if (b < 0x90) return map(b & 15);
    if (b < 0xa0) return arr(b & 15);
    if (b < 0xc0) return str(b & 31);
    if (b >= 0xe0) return b - 0x100;
    switch (b) {
      case 0xc0:
        return null;
      case 0xc2:
        return false;
      case 0xc3:
        return true;
      case 0xc4:
      case 0xc5:
      case 0xc6: {
        const n = u(1 << (b - 0xc4));
        const v = buf.subarray(at, at + n);
        at += n;
        return v;
      }
      case 0xca: {
        const v = buf.readFloatBE(at);
        at += 4;
        return v;
      }
      case 0xcb: {
        const v = buf.readDoubleBE(at);
        at += 8;
        return v;
      }
      case 0xcc:
        return u(1);
      case 0xcd:
        return u(2);
      case 0xce:
        return u(4);
      case 0xcf:
        return u(8);
      case 0xd0:
        return s(1);
      case 0xd1:
        return s(2);
      case 0xd2:
        return s(4);
      case 0xd3:
        return s(8);
      case 0xd9:
        return str(u(1));
      case 0xda:
        return str(u(2));
      case 0xdb:
        return str(u(4));
      case 0xdc:
        return arr(u(2));
      case 0xdd:
        return arr(u(4));
      case 0xde:
        return map(u(2));
      case 0xdf:
        return map(u(4));
      default:
        throw new Error(`msgpack: unknown byte 0x${b.toString(16)}`);
    }
  }
  return one();
}

// servers and their folders
const servers = new Map(); // uuid -> { state, trash, suspended, stopDelay, refuseTrash }
const state = { token: null, log: [], down: false, installs: 0 };

function server(uuid) {
  if (!servers.has(uuid)) servers.set(uuid, { state: 'offline', trash: true, suspended: false, stopDelay: 0, refuseTrash: [] });
  fs.mkdirSync(root(uuid), { recursive: true });
  return servers.get(uuid);
}
const root = (uuid) => path.join(DATA, uuid);

function inside(uuid, ...parts) { // path inside the server folder, null if it'd leave it
  const base = root(uuid);
  const full = path.resolve(base, ...parts.map((part) => String(part).replace(/^\/+/, '')));
  return full === base || full.startsWith(base + path.sep) ? full : null;
}

function sizeOf(full) {
  const info = fs.lstatSync(full);
  if (!info.isDirectory()) return info.size;
  let total = 0;
  for (const name of fs.readdirSync(full)) total += sizeOf(path.join(full, name));
  return total;
}

function entryOf(full, name) {
  const info = fs.lstatSync(full);
  const directory = info.isDirectory();
  const bits = (info.mode & 0o777).toString(8);
  const size = sizeOf(full);
  return {
    name,
    mode: (directory ? 'd' : '-') + 'rwxr-xr-x',
    mode_bits: bits,
    size,
    size_physical: size,
    editable: !directory && size < 4 * 1024 * 1024,
    inner_editable: false,
    directory,
    file: info.isFile(),
    symlink: info.isSymbolicLink(),
    virtual: false,
    mime: directory ? 'inode/directory' : 'application/octet-stream',
    created: info.birthtime.toISOString(),
    modified: info.mtime.toISOString(),
  };
}

const trashDir = (uuid) => path.join(root(uuid), '.trash'); // trash layout: DATA/<uuid>/.trash/<entry uuid>/{meta.json,item}
function trashEntries(uuid) {
  const dir = trashDir(uuid);
  if (!fs.existsSync(dir)) return [];
  return fs
    .readdirSync(dir)
    .map((id) => {
      try {
        return JSON.parse(fs.readFileSync(path.join(dir, id, 'meta.json'), 'utf8'));
      } catch {
        return null;
      }
    })
    .filter(Boolean)
    .sort((a, b) => (a.deleted < b.deleted ? 1 : -1));
}

function usage(uuid) {
  const one = server(uuid);
  let disk = 0;
  let trash = 0;
  for (const name of fs.readdirSync(root(uuid))) {
    const bytes = sizeOf(path.join(root(uuid), name));
    if (name === '.trash') trash += bytes;
    else disk += bytes;
  }
  return {
    memory_bytes: one.state === 'running' ? 1_300_000_000 : 0,
    memory_limit_bytes: 4_294_967_296,
    disk_bytes: disk,
    trash_bytes: trash,
    state: one.state,
    network: { rx_bytes: 0, rx_packets: 0, tx_bytes: 0, tx_packets: 0 },
    cpu_absolute: one.state === 'running' ? 12.5 : 0,
    cpu_limit_absolute: 400,
    uptime: one.state === 'running' ? 3_600_000 : 0,
  };
}

function configuration(uuid) {
  return {
    uuid,
    start_on_completion: null,
    meta: { name: 'test', description: '' },
    suspended: server(uuid).suspended,
    invocation: 'java -jar server.jar',
    skip_egg_scripts: false,
    entrypoint: null,
    environment: {},
    labels: {},
    backups: [],
    database_backups: [],
    schedules: [],
    allocations: { force_outgoing_ip: false, default: null, mappings: {} },
    build: {
      memory_limit: 4096,
      overhead_memory: 0,
      swap: 0,
      io_weight: null,
      cpu_limit: 400,
      disk_space: 20480,
      threads: null,
      oom_disabled: false,
      bandwidth: { upload: 0, download: 0 },
    },
    mounts: [],
    devices: [],
    firewall: [],
    egg: { id: '00000000-0000-0000-0000-000000000000', file_denylist: [] },
    container: {
      image: 'ghcr.io/pterodactyl/yolks:java_21',
      timezone: null,
      hugepages_passthrough_enabled: false,
      kvm_passthrough_enabled: false,
      seccomp: { remove_allowed: [] },
    },
    auto_kill: { enabled: false, seconds: 0 },
    auto_start_behavior: 'unless_stopped',
    features: { startup_cpu_boost: null, runtime_cpu_boost: null },
    trash: server(uuid).trash ? { retention: 604800, usage_threshold: null } : null,
  };
}

function body(req) {
  return new Promise((resolve) => {
    const chunks = [];
    req.on('data', (c) => chunks.push(c));
    req.on('end', () => resolve(Buffer.concat(chunks)));
  });
}

const UUID = '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}';

async function hook(name, input) {
  switch (name) {
    case 'token':
      state.token = input.token;
      return {};
    case 'down':
      state.down = !!input.down;
      return {};
    case 'server': {
      Object.assign(server(input.uuid), Object.fromEntries(Object.entries(input).filter(([k]) => k !== 'uuid'))); // change what a server is like: { uuid, state?, trash?, stopDelay?, refuseTrash? }
      return { server: servers.get(input.uuid) };
    }
    case 'log': {
      const out = { log: state.log };
      if (input.clear) state.log = [];
      return out;
    }
    case 'trash':
      return { entries: trashEntries(input.uuid) };
    case 'install': {
      const file = path.join(DATA, '_installs', `${input.uuid}.json`); // the install the panel last asked for on this server, or null
      return { install: fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, 'utf8')) : null };
    }
    case 'finish': {
      const file = path.join(DATA, '_installs', `${input.uuid}.json`); // report an install's result to the panel like wings does
      const install = fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, 'utf8')) : null;
      const res = await fetch(`${PANEL}/api/remote/servers/${input.uuid}/install`, {
        method: 'POST',
        headers: { Authorization: `Bearer ${state.token}`, 'Content-Type': 'application/json', Accept: 'application/json' },
        body: JSON.stringify({ successful: !!input.successful }),
      });
      fs.rmSync(file, { force: true });
      if (input.successful && install?.start_on_completion) server(input.uuid).state = 'running';
      return { status: res.status, text: (await res.text()).slice(0, 300) };
    }
    default:
      return { error: `unknown hook ${name}` };
  }
}

http
  .createServer(async (req, res) => {
    const url = new URL(req.url, 'http://x');
    const raw = await body(req);

    if (url.pathname.startsWith('/_test/')) {
      let out;
      try {
        out = await hook(url.pathname.slice(7), raw.length ? JSON.parse(raw.toString('utf8')) : {});
      } catch (error) {
        out = { error: String(error?.stack ?? error) };
      }
      res.writeHead(200, { 'Content-Type': 'application/json' });
      return res.end(JSON.stringify(out));
    }

    const send = (status, value) => {
      res.writeHead(status, { 'Content-Type': 'application/msgpack', Connection: 'close' });
      res.end(enc(value));
    };
    const fail = (status, error) => send(status, { error });

    state.log.push(`${req.method} ${url.pathname}`);
    if (state.down) {
      res.writeHead(503);
      return res.end();
    }

    let input = {};
    if (raw.length) {
      try {
        input = dec(raw);
      } catch (error) {
        return fail(400, `bad msgpack: ${error.message}`);
      }
    }

    try {
      if (req.method === 'POST' && url.pathname === '/api/servers') { // the node's servers
        if (input.uuid) server(input.uuid);
        return send(200, {});
      }
      if (req.method === 'GET' && url.pathname === '/api/servers/utilization') {
        return send(200, Object.fromEntries([...servers.keys()].map((uuid) => [uuid, usage(uuid)])));
      }
      if (req.method === 'GET' && url.pathname === '/api/system') {
        return send(200, {});
      }

      const m = url.pathname.match(new RegExp(`^/api/servers/(${UUID})(/.*)?$`));
      if (!m) return send(200, {});
      const uuid = m[1];
      const rest = m[2] ?? '';
      const one = server(uuid);

      if (rest === '' && req.method === 'GET') {
        return send(200, { state: one.state, is_suspended: one.suspended, utilization: usage(uuid), configuration: configuration(uuid) });
      }
      if (rest === '' && req.method === 'DELETE') {
        servers.delete(uuid);
        fs.rmSync(root(uuid), { recursive: true, force: true });
        return send(200, {});
      }
      if (rest === '/sync') return send(200, {});

      if (rest === '/power' && req.method === 'POST') {
        const action = input.action;
        if (action === 'start' || action === 'restart') one.state = 'running';
        else if (action === 'kill') one.state = 'offline';
        else if (action === 'stop') {
          if (one.stopDelay > 0 && one.state !== 'offline') {
            one.state = 'stopping';
            setTimeout(() => {
              if (one.state === 'stopping') one.state = 'offline';
            }, one.stopDelay * 1000);
          } else one.state = 'offline';
        }
        return send(202, {});
      }

      if (rest === '/files/list' && req.method === 'GET') {
        const dir = inside(uuid, url.searchParams.get('directory') ?? url.searchParams.get('root') ?? '/');
        if (!dir || !fs.existsSync(dir) || !fs.statSync(dir).isDirectory()) return fail(404, 'directory not found');
        const names = fs
          .readdirSync(dir)
          .filter((name) => !(dir === root(uuid) && name === '.trash'))
          .sort();
        const perPage = Number(url.searchParams.get('per_page') ?? 500);
        const page = Number(url.searchParams.get('page') ?? 1);
        const entries = names.slice((page - 1) * perPage, page * perPage).map((name) => entryOf(path.join(dir, name), name));
        return send(200, {
          total: names.length,
          filesystem_primary: true,
          filesystem_writable: true,
          filesystem_fast: true,
          entries,
          uploads: [],
        });
      }

      if (rest === '/files/stat' && req.method === 'POST') {
        const entries = [];
        for (const file of input.files ?? []) {
          const full = inside(uuid, input.root ?? '', file);
          if (!full || full === root(uuid) || !fs.existsSync(full)) continue; // wings skips what isn't there
          entries.push(entryOf(full, file));
        }
        return send(200, { entries });
      }

      if (rest === '/files/contents' && req.method === 'GET') {
        const full = inside(uuid, url.searchParams.get('file') ?? '');
        if (!full || !fs.existsSync(full) || !fs.statSync(full).isFile()) return fail(404, 'file not found');
        const max = Number(url.searchParams.get('max_size') ?? 0);
        if (max > 0 && fs.statSync(full).size > max) return fail(413, 'file size exceeds maximum allowed size');
        res.writeHead(200, { 'Content-Type': 'application/octet-stream', Connection: 'close' });
        return res.end(fs.readFileSync(full));
      }

      if (rest === '/files/fingerprints' && req.method === 'GET') {
        const algorithm = url.searchParams.get('algorithm') ?? 'sha256';
        const fingerprints = {};
        for (const file of url.searchParams.getAll('files')) {
          const full = inside(uuid, url.searchParams.get('root') ?? '', file);
          if (!full || !fs.existsSync(full) || !fs.statSync(full).isFile()) continue;
          fingerprints[file] = crypto.createHash(algorithm).update(fs.readFileSync(full)).digest('hex');
        }
        return send(200, { fingerprints });
      }

      if (rest === '/files/trash' && req.method === 'GET') {
        const entries = trashEntries(uuid);
        return send(200, { total: entries.length, entries });
      }

      if (rest === '/files/trash' && req.method === 'POST') {
        if (!one.trash) return fail(417, 'trash is disabled for this server');
        const entries = [];
        let failed = 0;
        for (const file of input.files ?? []) {
          const full = inside(uuid, input.root ?? '', file);
          if (!full || full === root(uuid) || !fs.existsSync(full)) continue;
          const relative = path.relative(root(uuid), full);
          if (relative === '.trash' || relative.startsWith('.trash/')) continue;
          if (one.refuseTrash.includes(relative)) {
            failed += 1;
            continue;
          }
          const id = crypto.randomUUID();
          const info = fs.lstatSync(full);
          const meta = {
            uuid: id,
            name: path.basename(full),
            path: relative,
            directory: info.isDirectory(),
            file: info.isFile(),
            size: sizeOf(full),
            deleted: new Date().toISOString(),
          };
          fs.mkdirSync(path.join(trashDir(uuid), id), { recursive: true });
          fs.renameSync(full, path.join(trashDir(uuid), id, 'item'));
          fs.writeFileSync(path.join(trashDir(uuid), id, 'meta.json'), JSON.stringify(meta));
          entries.push(meta);
        }
        if (failed > 0) return fail(417, `failed to trash ${failed} file${failed === 1 ? '' : 's'}`); // like wings, entries already moved stay moved when another one fails
        return send(200, { entries, skipped: [] });
      }

      if (rest === '/files/trash/restore' && req.method === 'POST') {
        const restored = [];
        const conflicts = [];
        for (const wanted of input.entries ?? []) {
          const dir = path.join(trashDir(uuid), wanted.uuid);
          if (!fs.existsSync(path.join(dir, 'meta.json'))) continue;
          const meta = JSON.parse(fs.readFileSync(path.join(dir, 'meta.json'), 'utf8'));
          const target = inside(uuid, wanted.path ?? meta.path);
          if (!target) continue;
          if (fs.existsSync(target)) {
            if (!input.overwrite) {
              conflicts.push({ uuid: wanted.uuid, destination: entryOf(target, path.basename(target)) });
              continue;
            }
            fs.rmSync(target, { recursive: true, force: true });
          }
          fs.mkdirSync(path.dirname(target), { recursive: true });
          fs.renameSync(path.join(dir, 'item'), target);
          fs.rmSync(dir, { recursive: true, force: true });
          restored.push(meta);
        }
        return send(200, { restored, conflicts });
      }

      if (rest === '/reinstall' && req.method === 'POST') {
        one.state = 'offline'; // wings stops the server itself before an install
        state.installs += 1;
        fs.writeFileSync(
          path.join(DATA, '_installs', `${uuid}.json`),
          JSON.stringify({
            at: new Date().toISOString(),
            truncate_directory: !!input.truncate_directory,
            start_on_completion: !!input.start_on_completion,
            installation_script: input.installation_script ?? null,
          }),
        );
        return send(202, {});
      }

      if (rest === '/install/abort' && req.method === 'POST') {
        const file = path.join(DATA, '_installs', `${uuid}.json`); // like wings: 409 when no install's running (the panel then clears a failed install's mark), otherwise end the install and report it failed
        if (!fs.existsSync(file)) return fail(409, 'server is not installing');
        setTimeout(() => hook('finish', { uuid, successful: false }).catch(() => {}), 200);
        return send(202, {});
      }

      return send(200, {}); // whatever else the panel sends during setup: accept it, empty response
    } catch (error) {
      console.error(error);
      return fail(500, String(error?.message ?? error));
    }
  })
  .listen(PORT, '0.0.0.0', () => console.log(`stand-in node on :${PORT}, folders under ${DATA}`));
