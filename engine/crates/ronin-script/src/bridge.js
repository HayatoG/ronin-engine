// Capture the serializer's intrinsics before loading the game. No JS global
// points at this bridge, the deadline, the host runtime or the native world.
(() => {
    "use strict";
    const descriptor = Object.getOwnPropertyDescriptor;
    const prototype = Object.getPrototypeOf;
    const plain = Object.prototype;
    const keys = Object.keys;
    const array = Array.isArray;
    const encode = JSON.stringify;
    const finite = Number.isFinite;
    const fail = Error;
    const own = Object.hasOwn;
    // Eval is needed for the host to compile a trusted build artifact. There
    // is no need for a game to compile further source or await a host job.
    for (const f of [function(){}, function*(){}, async function(){}, async function*(){}]) {
        Object.defineProperty(prototype(f), "constructor", {value: undefined});
    }
    for (const key of ["eval","Function","Promise","SharedArrayBuffer","Atomics"]) {
        delete globalThis[key];
    }
    delete Math.random;
    Object.freeze(Math);

    return (handler, depthLimit, listLimit, commandsLimit, byteLimit) => {
        if (typeof handler !== "function") throw new fail("E_SCRIPT_EXPORT: expected Ronin.default");
        return request => {
            const result = handler(request);
            let encoded = "";
            function append(piece) {
                if (piece.length + encoded.length > byteLimit) throw new fail("E_SCRIPT_LIMIT: response bytes");
                encoded += piece;
            }
            function member(container, key) {
                const d = descriptor(container, key);
                if (!d || !own(d,"value")) throw new fail("E_SCRIPT_RESPONSE: expected own JSON data fields");
                return d.value;
            }
            function write(value, depth) {
                if (depth > depthLimit) throw new fail("E_SCRIPT_LIMIT: JSON depth");
                if (value === null || typeof value === "boolean" || (typeof value === "number" && finite(value))) {
                    append(encode(value));
                } else if (typeof value === "string") {
                    if (value.length > byteLimit) throw new fail("E_SCRIPT_LIMIT: response bytes");
                    append(encode(value));
                } else if (array(value)) {
                    if (value.length > listLimit) throw new fail("E_SCRIPT_LIMIT: queue length");
                    append("[");
                    for (let i=0; i<value.length; ++i) {
                        if (i) append(",");
                        write(member(value, i), depth+1);
                    }
                    append("]");
                } else if (typeof value === "object" && (prototype(value)===plain || prototype(value)===null)) {
                    const fields = keys(value);
                    if (fields.length > listLimit) throw new fail("E_SCRIPT_LIMIT: object fields");
                    append("{");
                    for (let i=0; i<fields.length; ++i) {
                        const key=fields[i];
                        if (key.length > byteLimit) throw new fail("E_SCRIPT_LIMIT: response bytes");
                        if (i) append(",");
                        append(encode(key));
                        append(":");
                        write(member(value, key), depth+1);
                    }
                    append("}");
                } else {
                    throw new fail("E_SCRIPT_RESPONSE: expected JSON values");
                }
            }
            if (result===null || typeof result!=="object" || array(result))
                throw new fail("E_SCRIPT_RESPONSE: expected an object");
            const commands = member(result,"commands");
            if (!array(commands)) throw new fail("E_SCRIPT_RESPONSE: expected commands array");
            if (commands.length>commandsLimit) throw new fail("E_SCRIPT_LIMIT: command count");
            write(result,0);
            return encoded;
        };
    };
})()
