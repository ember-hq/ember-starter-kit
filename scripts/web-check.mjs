#!/usr/bin/env node
// Plays web builds of ember-player in headless Chromium, Firefox and WebKit
// (Playwright) and checks what a browser must do for a v0.4 game: the page
// loads, the console stays clean, frames run, keys reach the game, a save
// survives a reload, the profiler's clock works, and what each browser does
// with fullscreen, the clipboard, a paste and gamepads.
//
// Usage (`make web-check` builds the two games first):
//     node scripts/web-check.mjs [options] [<build folder>…]
//
//   <build folder>       a `scripts/build-player-web.sh` output
//                        (default: target/player-web/demo and
//                        target/player-web/webcheck)
//   --browsers <list>    chromium,firefox,webkit (default: all three)
//   --out <dir>          screenshots and results.json (default: target/web-check)
//   --strict             a browser that cannot start fails the check
//
// The webcheck game (crates/ember-player/webcheck) prints `webcheck:` lines
// that this script reads; any other game gets the general checks only.
//
// Playwright: `playwright-core` (or `playwright`) from node's usual lookup or
// from target/web-check/node_modules, where `make web-check` installs it.
// Browsers: `npx playwright-core install chromium firefox webkit` once. On
// a macOS newer than that Playwright knows, WebKit may want the build of an
// older one: PLAYWRIGHT_HOST_PLATFORM_OVERRIDE=mac14-arm64 (Playwright's own).
// Exit status: 0 when every check passed, 1 when one failed, 2 on bad usage.

import { createRequire } from 'node:module';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const ALL_BROWSERS = ['chromium', 'firefox', 'webkit'];

// ─── Options ───

function usage(code) {
    const text = fs.readFileSync(fileURLToPath(import.meta.url), 'utf8')
        .split('\n').slice(1, 27).map((l) => l.replace(/^\/\/ ?/, '')).join('\n');
    console.log(text);
    process.exit(code);
}

const options = { browsers: ALL_BROWSERS, out: path.join(ROOT, 'target/web-check'), strict: false, builds: [] };
const args = process.argv.slice(2);
while (args.length > 0) {
    const arg = args.shift();
    if (arg === '-h' || arg === '--help') usage(0);
    else if (arg === '--browsers') options.browsers = (args.shift() || '').split(',').filter(Boolean);
    else if (arg === '--out') options.out = path.resolve(args.shift() || '');
    else if (arg === '--strict') options.strict = true;
    else if (arg.startsWith('-')) { console.error(`unknown option ${arg}`); usage(2); }
    else options.builds.push(path.resolve(arg));
}
if (options.builds.length === 0) {
    options.builds = ['demo', 'webcheck'].map((g) => path.join(ROOT, 'target/player-web', g));
}
for (const b of options.browsers) {
    if (!ALL_BROWSERS.includes(b)) { console.error(`unknown browser ${b}`); usage(2); }
}
for (const dir of options.builds) {
    if (!fs.existsSync(path.join(dir, 'index.html'))) {
        console.error(`no web build in ${dir}: run scripts/build-player-web.sh <game> first`);
        process.exit(2);
    }
}
fs.mkdirSync(options.out, { recursive: true });

async function loadPlaywright() {
    const local = createRequire(path.join(ROOT, 'target/web-check/package.json'));
    for (const name of ['playwright-core', 'playwright']) {
        try { return await import(name); } catch { /* next */ }
        try { return local(name); } catch { /* next */ }
    }
    console.error('Playwright is missing: `make web-check` installs playwright-core in target/web-check,');
    console.error('or run `npm install --prefix target/web-check playwright-core`.');
    process.exit(2);
}

// ─── A static server for one build ───

const TYPES = {
    '.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.wasm': 'application/wasm',
    '.png': 'image/png', '.ogg': 'audio/ogg', '.wav': 'audio/wav', '.mp3': 'audio/mpeg',
    '.ttf': 'font/ttf', '.json': 'application/json',
};

function serve(dir) {
    const server = http.createServer((req, res) => {
        const url = decodeURIComponent(new URL(req.url, 'http://x').pathname);
        if (url === '/favicon.ico') { res.writeHead(204); res.end(); return; }
        const file = path.join(dir, url === '/' ? 'index.html' : url);
        if (!file.startsWith(dir + path.sep)) { res.writeHead(403); res.end(); return; }
        fs.readFile(file, (err, data) => {
            if (err) { res.writeHead(404); res.end(); return; }
            res.writeHead(200, { 'content-type': TYPES[path.extname(file)] || 'text/plain; charset=utf-8' });
            res.end(data);
        });
    });
    return new Promise((ok) => server.listen(0, '127.0.0.1', () => ok(server)));
}

// ─── Pictures: how many colours a screenshot has (a blank page has one) ───

function pngColours(buffer) {
    let at = 8;
    let width = 0, height = 0, type = 0;
    const idat = [];
    while (at < buffer.length) {
        const len = buffer.readUInt32BE(at);
        const kind = buffer.toString('ascii', at + 4, at + 8);
        const data = buffer.subarray(at + 8, at + 8 + len);
        if (kind === 'IHDR') { width = data.readUInt32BE(0); height = data.readUInt32BE(4); type = data[9]; }
        if (kind === 'IDAT') idat.push(data);
        at += 12 + len;
    }
    const bpp = type === 6 ? 4 : 3;
    const raw = zlib.inflateSync(Buffer.concat(idat));
    const stride = width * bpp;
    const rows = Buffer.alloc(height * stride);
    for (let y = 0; y < height; y++) {
        const filter = raw[y * (stride + 1)];
        for (let x = 0; x < stride; x++) {
            const v = raw[y * (stride + 1) + 1 + x];
            const a = x >= bpp ? rows[y * stride + x - bpp] : 0;
            const b = y > 0 ? rows[(y - 1) * stride + x] : 0;
            const c = x >= bpp && y > 0 ? rows[(y - 1) * stride + x - bpp] : 0;
            let p = 0;
            if (filter === 1) p = a;
            else if (filter === 2) p = b;
            else if (filter === 3) p = (a + b) >> 1;
            else if (filter === 4) {
                const e = a + b - c;
                const pa = Math.abs(e - a), pb = Math.abs(e - b), pc = Math.abs(e - c);
                p = pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
            }
            rows[y * stride + x] = (v + p) & 0xff;
        }
    }
    const seen = new Set();
    for (let i = 0; i < rows.length; i += bpp * 7) {
        seen.add((rows[i] << 16) | (rows[i + 1] << 8) | rows[i + 2]);
    }
    return seen.size;
}

// ─── One browser, one build ───

// Counts animation frames (the game draws in them), and notes what the
// game gives the Clipboard API, which a headless page may not read back.
const PAGE_HOOKS = `
    window.__frames = 0;
    const raf = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = (cb) => raf((t) => { window.__frames++; cb(t); });
    if (navigator.clipboard && navigator.clipboard.writeText) {
        const write = navigator.clipboard.writeText.bind(navigator.clipboard);
        navigator.clipboard.writeText = (text) => {
            window.__copied = text;
            window.__copies = window.__copies || [];
            return write(text).then(
                () => { window.__copies.push('written'); },
                (e) => { window.__copies.push('refused (' + e.name + ')'); throw e; });
        };
    }
`;

const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));

class Run {
    constructor(browser, game) {
        this.browser = browser;
        this.game = game;
        this.checks = [];
        this.notes = [];
    }
    check(name, ok, detail = '') {
        this.checks.push({ name, ok: !!ok, detail: String(detail) });
    }
    note(name, detail) {
        this.notes.push({ name, detail: String(detail) });
    }
}

async function play(pw, browserName, build, url) {
    const game = path.basename(build);
    const run = new Run(browserName, game);
    let browser;
    try {
        browser = await pw[browserName].launch({ timeout: 60000 });
    } catch (e) {
        return { notRun: String(e).split('\n')[0] };
    }
    run.version = browser.version();
    try {
        const context = await browser.newContext({ viewport: { width: 960, height: 540 } });
        if (browserName === 'chromium') {
            await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: new URL(url).origin });
        }
        await context.addInitScript(PAGE_HOOKS);
        const page = await context.newPage();
        const lines = [];
        const problems = [];
        page.on('console', (m) => {
            const text = m.text();
            if (text.startsWith('webcheck:')) lines.push(text.split('\t').slice(1));
            if (m.type() === 'error') problems.push(`console error: ${text}`);
            else if (m.type() === 'warning' && text.includes('⚠️')) problems.push(`engine warning: ${text}`);
            else if (m.type() === 'warning') run.note('console warning', text);
        });
        page.on('pageerror', (e) => problems.push(`page error: ${e.message}`));
        page.on('crash', () => problems.push('the page crashed'));
        page.on('requestfailed', (r) => problems.push(`request failed: ${r.url()}`));
        page.on('response', (r) => { if (r.status() >= 400) problems.push(`HTTP ${r.status()}: ${r.url()}`); });

        const scripted = game === 'webcheck';
        const line = (key) => lines.find((l) => l[0] === key);
        const waitFor = async (test, ms) => {
            for (const end = Date.now() + ms; Date.now() < end; await sleep(100)) {
                if (await test()) return true;
            }
            return !!(await test());
        };

        // Load.
        const response = await page.goto(url);
        run.check('page loads', response && response.ok(), response ? response.status() : 'no response');
        const runs = await waitFor(async () => (await page.evaluate(() => window.__frames)) > 30, 20000)
            .then(() => page.evaluate(() => window.__frames));
        const unsupported = await page.evaluate(() => getComputedStyle(document.getElementById('error')).display !== 'none');
        run.check('WebGL page shown (not the "cannot run" message)', !unsupported);
        if (scripted) await waitFor(() => line('frames'), 15000);

        // Frames: animation frames tick, and the canvas is a picture.
        const before = await page.evaluate(() => window.__frames);
        await sleep(1000);
        const after = await page.evaluate(() => window.__frames);
        run.check('frames run', after - before >= 20, `${after - before} frames in 1 s (${runs} at start)`);
        const shot = path.join(options.out, `${browserName}-${game}.png`);
        const picture = await page.screenshot({ path: shot });
        const colours = pngColours(picture);
        run.check('the canvas draws (screenshot not blank)', colours >= 8, `${colours} colours, ${path.relative(ROOT, shot)}`);

        if (scripted) {
            // Save kit and storage, first run.
            run.check('save kit: first read is empty', line('save-read') && line('save-read')[1] === '0', (line('save-read') || []).join(' '));
            run.check('save kit: write', line('save-write') && line('save-write')[1] === 'true');
            run.check('save kit: save code and import', line('save-code') && line('save-code')[1] === 'EMBER1.'
                && line('save-import') && line('save-import')[1] === 'true', `${(line('save-code') || []).join(' ')}; ${(line('save-import') || []).join(' ')}`);
            run.check('storage: set and get', line('storage') && line('storage')[1] === 'true' && line('storage')[2] === '1');
            run.check('gamepads: none, no crash', line('gamepads') && line('gamepads')[1] === '0', (line('gamepads') || []).join(' '));
            const frames = line('frames') || [];
            run.check('perf.frame(): fps and draw calls', frames[2] === 'true' && frames[3] === 'true', frames.join(' '));
            run.check('perf.clock()', line('clock') && line('clock')[1] === 'true', (line('clock') || []).join(' '));
            run.check('shadows on', line('shadows') && line('shadows')[1] === 'true');

            // Keys.
            await page.keyboard.down('ArrowRight');
            await sleep(300);
            await page.keyboard.up('ArrowRight');
            run.check('keyboard reaches the game', await waitFor(() => lines.some((l) => l[0] === 'key' && l[1] === 'right'), 3000));
            const moved = path.join(options.out, `${browserName}-${game}-moved.png`);
            await page.screenshot({ path: moved });

            // A paste.
            const pasted = await page.evaluate(() => {
                try {
                    const data = new DataTransfer();
                    data.setData('text/plain', 'pasted line');
                    window.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true }));
                    return 'sent';
                } catch (e) {
                    return String(e);
                }
            });
            const gotPaste = await waitFor(() => lines.some((l) => l[0] === 'pasted' && l[1] === 'pasted line'), 3000);
            run.check('input.pasted() gets a paste', gotPaste, pasted);

            // Fullscreen and the clipboard, asked on Space (a key press is
            // the user activation both need).
            await page.keyboard.press('Space');
            await waitFor(() => lines.some((l) => l[0] === 'key' && l[1] === 'act'), 3000);
            const full = await waitFor(() => lines.some((l) => l[0] === 'fullscreen' && l[1] === 'true'), 3000);
            const element = await page.evaluate(() => (document.fullscreenElement ? document.fullscreenElement.id : null));
            run.note('fullscreen on Space', full ? `granted (${element})` : `not granted headless (fullscreenElement ${element})`);
            await waitFor(async () => page.evaluate(() => window.__copies), 2000);
            const copied = await page.evaluate(() => window.__copied);
            run.check('clipboard.copy reaches the Clipboard API', copied === 'ember web check 1', `writeText("${copied}")`);
            // A copy the page refused is tried again on the next key.
            await page.keyboard.press('Backspace');
            await sleep(300);
            const copies = await page.evaluate(() => (window.__copies || []).join(', then '));
            const read = await page.evaluate(async () => {
                try {
                    return `read back "${await navigator.clipboard.readText()}"`;
                } catch (e) {
                    return `not readable headless (${e.name})`;
                }
            });
            run.note('clipboard on Space', `writeText ${copies || 'pending'}; ${read}`);
            if (full) {
                run.check('leaves fullscreen', await waitFor(() => lines.some((l) => l[0] === 'fullscreen' && l[1] === 'false'), 3000));
            }

            // Reload: the save must still be there.
            const keys = await page.evaluate(() => Object.keys(localStorage).length);
            lines.length = 0;
            await page.reload();
            await waitFor(() => line('save-read'), 20000);
            const second = line('save-read') || [];
            run.check('save survives a reload (localStorage)', second[1] === '1', `${keys} localStorage keys; read after reload: ${second.join(' ')}`);
            await waitFor(() => line('frames'), 10000);
        } else {
            // A game without the webcheck lines: a key must not break it.
            await page.keyboard.down('ArrowRight');
            await sleep(500);
            await page.keyboard.up('ArrowRight');
            const still = await page.evaluate(() => window.__frames);
            await sleep(500);
            run.check('frames still run after a key', (await page.evaluate(() => window.__frames)) > still);
        }

        run.check('no console errors, page errors or engine warnings', problems.length === 0, problems.join(' | '));
        await context.close();
    } catch (e) {
        run.check('the run finished', false, String(e).split('\n')[0]);
    } finally {
        await browser.close();
    }
    return run;
}

// ─── Main ───

const pw = await loadPlaywright();
const results = [];
const notRun = {};
for (const build of options.builds) {
    const server = await serve(build);
    const url = `http://127.0.0.1:${server.address().port}/index.html`;
    for (const browserName of options.browsers) {
        if (notRun[browserName]) continue;
        process.stdout.write(`… ${browserName} × ${path.basename(build)}\n`);
        const run = await play(pw, browserName, build, url);
        if (run.notRun) notRun[browserName] = run.notRun;
        else results.push(run);
    }
    server.close();
}

let failed = 0;
for (const run of results) {
    console.log(`\n${run.browser} ${run.version} × ${run.game}`);
    for (const c of run.checks) {
        if (!c.ok) failed++;
        console.log(`  ${c.ok ? 'ok  ' : 'FAIL'} ${c.name}${c.detail ? `  (${c.detail})` : ''}`);
    }
    const seen = new Set();
    for (const n of run.notes) {
        const key = `${n.name}: ${n.detail}`;
        if (seen.has(key)) continue;
        seen.add(key);
        console.log(`  note ${key}`);
    }
}
for (const [name, why] of Object.entries(notRun)) {
    console.log(`\n${name}: NOT RUN, the browser did not start (${why})`);
    if (why.includes("Executable doesn't exist")) {
        console.log('  `npx playwright-core install` installs the browsers this Playwright expects.');
    }
}
fs.writeFileSync(path.join(options.out, 'results.json'), JSON.stringify({ results, notRun }, null, 2));
console.log(`\n${failed === 0 ? '✅' : '❌'} ${failed} failed checks; ${results.length} runs; screenshots in ${path.relative(ROOT, options.out)}`);
process.exit(failed > 0 || (options.strict && Object.keys(notRun).length > 0) ? 1 : 0);
