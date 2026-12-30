import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { header, parseCSV, readCache, saveSnapshot, unpack } from './read-steam-schema.mjs';

const sample = (source = 5, type = 31, style = 1) => ({
  type, style, groups: [{
    source, mode: 16,
    settings: [[70, 0, 0, 0], [71, 0, 0, 0], [72, 0, 0, 0]],
    activators: [{id: 1, settings: [[51, 10, 1000, 0]]}]
  }]
});
function temporary(t) {
  const path = mkdtempSync(join(tmpdir(), 'sisr-schema-'));
  t.after(() => rmSync(path, {recursive:true, force:true}));
  return path;
}

test('collects only numeric definitions including disabled activators', t => {
  const config = {
    controller_type: 31, controller_style: 2, title: 'private',
    modes:[{source: 13, mode: 1,
      settings: [{key: 121, int_min: -1, int_max: 0, int_default: 28, int_value: 217}],
      inputs: [{binding: 'private', activators: [], disabled_activators: [
        {activation: 6, settings:[{key: 10, int_min: 1, int_max: -1, int_default: 0}]}]}]}]
  };
  globalThis.window = {controllerConfiguratorStore:{m_mapLoadedConfigs:new Map([['private',config]])}};
  t.after(() => {delete globalThis.window});
  const scan = readCache();
  assert.doesNotMatch(JSON.stringify(scan), /private|217/);
  assert.deepEqual(unpack(scan).metadata, [[31,2,13,1,-1,121,-1,0,28],[31,2,13,1,6,10,1,-1,0]]);
  globalThis.window = {};
  assert.deepEqual(readCache(), []);
  assert.throws(() => unpack(readCache()), /No cached/);
});

test('source and device IDs are open ended and not collapsed into a single model', () => {
  const configs = [5,6,7,13,16,18,510].map(i => sample(i));
  const data = unpack([...configs,...configs,sample(5,45),sample(5,31,3)]);
  assert.equal(data.metadata.length, 36);
  assert.deepEqual([...new Set(data.metadata.map(x => x[2]))], [5,6,7,13,16,18,510]);
  assert.equal(data.metadata.filter(x => x[4] !== -1).length, 9);
  assert.equal(data.metadata.filter(x => x[5] === 71).length, 9);
});

test('legacy CSV accepts BOM and CRLF but rejects malformed and nonnumeric columns', () => {
  assert.deepEqual(parseCSV('\ufeff'+header+'\r\n5,16,71,0,-1,0\r\n'), [[5,16,71,0,-1,0]]);
  for (const row of ['1,2,3,4,5,6,7','0x1,2,3,4,5,6','-1,1,1,1,1,1','1,2,3,4,5,=2','1,2,3,4,5,2147483648']) {
    assert.throws(() => parseCSV(header+'\n'+row));
  }
  assert.throws(() => parseCSV('unrelated'));
});

test('records are cumulative per client version, with repeat scans adding zero rows', t => {
  const path = temporary(t);
  function capture(version, ...configs) {return saveSnapshot(path, version, configs)}
  const a = '11.36.18.21', b = '11.36.18.22';
  const file = join(path,'native-'+a+'.json');
  assert.throws(() => capture('../old',sample()));
  assert.equal(capture(a,sample()).versionAdded, 4);
  const first = readFileSync(file,'utf8');
  assert.equal(capture(a,sample(),sample()).versionAdded, 0);
  assert.equal(readFileSync(file,'utf8'),first);
  assert.equal(capture(a,sample(13)).added, 3);
  const saved = readFileSync(file,'utf8');
  assert.equal(JSON.parse(saved).rows.length, 8);
  assert.equal(capture(b,sample()).versionAdded,4);
  assert.equal(readFileSync(file,'utf8'),saved);
  assert.equal(JSON.parse(readFileSync(join(path,'native-latest.json'),'utf8')).version,b);
  assert.equal(parseCSV(readFileSync(join(path,'catalog.csv'),'utf8')).length,6);
  assert.equal(parseCSV(readFileSync(join(path,'latest.csv'),'utf8')).length,3);
});

test('invalid input or damaged prior catalog leaves original files intact', t => {
  const path = temporary(t), version = '1.2.3.4';
  const csv = join(path,'catalog.csv'), file = join(path,'native-'+version+'.json');
  assert.throws(() => saveSnapshot(path, version, []));
  assert.equal(existsSync(csv),false);
  saveSnapshot(path,version,[sample()]);
  const original = readFileSync(csv,'utf8');
  const invalid = sample();
  invalid.groups[0].settings[0][2] = '0';
  assert.throws(() => saveSnapshot(path,version,[invalid]));
  writeFileSync(file,'{}');
  assert.throws(() => saveSnapshot(path,version,[sample(12)]),/Preserved/);
  assert.equal(readFileSync(file,'utf8'),'{}');
  assert.equal(readFileSync(csv,'utf8'),original);
  writeFileSync(csv,'unrelated');
  assert.throws(() => saveSnapshot(path,version,[sample(12)]),/header/);
  assert.equal(readFileSync(csv,'utf8'),'unrelated');
});
