import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const [version, ...files] = process.argv.slice(2);
const run = `wasi:cli/run@${version}#run`;
const main = files.map(file => new WebAssembly.Module(readFileSync(file)))
    .find(mod => WebAssembly.Module.exports(mod).some(item => item.name === run));
const read = "[method]descriptor.read-via-stream";

function test(prefix, fault) {
    const operations = [
        { name: "missing" },
        { name: "directory", chunks: prefix, error: 13 },
        { name: "empty", chunks: [""] },
        { name: "data", chunks: ["abcd", "e"] },
        { name: "data", chunks: ["ab", "cde"] },
        { name: "large", chunks: ["x".repeat(4096), "y", ""] },
    ];
    let current;
    const calls = [];
    const mem = () => instance.exports.memory.buffer;
    const word = (p, value) => new DataView(mem()).setUint32(p, value, true);
    const instance = new WebAssembly.Instance(main, {
        [`wasi:filesystem/preopens@${version}`]: {
            "get-directories"(p) {
                assert.equal(current, undefined);
                current = operations.shift();
                const alloc = instance.exports.cabi_realloc;
                const dir = alloc(0, 0, 4, 12);
                const name = alloc(0, 0, 1, 6);
                Buffer.from(mem(), name, 6).write("/input");
                word(p, dir);
                word(p + 4, 1);
                word(dir, 1);
                word(dir + 4, name);
                word(dir + 8, 6);
            },
        },
        [`wasi:filesystem/types@${version}`]: {
            "[method]descriptor.open-at"(id, pathFlags, ptr, len, flags, rights, p) {
                assert.deepEqual([id, pathFlags, flags, rights], [1, 0, 0, 1]);
                assert.equal(Buffer.from(mem(), ptr, len).toString(), current.name);
                word(p, current.name === "missing" ? 1 : 0);
                word(p + 4, current.name === "missing" ? 19 : 2);
            },
            [read](id, offset, p) {
                assert.deepEqual([id, offset], [2, 0n]);
                word(p, 3);
                word(p + 4, 4);
            },
            [`[stream-read-0]${read}`](id, ptr, size) {
                assert.equal(id, 3);
                const chunk = current.chunks.shift();
                assert(chunk.length <= size && size <= 4096);
                Buffer.from(mem(), ptr, size).write(chunk);
                if (current.name === "empty") {
                    assert.equal(size, 1);
                    if (fault === "cancel") return 2;
                    if (fault === "stalled") return 0;
                    if (fault === "oversized") return ((size + 1) << 4) | 1;
                }
                return (chunk.length << 4) | Number(!current.chunks.length);
            },
            [`[stream-drop-readable-0]${read}`](id) { calls.push(`stream ${id}`); },
            [`[future-read-1]${read}`](id, p) {
                calls.push(`await ${id}`);
                word(p, Number(current.error !== undefined));
                word(p + 4, current.error ?? 0);
                return current.name === "empty" && fault === "future" ? 1 : 0;
            },
            [`[future-drop-readable-1]${read}`](id) { calls.push(`future ${id}`); },
            "[resource-drop]descriptor"(id) {
                if (id === 1) {
                    const expected = current.chunks ? ["stream 3", "await 4", "future 4", "file 2"] : [];
                    assert.deepEqual(calls.splice(0), expected, current.name);
                    assert.equal(current.chunks?.length ?? 0, 0);
                    current = undefined;
                } else {
                    calls.push(`file ${id}`);
                }
            },
        },
    });
    assert.equal(instance.exports[run](), fault ? 1 : 0, fault);
    assert.equal(operations.length, fault ? 3 : 0);
    assert.equal(current, undefined);
}

test([""]);
test(["ab", "c"]);
test(["ab", ""]);
test(["x".repeat(4096), "y", "z"]);
for (const fault of ["cancel", "stalled", "oversized", "future"]) test([""], fault);
