-- Each feature the web check reads prints one `webcheck:` line.
local frames = 0
local runs = 0
local was_fullscreen = false

local function say(...)
  print("webcheck:", ...)
end

function ready(self)
  -- The save kit (ADR-094): a run count that must survive a reload.
  saves.setup({ version = 1, backups = 2 })
  local data, damaged = saves.read("check")
  runs = (data and data.runs or 0) + 1
  say("save-read", data and data.runs or 0, damaged)
  say("save-write", saves.write("check", { runs = runs }))
  local code = saves.code("check")
  say("save-code", code ~= nil and string.sub(code, 1, 7) or "none")
  say("save-import", saves.import("check-copy", code or ""))
  say("storage", storage.set("plain", runs), storage.get("plain"))
  -- Gamepads (ADR-095): none plugged in, so empty, and no crash.
  say("gamepads", #input.gamepads(), input.stick("left").x, input.trigger("right"))
  say("shadows", tree.shadows())
  tree.find("Runs").text = "run " .. runs
end

function process(self, dt)
  frames += 1
  if frames == 20 then
    perf.frame() -- reading turns the profiler on: zeros this time
  end
  if frames == 30 then
    local f = perf.frame()
    say("frames", frames, f.fps > 0, f.draw_calls > 0, f.nodes)
    local t = perf.clock()
    say("clock", t ~= nil and t >= 0)
  end
  if input.pressed("right") then
    say("key", "right")
  end
  if input.pressed("act") then
    say("key", "act")
    clipboard.copy("ember web check " .. runs)
    window.set_fullscreen(true)
  end
  if input.pressed("back") then
    say("key", "back")
    window.set_fullscreen(false)
  end
  local fullscreen = window.is_fullscreen()
  if fullscreen ~= was_fullscreen then
    say("fullscreen", fullscreen)
    was_fullscreen = fullscreen
  end
  local pasted = input.pasted()
  if pasted then
    say("pasted", pasted)
  end
end
