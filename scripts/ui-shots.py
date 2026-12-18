#!/usr/bin/env python3
"""Pictures of every piece of the editor's UI, in both themes.

    python3 scripts/ui-shots.py <game folder> [--scene scenes/main.escene]
        [--select Player] [--file art/hero.png] [--out target/ui-shots]

Runs the editor once per state (the scene, each dialog, each bottom tab,
the Project tab, Play, the start screen), in Ember Dark and Ember Light,
saves each window as a PNG, and cuts it into its parts (the top bar, the
docks, the scene view, the floating bars, the dialog) with the rects the
editor writes under EMBER_EDITOR_PARTS. An index.html shows them all.

Needs: a built editor (`cargo build -p ember-editor`), a display, and
Pillow (`pip install pillow`). Each run uses a scratch editor home, so
your own editor settings and recent games are not touched.
"""

import argparse
import concurrent.futures
import html
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

try:
    from PIL import Image
except ImportError:
    sys.exit("ui-shots: needs Pillow (pip install pillow)")

ROOT = Path(__file__).resolve().parent.parent
THEMES = {"dark": "ember-dark", "light": "ember-light"}

# Each state: its name, a title, the environment that opens it, and the
# parts worth cutting out of it ("window" is the whole picture).
EDITOR_PARTS = [
    "top-bar", "left-dock", "scene-view", "right-dock", "bottom-dock",
    "bottom-strip", "status-bar", "zoom-bar", "tool-strip",
]


def states(args):
    yield ("editor", "The editor", {}, ["window", *EDITOR_PARTS])
    for d, title in [
        ("add-node", "Add Node"),
        ("project-general", "Project Settings: General"),
        ("project-input", "Project Settings: Input"),
        ("editor-general", "Editor Settings: General"),
        ("editor-appearance", "Editor Settings: Appearance"),
        ("editor-layout", "Editor Settings: Layout"),
        ("unsaved", "Unsaved changes"),
    ]:
        yield (f"dialog-{d}", title, {"EMBER_EDITOR_DIALOG": d}, ["dialog"])
    for tab in ["output", "console", "shell", "profiler"]:
        yield (f"bottom-{tab}", f"Bottom dock: {tab.title()}",
               {"EMBER_EDITOR_BOTTOM": tab}, ["bottom-dock"])
    yield ("bottom-console-lines", "Bottom dock: Console with lines",
           {"EMBER_EDITOR_BOTTOM": "console", "EMBER_EDITOR_CONSOLE": CONSOLE_LINES},
           ["bottom-dock"])
    if args.file:
        yield ("project-tab", "Project tab", {"EMBER_EDITOR_PROJECT": args.file},
               ["left-dock"])
        yield ("project-menu", "Project tab: a file's menu",
               {"EMBER_EDITOR_PROJECT": args.file, "EMBER_EDITOR_PROJECT_MENU": "1"},
               ["left-dock"])
    yield ("play", "Playing in the editor", {"EMBER_EDITOR_PLAY": "1"},
           ["window", "top-bar", "left-dock", "right-dock"])
    yield ("play-menu", "The Play menu", {"EMBER_EDITOR_PLAY_MENU": "1"}, ["window"])
    if args.select:
        yield ("option-list", "Inspector: a dropdown's list (pause setting)",
               {"EMBER_EDITOR_OPTION_LIST": "process_mode"}, ["window", "right-dock"])
        yield ("row-menu", "Scene tree: a row's menu", {"EMBER_EDITOR_ROW_MENU": "1"},
               ["window", "left-dock"])


# What the Console's picture with lines types: a value, prints, a chunk,
# an error and a reply long enough to wrap. Any game answers them.
CONSOLE_LINES = "\n".join([
    "#editor.nodes()",
    "for i = 1, 2 do print(\"line \" .. i) end",
    "editor.set(\"Nobody\", \"position\", vec2(0, 0))",
    "string.rep(\"a long reply wraps at the strip's edge \", 6)",
    "scene()",
])


START_STATES = [
    ("start", "Start screen", {}),
    ("start-new-game", "Start screen: New Game", {"EMBER_EDITOR_DIALOG": "new-game"}),
    ("start-open-game", "Start screen: Open Game", {"EMBER_EDITOR_DIALOG": "open-game"}),
]


# The folders of the made-up home the pictures show.
SAMPLE_HOME = ["Desktop", "Documents", "Downloads", "Games/Coin Run", "Games/Night Garden",
               "Music", "Pictures"]


def editor_binary():
    exe = ROOT / "target" / "debug" / ("ember-editor.exe" if os.name == "nt" else "ember-editor")
    if not exe.is_file():
        sys.exit(f"ui-shots: no editor at {exe}: run `cargo build -p ember-editor` first")
    return exe


def shoot(exe, cwd, argv, env_extra, theme, out_png, parts_json, frame):
    """Run the editor until frame `frame`, save it to `out_png`."""
    home = Path(tempfile.mkdtemp(prefix="ui-shots-home-"))
    try:
        (home / "settings.json").write_text(json.dumps({"appearance": {"theme": theme}}))
        # A made-up home folder: the Open Game browser starts there, so
        # the pictures never show the real one's folders.
        user = home / "home"
        for folder in SAMPLE_HOME:
            (user / folder).mkdir(parents=True, exist_ok=True)
        (user / "Games" / "Coin Run" / "game.eproject").write_text("")
        (user / "Games" / "Night Garden" / "game.eproject").write_text("")
        env = dict(os.environ)
        for k in [k for k in env if k.startswith("EMBER_EDITOR_")]:
            del env[k]
        env.update(env_extra)
        env["EMBER_EDITOR_HOME"] = str(home)
        env["HOME"] = str(user)
        env["EMBER_SCREENSHOT"] = str(out_png)
        env["EMBER_SCREENSHOT_FRAME"] = str(frame)
        if parts_json:
            env["EMBER_EDITOR_PARTS"] = str(parts_json)
        subprocess.run([str(exe), *argv], cwd=cwd, env=env, timeout=90,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    finally:
        shutil.rmtree(home, ignore_errors=True)
    return out_png.is_file()


def cut(png, parts_json, wanted, out_dir, stem):
    """The parts of `png` named in `wanted`, saved beside it."""
    saved = []
    image = Image.open(png)
    if "window" in wanted:
        saved.append(("window", png.name))
    if not parts_json or not parts_json.is_file():
        return saved
    data = json.loads(parts_json.read_text())
    scale = image.width / data["window"][0]
    for name in wanted:
        rect = data["parts"].get(name)
        if name == "window" or not rect:
            continue
        x, y, w, h = (round(v * scale) for v in rect)
        file = f"{stem}-{name}.png"
        image.crop((x, y, x + w, y + h)).save(out_dir / file)
        saved.append((name, file))
    return saved


def embedded(path):
    """A picture as a WebP data: URI, for a page that must carry its own
    pictures (a Claude artifact loads no picture by path)."""
    import base64
    import io
    from PIL import Image
    buf = io.BytesIO()
    Image.open(path).save(buf, "WEBP", quality=90, method=6)
    return "data:image/webp;base64," + base64.b64encode(buf.getvalue()).decode()


def page(sections, out_dir, label, inline=False):
    """index.html: each state, its parts, dark and light side by side.
    `inline` puts the pictures in the page, so it works on its own."""
    src = (lambda f: embedded(out_dir / f)) if inline else html.escape
    nav = "".join(f'<a href="#{n}">{html.escape(t)}</a>' for n, t, _ in sections)
    body = []
    for name, title, shots in sections:
        parts = list(dict.fromkeys(p for t in THEMES for p, _ in shots.get(t, [])))
        cells = []
        for part in parts:
            figs = "".join(
                f'<figure data-theme-shot="{t}"><button type="button" class="zoom" '
                f'aria-label="Enlarge {html.escape(title)}, {html.escape(part)}, {t}">'
                f'<img src="{src(f)}" loading="lazy" alt="{html.escape(title)}, '
                f'{html.escape(part)}, {t} theme"></button><figcaption>{t}</figcaption></figure>'
                for t in THEMES for p, f in shots.get(t, []) if p == part)
            heading = "" if part == "window" else f"<h3>{html.escape(part.replace('-', ' '))}</h3>"
            cells.append(f'<div class="part">{heading}<div class="pair">{figs}</div></div>')
        body.append(f'<section id="{name}"><h2>{html.escape(title)}</h2>{"".join(cells)}</section>')
    count = sum(len(v) for _, _, s in sections for v in s.values())
    (out_dir / "index.html").write_text(f"""<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Ember editor UI</title>
<meta name="claude:search" content="Screenshots of every piece of the Ember game editor's interface, in its dark and light themes side by side: the top bar, docks, scene view, floating bars, each dialog, the bottom dock's tabs, the Project tab, Play and the start screen. Filter to one theme and click a picture to see it full size. A UI gallery or screenshot review sheet.">
<style>
:root{{color-scheme:light dark;--bg:light-dark(#f4f2ee,#14161b);--panel:light-dark(#fff,#1c1f26);--ink:light-dark(#1d2027,#e8eaef);--dim:light-dark(#646b77,#99a0ac);--line:light-dark(#dedad3,#2b2f38);--accent:#f0892c}}
:root[data-theme=light]{{color-scheme:light}}:root[data-theme=dark]{{color-scheme:dark}}
*{{box-sizing:border-box;min-width:0}}
body{{margin:0;background:var(--bg);color:var(--ink);font:16px/1.55 "Inter",system-ui,sans-serif;overflow-x:clip}}
header{{background:#14161b;color:#e8eaef;padding:28px max(16px,calc((100% - 1240px)/2)) 20px}}
h1{{margin:0;font-size:clamp(28px,5vw,44px);line-height:1.05;font-weight:700}}
h1 span{{color:var(--accent)}}
header p{{margin:8px 0 0;color:#99a0ac;font-size:15px}}
.bar{{background:var(--bg);border-bottom:1px solid var(--line);padding:14px max(16px,calc((100% - 1240px)/2));display:flex;gap:12px 20px;align-items:flex-start;flex-wrap:wrap}}
.bar nav{{display:flex;flex-wrap:wrap;gap:6px;flex:1 1 480px;font-size:14px}}
.bar nav a{{flex:none;white-space:nowrap;color:var(--ink);text-decoration:none;border:1px solid var(--line);border-radius:999px;padding:5px 12px;background:var(--panel)}}
.bar nav a:hover{{border-color:var(--accent);color:var(--accent)}}
.seg{{position:sticky;top:12px}}
.seg{{display:flex;border:1px solid var(--line);border-radius:8px;overflow:hidden}}
.seg button{{font:inherit;font-size:14px;border:0;background:var(--panel);color:var(--ink);padding:0 14px;min-height:44px;cursor:pointer}}
.seg button[aria-pressed=true]{{background:var(--accent);color:#1a1205}}
main{{padding:8px max(16px,calc((100% - 1240px)/2)) 48px}}
section{{padding:20px 0;border-bottom:1px solid var(--line)}}
h2{{font-size:20px;margin:0 0 10px}}
h3{{font-size:14px;font-weight:600;color:var(--dim);margin:14px 0 6px}}
h3::first-letter{{text-transform:uppercase}}
.pair{{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,340px),1fr));gap:14px;align-items:start}}
figure{{margin:0}}
.zoom{{display:block;width:100%;padding:0;border:1px solid var(--line);border-radius:8px;overflow:hidden;background:var(--panel);cursor:zoom-in}}
.zoom:focus-visible{{outline:2px solid var(--accent);outline-offset:2px}}
img{{display:block;width:100%;height:auto}}
figcaption{{font-size:13px;color:var(--dim);margin-top:4px}}
body.only-dark [data-theme-shot=light],body.only-light [data-theme-shot=dark]{{display:none}}
dialog{{border:0;padding:0;background:transparent;max-width:96vw;max-height:94vh}}
dialog::backdrop{{background:rgb(8 9 12/.85)}}
dialog img{{max-width:96vw;max-height:94vh;width:auto;cursor:zoom-out}}
</style></head><body>
<header><h1>Ember editor <span>UI</span></h1><p>{count} pictures, dark and light, {html.escape(label)}</p></header>
<div class="bar"><nav aria-label="Sections">{nav}</nav>
<div class="seg" role="group" aria-label="Themes shown">
<button type="button" data-show="both" aria-pressed="true">Both</button><button type="button" data-show="dark" aria-pressed="false">Dark</button><button type="button" data-show="light" aria-pressed="false">Light</button></div></div>
<main>{"".join(body)}</main>
<dialog id="big"><img alt=""></dialog>
<script>{{
const big=document.getElementById('big'),bigImg=big.querySelector('img');
document.querySelectorAll('.zoom').forEach(b=>b.addEventListener('click',()=>{{const i=b.querySelector('img');bigImg.src=i.src;bigImg.alt=i.alt;big.showModal()}}));
big.addEventListener('click',()=>big.close());
const seg=document.querySelectorAll('.seg button');
seg.forEach(b=>b.addEventListener('click',()=>{{seg.forEach(x=>x.setAttribute('aria-pressed',x===b));document.body.classList.remove('only-dark','only-light');if(b.dataset.show!=='both')document.body.classList.add('only-'+b.dataset.show)}}));
}}</script>
</body></html>
""")


def git_label():
    """Which build the pictures show: the commit and the day."""
    try:
        commit = subprocess.run(["git", "rev-parse", "--short", "HEAD"], cwd=ROOT,
                                capture_output=True, text=True, check=True).stdout.strip()
    except (OSError, subprocess.CalledProcessError):
        commit = "an unknown build"
    import datetime
    return f"from {commit}, {datetime.date.today().isoformat()}"


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("game", help="a game folder (with game.eproject)")
    ap.add_argument("--scene", default=None, help="the scene to open (default: the game's main scene)")
    ap.add_argument("--select", default=None, help="a node to select, e.g. Player")
    ap.add_argument("--file", default=None, help="a file to show in the Project tab, e.g. art/hero.png")
    ap.add_argument("--out", default=str(ROOT / "target" / "ui-shots"))
    ap.add_argument("--frame", type=int, default=30, help="the frame pictured (default 30)")
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--inline", action="store_true",
                    help="put the pictures in index.html (WebP), so the page works alone, "
                         "e.g. as a Claude artifact")
    args = ap.parse_args()

    exe = editor_binary()
    game = Path(args.game).resolve()
    if not (game / "game.eproject").is_file():
        sys.exit(f"ui-shots: {game} has no game.eproject")
    out = Path(args.out).resolve()
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    argv = [args.scene] if args.scene else ["."]
    common = {"EMBER_EDITOR_SELECT": args.select} if args.select else {}

    jobs = []
    for name, title, env, wanted in states(args):
        for t, theme in THEMES.items():
            jobs.append((name, title, t, theme, {**common, **env}, wanted, game, argv))
    for name, title, env in START_STATES:
        for t, theme in THEMES.items():
            jobs.append((name, title, t, theme, env, ["window"], ROOT, []))

    def run(job):
        name, title, t, theme, env, wanted, cwd, run_argv = job
        stem = f"{name}-{t}"
        png, parts = out / f"{stem}.png", out / f"{stem}.json"
        ok = shoot(exe, cwd, run_argv, env, theme, png, parts, args.frame)
        saved = cut(png, parts, wanted, out, stem) if ok else []
        parts.unlink(missing_ok=True)
        if ok and "window" not in wanted:
            png.unlink()
        print(f"  {'ok ' if ok else 'FAILED'} {stem}" + ("" if ok else " (no picture)"))
        return name, title, t, saved

    print(f"ui-shots: {len(jobs)} pictures into {out}")
    results = {}
    titles = {}
    with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
        for name, title, t, saved in pool.map(run, jobs):
            titles[name] = title
            results.setdefault(name, {})[t] = saved
    order = [n for n, *_ in states(args)] + [n for n, *_ in START_STATES]
    page([(n, titles[n], results.get(n, {})) for n in order if n in titles], out, git_label(), args.inline)
    failed = sum(1 for n in results.values() for t in THEMES if not n.get(t))
    print(f"ui-shots: {out / 'index.html'}" + (f" ({failed} failed)" if failed else ""))
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
