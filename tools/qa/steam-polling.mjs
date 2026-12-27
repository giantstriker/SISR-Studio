// Offline tests for the exact console adapter embedded in Studio. Never use a live client.
import {readFileSync} from 'node:fs';
import {runInNewContext} from 'node:vm';
import test from 'node:test';
import assert from 'node:assert/strict';

const code = readFileSync(new URL('../../src/steam/polling.js', import.meta.url), 'utf8');
function mock(initial, options = {}) {
    let value = initial;
    const log = [], subscriptions = new Set(), timers = new Set();
    const emit = (spew, spew_type = 'response') => {
        for (const cb of subscriptions) cb({spew, spew_type});
    };
    const api = {
        RegisterForSpewOutput(cb) {
            if (options.registrationFails) throw new Error('unsupported');
            subscriptions.add(cb);
            if (options.oldValue) emit('"controller_rate" = "50"');
            return {unregister() {
                assert.ok(subscriptions.delete(cb));
                if (options.cleanupFails) throw new Error('cleanup');
            }};
        },
        ExecCommand(command) {
            log.push(command);
            if (options.failAt === log.length) throw new Error('client closed');
            if (options.rejectAt === log.length) return Promise.reject(new Error('unavailable'));
            if (command !== 'controller_rate') {
                if (options.hung) return new Promise(() => {});
                assert.match(command, /^controller_rate \d+$/);
                if (!options.ignoreWrites) value = Number(command.split(' ')[1]);
                return;
            }
            const reply = () => {
                emit('"controller_rate" = " incorrect "');
                emit('"controller_rate" = "27"', 'input');
                emit('"controller_idle_poll_interval" = "50000"');
                emit('unrelated "controller_rate" = "225"');
                if (options.noReply) return;
                emit(options.response ?? ('"controller_rate" = "' + value + '"\r\n'));
            };
            options.asyncReply ? queueMicrotask(reply) : reply();
        },
    };
    const fn = runInNewContext('(' + code + ')', {
        window: {SteamClient: {Console: options.api ?? api}},
        setTimeout(cb, ms) {
            assert.ok(ms > 0 && ms < 2000);
            const id = setTimeout(cb, 20);
            timers.add(id);
            return id;
        },
        clearTimeout(id) { timers.delete(id); clearTimeout(id); }
    });
    return {
        log,
        async run(...args) {
            const result = await fn(...args);
            assert.equal(subscriptions.size, 0);
            assert.equal(timers.size, 0);
            return JSON.parse(JSON.stringify(result));
        }
    };
}

test('polling reads and compares in microseconds, checks both directions', async () => {
    const c = mock(830, {oldValue:true, asyncReply:true});
    assert.deepEqual(await c.run(), {status:'read',value:830});
    assert.deepEqual(await c.run(830,0), {status:'sent'});
    assert.deepEqual(await c.run(), {status:'read',value:0});
    assert.deepEqual(await c.run(0,830), {status:'sent'});
    assert.deepEqual(await c.run(), {status:'read',value:830});
    assert.deepEqual(c.log, ['controller_rate','controller_rate','controller_rate 0',
        'controller_rate','controller_rate','controller_rate 830','controller_rate']);
});

test('polling rejects an untrusted command or a write with no transition to/from zero', async () => {
    const c = mock(2000);
    for (const args of [[0,0],[1000,2000],[null,0],[0,undefined],[0,-1],[-1,0],
            [0,2147483648],[0,2.5],[false,0],[{},0],[NaN,0],[0,'900\nquit'],['2000',0]]) {
        assert.equal((await c.run(...args)).status,'invalid');
    }
    assert.deepEqual(c.log,[]);
});

test('polling uses only an exact numeric reply and never returns other console text', async () => {
    for (const response of ['controller_rate = "ABC"', 'controller_rate = "01" trailing',
            'controller_rate = "2147483648"', ' controller_rate = -1', '"controller_rate" = "3.5"',
            'controller_rate 0', '"controller_rate" = "2147;quit"', 'not_controller_rate = 0']) {
        const c = mock(2000, {response});
        assert.deepEqual(await c.run(2000,0),{status:'unreadable'});
        assert.deepEqual(c.log,['controller_rate']);
    }
    const c = mock(2000, {response:'\n  controller_rate = 0 \r\nunrelated'});
    assert.deepEqual(await c.run(),{status:'read',value:0});
});

test('polling never overwrites a different live value', async () => {
    const c = mock(333);
    for (const args of [[2000,0],[0,2000]]) {
        assert.deepEqual(await c.run(...args),{status:'changed',value:333});
    }
    assert.deepEqual(c.log,['controller_rate','controller_rate']);
});

test('polling reports errors and unregisters short-lived listeners', async () => {
    for (const options of [{hung:true},{registrationFails:true},{failAt:1},{failAt:2},{rejectAt:1},{rejectAt:2}]) {
        assert.deepEqual(await mock(500,options).run(500,0),{status:'failed'});
    }
    assert.equal((await mock(500,{api:{}}).run()).status,'unsupported');
    assert.equal((await mock(500,{noReply:true}).run()).status,'unreadable');
    assert.deepEqual(await mock(500,{cleanupFails:true}).run(),{status:'read',value:500});
});

test('a command acknowledgment is never a polling verification', async () => {
    const c = mock(2000, {ignoreWrites:true});
    assert.deepEqual(await c.run(2000,0),{status:'sent'});
    assert.deepEqual(await c.run(),{status:'read',value:2000});
});
