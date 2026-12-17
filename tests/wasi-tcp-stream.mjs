import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const [port, outcome, ...files] = process.argv.slice(2);
const run = "wasi:cli/run@0.3.3#run";
const main = files.map(file => new WebAssembly.Module(readFileSync(file)))
    .find(mod => WebAssembly.Module.exports(mod).some(item => item.name === run));
const send = "[method]tcp-socket.send";
const receive = "[method]tcp-socket.receive";

function test(mode, expected) {
    const calls = [];
    const memory = () => instance.exports.memory.buffer;
    const word = (p, value) => new DataView(memory()).setUint32(p, value, true);
    const allocate = (size, align = 1) => instance.exports.cabi_realloc(0, 0, align, size);
    function string(p, text) {
        const data = allocate(text.length);
        new Uint8Array(memory(), data, text.length).set(Buffer.from(text));
        word(p, data);
        word(p + 4, text.length);
    }
    function result(p, failed, value) {
        word(p, Number(failed));
        word(p + 4, value);
    }
    const request = Buffer.alloc(4097, 97);
    request[4096] = 33;
    let written = 0;
    let read = 0;
    const instance = new WebAssembly.Instance(main, {
        "wasi:cli/environment@0.3.3": {
            "get-environment"(p) {
                const vars = allocate(16, 4);
                word(p, vars);
                word(p + 4, 1);
                string(vars, "ALUNAN_WASI_CONNECT");
                string(vars + 8, (mode === "denied" ? "127.0.0.2:" : "127.0.0.1:") + port);
            },
        },
        "wasi:sockets/types@0.3.3": {
            "[static]tcp-socket.create"(family, p) {
                assert.equal(family, 0);
                calls.push("create");
                result(p, mode === "create", mode === "create" ? 3 : 1);
                if (mode === "create-tag") word(p, 2);
            },
            "[method]tcp-socket.connect"(...args) {
                const p = args.pop();
                assert.deepEqual(args, [1, 0, Number(port), 127, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
                calls.push("connect");
                result(p, mode === "refused", 9);
                if (mode === "connect-tag") word(p, 2);
            },
            [`[stream-new-0]${send}`]() {
                calls.push("new");
                return (3n << 32n) | 2n;
            },
            [send](socket, reader) {
                assert.deepEqual([socket, reader], [1, 2]);
                calls.push("send");
                return 4;
            },
            [`[stream-write-0]${send}`](id, p, size) {
                assert.equal(id, 3);
                calls.push("write " + size);
                assert.deepEqual(Buffer.from(memory(), p, size), request.subarray(written, written + size));
                if (mode === "write-zero") return 0;
                if (mode === "write-excess") return (size + 1) << 4;
                if (mode === "write-cancel") return 2;
                const count = written ? size : 3;
                written += count;
                const closed = mode === "closed" || mode === "write-prefix" ||
                    (mode === "terminal" && written === 4097);
                return (count << 4) | Number(closed);
            },
            [`[stream-drop-writable-0]${send}`](id) { calls.push("writer " + id); },
            [`[future-read-1]${send}`](id, p) {
                calls.push("await " + id);
                result(p, mode === "write" || mode === "write-prefix", 11);
                if (mode === "send-tag") word(p, 2);
                return Number(mode === "send-future");
            },
            [`[future-drop-readable-1]${send}`](id) { calls.push("future " + id); },
            [receive](socket, p) {
                assert.equal(socket, 1);
                assert.equal(written, 4097);
                calls.push("receive");
                word(p, 5);
                word(p + 4, 6);
            },
            [`[stream-read-0]${receive}`](id, p, size) {
                assert.equal(id, 5);
                calls.push("read " + size);
                if (mode === "read-zero") return 0;
                if (mode === "read-excess") return (size + 1) << 4;
                if (mode === "read-cancel") return 2;
                const data = read ? [97, 98, 42] : [0, 255];
                new Uint8Array(memory(), p, data.length).set(data);
                read += data.length;
                return (data.length << 4) | Number(mode === "eof" || mode === "read" ||
                    mode === "terminal" && read === 5);
            },
            [`[stream-drop-readable-0]${receive}`](id) { calls.push("reader " + id); },
            [`[future-read-1]${receive}`](id, p) {
                calls.push("await " + id);
                result(p, mode === "read" || mode === "late", 11);
                if (mode === "receive-tag") word(p, 2);
                return Number(mode === "receive-future");
            },
            [`[future-drop-readable-1]${receive}`](id) { calls.push("future " + id); },
            "[resource-drop]tcp-socket"(id) { calls.push("socket " + id); },
        },
    });
    const status = instance.exports[run]();
    assert.deepEqual(calls, expected, mode);
    assert.equal(status, 0, mode);
}

const connected = ["create", "connect"];
const firstWrite = [...connected, "new", "send", "write 4096"];
const writes = [...firstWrite, "write 4094"];
const finishSend = ["writer 3", "await 4", "future 4"];
const firstRead = [...writes, ...finishSend, "receive", "read 5"];
const reads = [...firstRead, "read 3"];
const finishReceive = ["reader 5", "await 6", "future 6", "socket 1"];

const cases = {
    denied: [],
    create: ["create"],
    refused: [...connected, "socket 1"],
    closed: [...firstWrite, ...finishSend, "socket 1"],
    write: [...writes, ...finishSend, "socket 1"],
    read: [...firstRead, ...finishReceive],
    eof: [...firstRead, ...finishReceive],
    late: [...reads, ...finishReceive],
    success: [...reads, ...finishReceive],
};

if (outcome === "invalid") {
    test("create-tag", cases.create);
    test("connect-tag", cases.refused);
    for (const fault of ["zero", "excess", "cancel"]) {
        test("write-" + fault, cases.closed);
        test("read-" + fault, cases.read);
    }
    for (const fault of ["future", "tag"]) {
        test("send-" + fault, cases.write);
        test("receive-" + fault, cases.late);
    }
} else {
    test(outcome, cases[outcome]);
    if (outcome === "success") test("terminal", cases.success);
    if (outcome === "write") test("write-prefix", cases.closed);
}
