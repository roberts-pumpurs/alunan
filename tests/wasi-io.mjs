// Feed the generated core adapter terminal results unavailable on a live pipe.
// The Alunan program checks each cause and the count. Here we check ownership.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const [version, ...files] = process.argv.slice(2);
const run = `wasi:cli/run@${version}#run`;
const main = files.map(file => new WebAssembly.Module(readFileSync(file)))
    .find(mod => WebAssembly.Module.exports(mod).some(item => item.name === run));
const p2 = version === "0.2.12";

function test(tag, malformed = 0) {
    const live = new Set();
    function create(id) {
        assert(!live.has(id));
        live.add(id);
        return id;
    }
    function drop(id) {
        assert(live.delete(id), `unexpected drop ${id}`);
    }
    let reads = 0;
    const writes = [];
    const diagnostics = [];
    const mem = () => new DataView(instance.exports.memory.buffer);
    const word = (p, value) => mem().setUint32(p, value, true);
    function input(p, n) {
        assert.equal(n, reads === 0 ? 1 : 2);
        if (++reads === 1) {
            mem().setUint8(p, tag.charCodeAt(0));
            return 1;
        }
        if (tag === "b") return malformed;
        mem().setUint16(p, 0x7879);
        return 2;
    }
    function output(p, n) {
        assert.equal(n, writes.length === 0 ? 4096 : 1);
        assert.equal(mem().getUint8(p), 97);
        writes.push(n);
    }
    function diagnostic(p, n) {
        assert.equal(writes.length, 2);
        diagnostics.push(Buffer.from(instance.exports.memory.buffer, p, n).toString());
    }
    const v2 = {
        [`wasi:cli/stdin@${version}`]: {"get-stdin": () => create(1)},
        [`wasi:cli/stdout@${version}`]: {"get-stdout": () => create(2)},
        [`wasi:cli/stderr@${version}`]: {"get-stderr": () => create(6)},
        [`wasi:io/error@${version}`]: {"[resource-drop]error": drop},
        [`wasi:io/streams@${version}`]: {
            "[method]input-stream.blocking-read"(id, n, result) {
                assert.equal(id, 1);
                if (reads === 2) {
                    word(result, 1);
                    word(result + 4, 0);
                    word(result + 8, create(3));
                    return;
                }
                const p = instance.exports.cabi_realloc(0, 0, 1, Number(n));
                word(result, 0);
                word(result + 4, p);
                word(result + 8, input(p, Number(n)));
            },
            "[method]output-stream.blocking-write-and-flush"(id, p, n, result) {
                if (id === 6) {
                    diagnostic(p, n);
                    word(result, 0);
                    return;
                }
                assert.equal(id, 2);
                output(p, n);
                word(result, writes.length === 2 ? 1 : 0);
                word(result + 4, tag === "b" ? 2 : 1);
            },
            "[resource-drop]input-stream": drop,
            "[resource-drop]output-stream": drop,
        }
    };
    const v3 = {
        [`wasi:cli/stderr@${version}`]: {
            "[stream-new-0]write-via-stream"() {
                return BigInt(create(6)) | (BigInt(create(7)) << 32n);
            },
            "write-via-stream"(id) {
                assert.equal(id, 6);
                drop(id);
                return create(8);
            },
            "[stream-write-0]write-via-stream"(id, p, n) {
                assert.equal(id, 7);
                diagnostic(p, n);
                return n << 4;
            },
            "[stream-drop-writable-0]write-via-stream": drop,
            "[future-read-1]write-via-stream"(id, p) {
                assert.equal(id, 8);
                assert(!live.has(7) && live.has(id));
                mem().setUint16(p, 0, true);
                return 0;
            },
            "[future-drop-readable-1]write-via-stream": drop,
        },
        [`wasi:cli/stdin@${version}`]: {
            "read-via-stream"(p) {
                word(p, create(1));
                word(p + 4, create(2));
            },
            "[stream-read-0]read-via-stream"(id, p, n) {
                assert.equal(id, 1);
                const count = input(p, n);
                // The second read can deliver bytes and end the stream together.
                return (count << 4) | Number(reads === 2 && tag !== "b");
            },
            "[stream-drop-readable-0]read-via-stream": drop,
            "[future-read-1]read-via-stream"(id, p) {
                assert(!live.has(1) && live.has(id));
                mem().setUint16(p, tag === "e" ? 0x0101 : 1, true);
                return 0;
            },
            "[future-drop-readable-1]read-via-stream": drop,
        },
        [`wasi:cli/stdout@${version}`]: {
            "[stream-new-0]write-via-stream"() {
                return BigInt(create(3)) | (BigInt(create(4)) << 32n);
            },
            "write-via-stream"(id) {
                drop(id);
                return create(5);
            },
            "[stream-write-0]write-via-stream"(id, p, n) {
                assert.equal(id, 4);
                output(p, n);
                if (writes.length === 1) return n << 4;
                if (tag === "b") return malformed << 4;
                return tag === "e" ? n << 4 : 1;
            },
            "[stream-drop-writable-0]write-via-stream": drop,
            "[future-read-1]write-via-stream"(id, p) {
                assert(!live.has(4) && live.has(id));
                const failed = writes.length === 2 && tag !== "b";
                mem().setUint16(p, failed ? (tag === "p" ? 0x0201 : 0x0101) : 0, true);
                return 0;
            },
            "[future-drop-readable-1]write-via-stream": drop,
        }
    };
    const instance = new WebAssembly.Instance(main, p2 ? v2 : v3);
    assert.equal(instance.exports[run](), 0, `profile ${version}, tag ${tag}, count ${malformed}`);
    assert.equal(reads, 2);
    assert.deepEqual(writes, [4096, 1]);
    assert.deepEqual(diagnostics, ["diagnostic"]);
    assert.deepEqual([...live], []);
}

test("p");
test("b", 0);
test("b", 3);
if (!p2) test("e");
