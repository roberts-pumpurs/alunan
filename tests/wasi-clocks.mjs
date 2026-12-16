// Feed the generated core module the exact record layouts of the two WIT worlds.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const [version, ...files] = process.argv.slice(2);
const run = `wasi:cli/run@${version}#run`;
const main = files.map(file => new WebAssembly.Module(readFileSync(file)))
    .find(mod => WebAssembly.Module.exports(mod).some(item => item.name === run));
const signed = version === "0.3.3";
const wall = [[0n, 1000000000], [(1n << 63n) - 1n, 999999999], [1n << 63n, 0]];
// Only a successful signed conversion permits the fourth request.
if (signed) wall.push([-1n, 1]);
const marks = [1n, (1n << 32n) + 1n, 0n];
const instance = new WebAssembly.Instance(main, {
    [`wasi:clocks/${signed ? "system" : "wall"}-clock@${version}`]: {
        now(ptr) {
            const [seconds, nanos] = wall.shift();
            const mem = new DataView(instance.exports.memory.buffer);
            mem.setBigUint64(ptr, seconds, true);
            mem.setUint32(ptr + 8, nanos, true);
        }
    },
    [`wasi:clocks/monotonic-clock@${version}`]: { now: () => marks.shift() }
});
assert.equal(instance.exports[run](), 0);
assert.deepEqual(wall, []);
assert.deepEqual(marks, []);
