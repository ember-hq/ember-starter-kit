// crates/ember-render/macroquad/web/ember_platform.js
//
// Miniquad JS plugin for what a game asks of its page (ADR-093):
// fullscreen, copying text, taking pasted text, saving a file, taking
// files in (dropped on the page or picked), and reading gamepads
// (ADR-095), without wasm-bindgen.
// The shared web build (`scripts/build-web.sh`) copies it next to the
// game's index.html. Load it AFTER mq_js_bundle.js (it calls
// `miniquad_add_plugin`) and BEFORE `load("<game>.wasm")`.
//
// Browsers allow fullscreen, copying and the picker only just after a
// click or a key.
// A request made when the page may not is kept and done on the player's
// next click, tap or key.
//
// Imports provided (strings are NUL-terminated UTF-8):
//   ember_platform_set_fullscreen(on)          on: 0 or 1
//   ember_platform_is_fullscreen()          -> i32  1 if the page is fullscreen
//   ember_platform_copy(text)
//   ember_platform_paste_len()              -> i32  byte length, -1 if nothing pasted
//   ember_platform_take_paste(out, out_len) -> i32  bytes written, -1 on error
//   ember_platform_save(name, text)                 a download named `name`
//   ember_platform_pick(accept)                     the file picker ("" = any file)
//   ember_platform_file_len()               -> i32  next file's byte length, -1 if none
//   ember_platform_take_file(out, out_len)  -> i32  its name, a NUL, its text
//   ember_platform_pads(out, max)           -> i32  pads written, each 28 bytes:
//                                                   u32 button mask (standard layout),
//                                                   f32 left x, y, right x, y, triggers
//   ember_platform_pad_names(out, out_len)  -> i32  their names, one per line

(function () {
    if (typeof miniquad_add_plugin !== 'function') {
        console.error('ember_platform.js must be loaded AFTER mq_js_bundle.js');
        return;
    }

    const decoder = new TextDecoder('utf-8');
    const encoder = new TextEncoder();

    function heap() {
        return new Uint8Array(wasm_memory.buffer);
    }

    function cString(ptr) {
        const mem = heap();
        let end = ptr;
        while (end < mem.length && mem[end] !== 0) {
            end++;
        }
        return decoder.decode(mem.subarray(ptr, end));
    }

    // Requests waiting for the player's next click, tap or key.
    let waiting = [];

    function attempt(action, last) {
        let result;
        try {
            result = action();
        } catch (e) {
            result = Promise.reject(e);
        }
        Promise.resolve(result).catch(function (e) {
            if (last) {
                console.warn('ember_platform:', e);
            } else {
                waiting.push(function () { attempt(action, true); });
            }
        });
    }

    function soon(action) {
        const activation = navigator.userActivation;
        if (activation && !activation.isActive) {
            waiting.push(function () { attempt(action, true); });
        } else {
            attempt(action, false);
        }
    }

    function runWaiting() {
        const now = waiting;
        waiting = [];
        now.forEach(function (action) { action(); });
    }

    ['pointerup', 'touchend', 'keyup'].forEach(function (type) {
        window.addEventListener(type, runWaiting, true);
    });

    function gameCanvas() {
        return document.getElementById('glcanvas') || document.querySelector('canvas');
    }

    function ember_platform_set_fullscreen(on) {
        if (on) {
            soon(function () {
                const canvas = gameCanvas();
                return document.fullscreenElement ? null : canvas.requestFullscreen();
            });
        } else {
            waiting = [];
            if (document.fullscreenElement) {
                document.exitFullscreen().catch(function (e) { console.warn('ember_platform:', e); });
            }
        }
    }

    function ember_platform_is_fullscreen() {
        return document.fullscreenElement ? 1 : 0;
    }

    function copyWithoutClipboardApi(text) {
        const area = document.createElement('textarea');
        area.value = text;
        area.style.position = 'fixed';
        area.style.opacity = '0';
        document.body.appendChild(area);
        area.select();
        const done = document.execCommand('copy');
        area.remove();
        gameCanvas().focus({ preventScroll: true });
        if (!done) {
            throw new Error('copy refused');
        }
    }

    function ember_platform_copy(text_ptr) {
        const text = cString(text_ptr);
        soon(function () {
            if (navigator.clipboard && navigator.clipboard.writeText) {
                // An iframe without `clipboard-write` (itch.io's can be one)
                // refuses the API but still copies the old way.
                return navigator.clipboard.writeText(text).catch(function () {
                    copyWithoutClipboardApi(text);
                });
            }
            copyWithoutClipboardApi(text);
        });
    }

    // Text pasted since the game last took it. Listening in the capture
    // phase sees the paste before miniquad's own handler stops it.
    let pasted = null;
    window.addEventListener('paste', function (event) {
        const data = event.clipboardData || window.clipboardData;
        const text = data ? data.getData('text') : '';
        if (text) {
            pasted = pasted === null ? text : pasted + text;
        }
    }, true);

    function ember_platform_paste_len() {
        return pasted === null ? -1 : encoder.encode(pasted).length;
    }

    function ember_platform_take_paste(out_ptr, out_len) {
        if (pasted === null) {
            return -1;
        }
        const bytes = encoder.encode(pasted);
        if (bytes.length > out_len) {
            console.error('ember_platform_take_paste: ' + bytes.length +
                ' bytes do not fit in ' + out_len);
            return -1;
        }
        heap().set(bytes, out_ptr);
        pasted = null;
        return bytes.length;
    }

    function ember_platform_save(name_ptr, text_ptr) {
        const name = cString(name_ptr);
        const text = cString(text_ptr);
        soon(function () {
            const link = document.createElement('a');
            link.href = URL.createObjectURL(new Blob([text], { type: 'text/plain' }));
            link.download = name;
            document.body.appendChild(link);
            link.click();
            link.remove();
            setTimeout(function () { URL.revokeObjectURL(link.href); }, 10000);
        });
    }

    // Files dropped on the page or picked, each as its name, a NUL and
    // its bytes, until the game takes them. Text checks are the game's.
    const MAX_FILE_BYTES = 4 * 1024 * 1024;
    let files = [];

    function addFile(file) {
        if (file.size > MAX_FILE_BYTES) {
            console.warn('ember_platform: ' + file.name + ': left out, over 4 MB');
            return;
        }
        file.arrayBuffer().then(function (buffer) {
            const name = encoder.encode(file.name.replace(/\0/g, ''));
            const bytes = new Uint8Array(name.length + 1 + buffer.byteLength);
            bytes.set(name, 0);
            bytes.set(new Uint8Array(buffer), name.length + 1);
            files.push(bytes);
        }).catch(function (e) { console.warn('ember_platform:', e); });
    }

    window.addEventListener('drop', function (event) {
        const dropped = event.dataTransfer ? event.dataTransfer.files : [];
        for (const file of dropped) {
            addFile(file);
        }
    }, true);

    let picker = null;

    function ember_platform_pick(accept_ptr) {
        const accept = cString(accept_ptr);
        soon(function () {
            if (picker === null) {
                picker = document.createElement('input');
                picker.type = 'file';
                picker.style.display = 'none';
                picker.addEventListener('change', function () {
                    for (const file of picker.files) {
                        addFile(file);
                    }
                    picker.value = '';
                    gameCanvas().focus({ preventScroll: true });
                });
                document.body.appendChild(picker);
            }
            picker.accept = accept;
            // showPicker refuses outside a click, so the request waits.
            if (picker.showPicker) {
                picker.showPicker();
            } else {
                picker.click();
            }
        });
    }

    function ember_platform_file_len() {
        return files.length === 0 ? -1 : files[0].length;
    }

    function ember_platform_take_file(out_ptr, out_len) {
        if (files.length === 0 || files[0].length > out_len) {
            return -1;
        }
        const bytes = files.shift();
        heap().set(bytes, out_ptr);
        return bytes.length;
    }

    // Gamepads (ADR-095). A browser shows a pad only once a button on it
    // has been pressed, so a pad plugged in before appears on its first press.
    function connectedPads() {
        if (!navigator.getGamepads) {
            return [];
        }
        return Array.from(navigator.getGamepads()).filter(function (p) {
            return p && p.connected;
        });
    }

    function ember_platform_pads(out_ptr, max) {
        const pads = connectedPads().slice(0, max);
        const view = new DataView(wasm_memory.buffer);
        pads.forEach(function (pad, i) {
            const at = out_ptr + i * 28;
            let mask = 0;
            pad.buttons.slice(0, 16).forEach(function (b, k) {
                if (b.pressed) {
                    mask |= 1 << k;
                }
            });
            view.setUint32(at, mask >>> 0, true);
            const axis = function (k) { return pad.axes[k] || 0; };
            const pulled = function (k) { return pad.buttons[k] ? pad.buttons[k].value : 0; };
            [axis(0), axis(1), axis(2), axis(3), pulled(6), pulled(7)].forEach(function (v, k) {
                view.setFloat32(at + 4 + 4 * k, v, true);
            });
        });
        return pads.length;
    }

    function ember_platform_pad_names(out_ptr, out_len) {
        const names = connectedPads().map(function (p) {
            return p.id.replace(/\n/g, ' ');
        }).join('\n');
        let bytes = encoder.encode(names);
        if (bytes.length > out_len) {
            bytes = bytes.subarray(0, out_len);
        }
        heap().set(bytes, out_ptr);
        return bytes.length;
    }

    miniquad_add_plugin({
        register_plugin: function (importObject) {
            importObject.env.ember_platform_set_fullscreen = ember_platform_set_fullscreen;
            importObject.env.ember_platform_is_fullscreen = ember_platform_is_fullscreen;
            importObject.env.ember_platform_copy = ember_platform_copy;
            importObject.env.ember_platform_paste_len = ember_platform_paste_len;
            importObject.env.ember_platform_take_paste = ember_platform_take_paste;
            importObject.env.ember_platform_save = ember_platform_save;
            importObject.env.ember_platform_pick = ember_platform_pick;
            importObject.env.ember_platform_file_len = ember_platform_file_len;
            importObject.env.ember_platform_take_file = ember_platform_take_file;
            importObject.env.ember_platform_pads = ember_platform_pads;
            importObject.env.ember_platform_pad_names = ember_platform_pad_names;
        },
        // Must equal ember_render_macroquad::platform::PLUGIN_VERSION, which
        // the wasm export `ember_platform_crate_version` returns.
        version: 3,
        name: 'ember_platform',
    });
})();
