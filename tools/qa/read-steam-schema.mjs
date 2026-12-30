/**
 * QA only. Read cached schema metadata in Steam's existing SharedJSContext.
 * Never open its editor, change modes, export bindings/values, or start Steam.
 * Node.js 22+, Windows (the file merge and validation functions are portable).
 */
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, renameSync, writeFileSync, existsSync, rmSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const header = 'source_id,mode_id,setting_id,int_min,int_max,int_default';
const byNumber = (a, b) => {
  for (let i = 0; i < a.length; ++i) if (a[i] !== b[i]) return a[i] - b[i];
  return 0;
};
const integer = x => Number.isSafeInteger(x) && x >= -2147483648 && x <= 2147483647;
const natural = x => integer(x) && x >= 0;
function requireThat(ok, message) { if (!ok) throw Error(message); }

// Serialized as code in the target. Keep the return type an explicit allow-list.
// No string, input binding, application ID or current value crosses the socket.
export function readCache() {
  const cache = window.controllerConfiguratorStore?.m_mapLoadedConfigs;
  const settings = v => (v.settings ?? []).map(s => [s.key, s.int_min, s.int_max, s.int_default]);
  const metadata = m => ({
    source: m.source, mode: m.mode, settings: settings(m),
    activators: (m.inputs ?? []).flatMap(i =>
      [...(i.activators ?? []), ...(i.disabled_activators ?? [])].map(a => ({
        id: a.activation, settings: settings(a)
      })))
  });
  return Array.from(cache?.values() ?? [], v => ({
    type: Number.isInteger(v.controller_type) ? v.controller_type : -1,
    style: Number.isInteger(v.controller_style) ? v.controller_style : -1,
    groups: (v.modes ?? []).map(metadata)
  }));
}

function checkRows(rows) {
  requireThat(Array.isArray(rows), 'Unexpected settings collection');
  return rows.map(s => {
    requireThat(Array.isArray(s) && s.length === 4 && natural(s[0]) && s.every(integer),
      'Unexpected numeric setting definition');
    // Defaults can legitimately be sentinels outside the advertised range.
    return [...s];
  });
}
function distinct(rows) {
  return [...new Map(rows.map(r => [r.join(','), r])).values()].sort(byNumber);
}

export function unpack(configs) {
  requireThat(Array.isArray(configs), 'No SharedJSContext cache');
  const groups = [], metadata = [];
  for (const c of configs) {
    requireThat(integer(c.type) && integer(c.style) && Array.isArray(c.groups), 'Unexpected controller metadata');
    for (const m of c.groups) {
      requireThat(natural(m.source) && natural(m.mode) && Array.isArray(m.activators), 'Unexpected mode');
      const settings = checkRows(m.settings);
      groups.push({source: m.source, mode: m.mode, settings});
      const head = [c.type, c.style, m.source, m.mode];
      for (const s of settings) metadata.push([...head, -1, ...s]);
      for (const a of m.activators) {
        requireThat(natural(a.id), 'Unexpected activation');
        for (const s of checkRows(a.settings)) metadata.push([...head, a.id, ...s]);
      }
    }
  }
  requireThat(metadata.length, 'No cached layout schema. Previous snapshots are unchanged.');
  return {groups, metadata: distinct(metadata)};
}

export function parseCSV(s) {
  const lines = s.replace(/^\uFEFF/, '').trimEnd().split(/\r?\n/);
  requireThat(lines.shift() === header, 'Unexpected schema CSV header');
  return lines.map(line => {
    const v = line.split(',').map(Number);
    requireThat(/^(?:-?\d+,){5}-?\d+$/.test(line) && v.every(integer) && v.slice(0, 3).every(natural),
      'Unexpected schema CSV row');
    return v;
  });
}
function replace(path, content) {
  const tmp = path + '.' + process.pid + '.tmp';
  writeFileSync(tmp, content, {flag: 'wx', encoding: 'utf8'});
  try { renameSync(tmp, path); }
  finally { rmSync(tmp, {force: true}); }
}
const csv = a => [header, ...a.map(v => v.join(',')), ''].join('\r\n');
const json = x => JSON.stringify(x, null, 2) + '\n';
const columns = ['type','style','source','mode','activation','setting','min','max','default'];

export function saveSnapshot(dir, version, configs) {
  const {groups, metadata} = unpack(configs);
  requireThat(/^\d+(\.\d+){3}$/.test(version), 'Unknown Steam version');
  const catalog = join(dir, 'catalog.csv'), file = join(dir, 'native-' + version + '.json');
  const old = existsSync(catalog) ? distinct(parseCSV(readFileSync(catalog, 'utf8'))) : [];
  const latest = distinct(metadata.filter(row => row[4] === -1).map(row => [...row.slice(2, 4), ...row.slice(5)]));
  const all = distinct([...latest, ...old]);
  let previous = [];
  if (existsSync(file)) {
    const before = JSON.parse(readFileSync(file, 'utf8'));
    requireThat(before.version === version && JSON.stringify(before.columns) === JSON.stringify(columns)
       && Array.isArray(before.rows) && before.rows.every(r => Array.isArray(r) && r.length === columns.length
       && r.every(integer) && natural(r[2]) && natural(r[3]) && r[4] >= -1 && natural(r[5])),
      'Unexpected versioned catalog. Preserved originals.');
    previous = before.rows;
  }
  const combined = distinct([...metadata, ...previous]);
  mkdirSync(dir, {recursive: true});
  replace(file, json({version, columns, rows: combined}));
  replace(join(dir, 'native-latest.json'), json({version, columns, rows: metadata}));
  // Preserve the original JSON and six-column CSV interfaces for older consumers.
  replace(join(dir, 'native-schema.json'), json(groups));
  replace(join(dir, 'latest.csv'), csv(latest));
  replace(catalog, csv(all));
  return {version, groups: groups.length, rows: latest.length, keys: new Set(latest.map(r => r[2])).size,
    activatorRows: metadata.filter(r => r[4] !== -1).length,
    catalog: all.length, added: all.length - old.length, versionAdded: combined.length - previous.length};
}

function clientVersion() {
  const script = String.raw`
$ErrorActionPreference='Stop'
$tcp=@(Get-NetTCPConnection -LocalPort 8080 -State Listen | Where-Object { $_.LocalAddress -in '127.0.0.1','0.0.0.0','::' })
if ($tcp.Count -ne 1) { throw 'No single Steam debug endpoint' }
$p=Get-Process -Id $tcp[0].OwningProcess
$steam=@(Get-Process -Name steam)
if ($p.Name -ne 'steamwebhelper' -or $steam.Count -ne 1) { throw 'Not Steam' }
$exe=$steam[0].Path
if (!$exe) { $exe=Get-ItemPropertyValue -LiteralPath 'HKCU:\Software\Valve\Steam' -Name SteamExe }
$file=Get-Item -LiteralPath $exe
if ($file.Name -ne 'steam.exe') { throw 'Unexpected client' }
$root=$file.DirectoryName
if ($p.Path -and !$p.Path.StartsWith(($root+'\bin\'),[StringComparison]::OrdinalIgnoreCase)) { throw 'Unexpected Steam path' }
$file.VersionInfo.FileVersion
`;
  const ps = join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe');
  return execFileSync(ps, ['-NoProfile', '-NonInteractive', '-Command', script],
    {encoding: 'utf8', windowsHide: true, timeout: 15000, stdio: ['ignore', 'pipe', 'pipe']}).trim();
}

export async function collect(dir) {
  const version = clientVersion();
  const pages = await (await fetch('http://127.0.0.1:8080/json/list',
    {redirect: 'error', signal: AbortSignal.timeout(5000)})).json();
  const page = pages.find(p => p.title === 'SharedJSContext' && /^[A-Za-z0-9-]+$/.test(p.id));
  requireThat(page, 'Steam SharedJSContext unavailable');
  const configs = await new Promise((resolve, reject) => {
    const ws = new WebSocket('ws://127.0.0.1:8080/devtools/page/' + page.id);
    let done = false;
    const finish = (message, result) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      ws.close();
      if (message) reject(Error(message)); else resolve(result);
    };
    const timer = setTimeout(() => finish('Steam timeout'), 8000);
    ws.onerror = () => finish('Steam connection error');
    ws.onclose = () => finish('Steam disconnected');
    ws.onopen = () => ws.send(JSON.stringify({id: 1, method: 'Runtime.evaluate',
      params: {expression: '(' + readCache.toString() + ')()', returnByValue: true, silent: true}}));
    ws.onmessage = ({data}) => {
      try {
        const msg = JSON.parse(data);
        if (msg.id !== 1) return;
        if (msg.error || msg.result?.exceptionDetails) return finish('Unexpected Steam cache schema');
        finish(null, msg.result?.result?.value);
      } catch { finish('Invalid Steam reply'); }
    };
  });
  return saveSnapshot(dir, version, configs);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  if (args.includes('--help')) console.log('node read-steam-schema.mjs [--out FOLDER]  (default: verification/steam-controls)');
  else {
    try {
      requireThat(!args.length || (args.length === 2 && args[0] === '--out'), 'Use --help for usage');
      console.log(JSON.stringify(await collect(resolve(args[1] || 'verification/steam-controls'))));
    } catch (e) {
      console.error(e.code || e.status ? 'Could not verify the running Steam debug endpoint.' : e.message);
      process.exitCode = 1;
    }
  }
}
