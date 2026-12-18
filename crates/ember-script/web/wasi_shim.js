// crates/ember-script/web/wasi_shim.js
//
// Miniquad JS plugin for games that use `ember-script` (ADR-068). Luau's C++
// is compiled with the WASI SDK, so the wasm module imports a few WASI
// Preview 1 functions; this file provides them in the browser:
//   - a clock, random bytes, and stdout / stderr to the console;
//   - no files and no environment (every file call fails with EBADF/ENOSYS).
// It also runs the C/C++ static constructors ONCE before `main` (on_init):
// the build exports `__wasm_call_ctors` (web/wasi-env.sh), otherwise wasm-ld
// would re-run them on every call into the module, and Luau hangs.
//
// Load it AFTER mq_js_bundle.js and BEFORE `load("<game>.wasm")`.
// Its `version` must equal `ember_wasi_shim_crate_version` (src/wasi_alloc.rs).
// Memory goes through the bundle's `wasm_memory`; a fresh view is taken on
// every call because growing the memory detaches old ArrayBuffers.

(function () {
    if (typeof miniquad_add_plugin !== 'function') {
        console.error('wasi_shim.js must be loaded AFTER mq_js_bundle.js');
        return;
    }

    const EBADF = 8;
    const ENOSYS = 52;
    const view = () => new DataView(wasm_memory.buffer);
    const heap = () => new Uint8Array(wasm_memory.buffer);
    const decoder = new TextDecoder('utf-8');
    const pending = { 1: '', 2: '' };

    function write(fd, iovs, count, written) {
        let total = 0;
        let text = '';
        for (let i = 0; i < count; i++) {
            const ptr = view().getUint32(iovs + i * 8, true);
            const len = view().getUint32(iovs + i * 8 + 4, true);
            text += decoder.decode(heap().slice(ptr, ptr + len));
            total += len;
        }
        if (fd === 1 || fd === 2) {
            const lines = (pending[fd] + text).split('\n');
            pending[fd] = lines.pop();
            const out = fd === 2 ? console.error : console.log;
            lines.forEach((line) => out(line));
        }
        view().setUint32(written, total, true);
        return 0;
    }

    const wasi = {
        environ_get: () => 0,
        environ_sizes_get: (count, size) => {
            view().setUint32(count, 0, true);
            view().setUint32(size, 0, true);
            return 0;
        },
        clock_time_get: (_id, _precision, out) => {
            view().setBigUint64(out, BigInt(Math.round(performance.now() * 1e6)), true);
            return 0;
        },
        random_get: (buf, len) => {
            crypto.getRandomValues(heap().subarray(buf, buf + len));
            return 0;
        },
        fd_write: write,
        proc_exit: (code) => {
            throw new Error('wasm proc_exit(' + code + ')');
        },
        fd_close: () => EBADF,
        fd_fdstat_get: () => EBADF,
        fd_fdstat_set_flags: () => EBADF,
        fd_prestat_get: () => EBADF,
        fd_prestat_dir_name: () => EBADF,
        fd_read: () => EBADF,
        fd_renumber: () => EBADF,
        fd_seek: () => EBADF,
        path_open: () => ENOSYS,
        path_remove_directory: () => ENOSYS,
        path_rename: () => ENOSYS,
        path_unlink_file: () => ENOSYS,
    };

    miniquad_add_plugin({
        register_plugin: (importObject) => {
            importObject.wasi_snapshot_preview1 = wasi;
            // miniquad looks for every import in `env` alone and warns
            // "No fd_write function in gl.js" for each WASI one: the same
            // functions there keep the console clean.
            Object.keys(wasi).forEach((name) => {
                if (!(name in importObject.env)) {
                    importObject.env[name] = wasi[name];
                }
            });
        },
        on_init: () => {
            if (wasm_exports.__wasm_call_ctors) {
                wasm_exports.__wasm_call_ctors();
            }
        },
        name: 'ember_wasi_shim',
        version: 1,
    });
})();
