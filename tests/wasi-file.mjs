// Exercise resource ownership independently of a particular filesystem.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const [version, ...files] = process.argv.slice(2);
const run = `wasi:cli/run@${version}#run`;
const main = files.map(file => new WebAssembly.Module(readFileSync(file)))
    .find(mod => WebAssembly.Module.exports(mod).some(item => item.name === run));

function test(mode, expected) {
    const calls = [];
    const mem = () => new DataView(instance.exports.memory.buffer);
    const word = (p, value) => mem().setUint32(p, value, true);
    const allocate = (size, align = 1) => instance.exports.cabi_realloc(0, 0, align, size);
    function bytes(p, text) {
        const data = Buffer.from(text);
        const ptr = allocate(data.length);
        new Uint8Array(instance.exports.memory.buffer, ptr, data.length).set(data);
        word(p, ptr);
        word(p + 4, data.length);
    }
    const instance = new WebAssembly.Instance(main, {
        [`wasi:filesystem/preopens@${version}`]: {
            "get-directories"(p) {
                calls.push("roots");
                const names = mode === "two" ? ["/input", "/other"]
                    : mode === "foreign" ? ["/other"] : ["/input"];
                const start = allocate(names.length * 12, 4);
                word(p, start);
                word(p + 4, names.length);
                for (const [i, name] of names.entries()) {
                    word(start + 12 * i, i + 1);
                    bytes(start + 12 * i + 4, name);
                }
            },
        },
        [`wasi:filesystem/types@${version}`]: {
            "[resource-drop]descriptor"(id) { calls.push(`drop ${id}`); },
            "[method]descriptor.open-at"(id, pathFlags, ptr, len, flags, rights, p) {
                assert.deepEqual([id, pathFlags, flags, rights], [1, 0, 0, 1]);
                assert.equal(Buffer.from(instance.exports.memory.buffer, ptr, len).toString(), "data");
                calls.push("open");
                word(p, mode === "missing" ? 1 : 0);
                word(p + 4, mode === "missing" ? 20 : 3);
            },
            "[method]descriptor.read"(id, size, offset, p) {
                calls.push(`read ${offset}`);
                assert.equal(id, 3);
                assert.equal(size, offset === 5n ? 1n : 5n - offset);
                if (offset === 2n && mode === "error") {
                    word(p, 1);
                    word(p + 4, 13);
                    return;
                }
                word(p, 0);
                const chunk = mode === "stalled" ? "" : offset === 0n ? "ab"
                    : offset === 2n ? "cde" : mode === "full" ? "f" : "";
                bytes(p + 4, chunk);
                mem().setUint8(p + 12, Number(offset === 5n || (offset === 2n && mode === "eof")));
            },
        },
    });
    const status = instance.exports[run]();
    assert.deepEqual(calls, ["roots", ...expected, "drop 1", ...(mode === "two" ? ["drop 2"] : [])], mode);
    assert.equal(status, mode === "ok" || mode === "eof" ? 0 : 1, mode);
}

test("two", []);
test("foreign", []);
test("missing", ["open"]);
test("stalled", ["open", "read 0", "drop 3"]);
for (const mode of ["error", "eof"]) test(mode, ["open", "read 0", "read 2", "drop 3"]);
for (const mode of ["ok", "full"]) test(mode, ["open", "read 0", "read 2", "read 5", "drop 3"]);
