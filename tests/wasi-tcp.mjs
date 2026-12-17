// Drive the compiled adapter through outcomes that a loopback peer cannot schedule.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const [port, ...files] = process.argv.slice(2);
const run = "wasi:cli/run@0.2.12#run";
const main = files.map(file => new WebAssembly.Module(readFileSync(file)))
    .find(mod => WebAssembly.Module.exports(mod).some(item => item.name === run));

function test(mode, expected) {
    const calls = [];
    const mem = () => new DataView(instance.exports.memory.buffer);
    const word = (p, value) => mem().setUint32(p, value, true);
    const allocate = (size, align = 1) => instance.exports.cabi_realloc(0, 0, align, size);
    function bytes(p, data) {
        const ptr = allocate(data.length);
        new Uint8Array(instance.exports.memory.buffer, ptr, data.length).set(data);
        word(p, ptr);
        word(p + 4, data.length);
    }
    let pending = 2;
    const instance = new WebAssembly.Instance(main, {
        "wasi:cli/environment@0.2.12": {
            "get-environment"(p) {
                const vars = allocate(16, 4);
                word(p, vars);
                word(p + 4, 1);
                bytes(vars, Buffer.from("ALUNAN_WASI_CONNECT"));
                bytes(vars + 8, Buffer.from(mode === "denied" ? "127.0.0.2:" + port : "127.0.0.1:" + port));
            },
        },
        "wasi:sockets/tcp-create-socket@0.2.12": {
            "create-tcp-socket"(family, p) {
                assert.equal(family, 0);
                calls.push("create");
                word(p, Number(mode === "create"));
                word(p + 4, 1);
            },
        },
        "wasi:sockets/instance-network@0.2.12": {
            "instance-network"() { calls.push("network"); return 2; },
        },
        "wasi:sockets/network@0.2.12": {
            "[resource-drop]network"(id) { calls.push("drop " + id); },
        },
        "wasi:sockets/tcp@0.2.12": {
            "[method]tcp-socket.start-connect"(...args) {
                const p = args.pop();
                assert.deepEqual(args.slice(0, 8), [1, 2, 0, Number(port), 127, 0, 0, 1]);
                calls.push("start");
                mem().setUint16(p, mode === "start" ? 0x101 : 0, true);
            },
            "[method]tcp-socket.finish-connect"(id, p) {
                assert.equal(id, 1);
                calls.push("finish");
                const code = pending-- > 0 ? 8 : mode === "refused" ? 14 : 0;
                word(p, Number(code !== 0));
                word(p + 4, code || 4);
                word(p + 8, 5);
            },
            "[method]tcp-socket.subscribe"(id) {
                assert.equal(id, 1);
                calls.push("subscribe");
                return 3;
            },
            "[resource-drop]tcp-socket"(id) { calls.push("drop " + id); },
        },
        "wasi:io/poll@0.2.12": {
            "[method]pollable.block"(id) { calls.push("block " + id); },
            "[resource-drop]pollable"(id) { calls.push("drop " + id); },
        },
        "wasi:io/streams@0.2.12": {
            "[method]output-stream.blocking-write-and-flush"(id, ptr, size, p) {
                assert.equal(id, 5);
                assert.deepEqual(Buffer.from(instance.exports.memory.buffer, ptr, size), Buffer.alloc(size, size === 1 ? 33 : 97));
                calls.push("write " + size);
                word(p, Number(size === 1 && (mode === "write" || mode === "closed")));
                word(p + 4, Number(mode === "closed"));
                word(p + 8, 6);
            },
            "[method]input-stream.blocking-read"(id, size, p) {
                assert.equal(id, 4);
                calls.push("read " + size);
                word(p, 0);
                if (size === 5n) bytes(p + 4, [0, 255]);
                else if (mode === "read" || mode === "eof") {
                    word(p, 1);
                    word(p + 4, Number(mode === "eof"));
                    word(p + 8, 6);
                } else bytes(p + 4, mode === "zero" ? [] : mode === "excess" ? [1, 2, 3, 4] : [97, 98, 42]);
            },
            "[resource-drop]input-stream"(id) { calls.push("drop " + id); },
            "[resource-drop]output-stream"(id) { calls.push("drop " + id); },
        },
        "wasi:io/error@0.2.12": {
            "[resource-drop]error"(id) { calls.push("drop " + id); },
        },
    });
    const status = instance.exports[run]();
    assert.deepEqual(calls, expected, mode);
    assert.equal(status, mode === "ok" ? 0 : 1, mode);
}

const start = ["create", "network", "start", "drop 2"];
const wait = ["finish", "subscribe", "block 3", "drop 3"];
const connect = [...start, ...wait, ...wait, "finish"];
const write = [...connect, "write 4096", "write 1"];
const read = [...write, "read 5", "read 3"];
const drops = ["drop 5", "drop 4", "drop 1"];
test("denied", []);
test("create", ["create"]);
test("start", [...start, "drop 1"]);
test("refused", [...connect, "drop 1"]);
test("closed", [...write, ...drops]);
test("write", [...write, "drop 6", ...drops]);
test("read", [...read, "drop 6", ...drops]);
for (const mode of ["ok", "zero", "excess", "eof"]) test(mode, [...read, ...drops]);
