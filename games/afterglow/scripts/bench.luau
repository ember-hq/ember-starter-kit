-- The Bench: the game's own afterglows and motes on one screen, on a
-- route that hops across it, so the engine's limits can be read in
-- frames. Up / Down: ±50 afterglows · T: trails · M: one script each or
-- one for all · G: ramp · Escape: back.
--
-- With `autorun` on it measures a fixed table, ramps, prints the report
-- and quits (for a performance run: set it in a copy of the project).
local game = require("scripts/game")

export = { autorun = false, quit_at_end = true }

local STEP = 1 / 30
local WINDOW = 120 -- frames in the rolling stats
local COUNTS = { 100, 300, 1000, 2000 }
local SETTLE = 1.0
local MEASURE = 2.0
local RAMP_STEP = 50
local RAMP_EVERY = 1.0
local RAMP_LIMIT_MS = 18.0 -- under about 55 FPS
-- A 50 Hz screen or a capped browser is slower than that with nothing to
-- draw: there, the ramp ends when a frame takes this much longer.
local RAMP_SLOWER = 1.25
local RAMP_MAX = 6000

-- A loop across the screen in hops, 4 s long, like a quick run.
local function hop_route()
  local T = 4.0
  local r = { step = STEP, time = T, x = {}, y = {}, clip = {}, flip = {} }
  for i = 0, math.floor(T / STEP) do
    local t = i * STEP
    local hop = (t % 0.5) / 0.5
    table.insert(r.x, 24 + 272 * t / T)
    table.insert(r.y, 149 - 4 * hop * (1 - hop) * 34)
    table.insert(r.clip, game.CLIP_INDEX[if hop < 0.5 then "jump_rise" else "fall"])
    table.insert(r.flip, false)
  end
  return r
end

local function stats(samples)
  local n = #samples
  if n == 0 then
    return 0, 0, 0
  end
  local sum, worst = 0, 0
  local sorted = table.clone(samples)
  table.sort(sorted)
  for _, s in samples do
    sum += s
    worst = math.max(worst, s)
  end
  return sum / n, sorted[math.max(1, math.ceil(n * 0.95))], worst
end

local function ms(s: number): string
  return string.format("%.1f", s * 1000)
end

function ready(self)
  -- The Bench is a course of its own ("bench"); the real courses keep
  -- earning off screen meanwhile.
  game.current = "bench"
  self.saved_trails = game.trails
  self.c = game.course("bench")
  self.c.route = hop_route()
  self.c.route.motes = 0
  self.c.glows = 0
  self.c.clock = 0

  self.swarm = self:get_node("Glows")
  self.title = self:get_node("Overlay/Title")
  self.stats = self:get_node("Overlay/Stats")
  self.mode = self:get_node("Overlay/Mode")
  self:get_node("Overlay/Help").text = "up/down +-50  t trails  m mode  g ramp  esc back"
  self.title.text = "BENCH"

  -- 4 rows of 12 motes along the hops.
  local motes = self:get_node("Motes")
  for row = 0, 3 do
    for col = 0, 11 do
      local m = tree.spawn("scenes/mote.escene", motes)
      m.position = vec2(34 + col * 23, 143 - row * 10)
    end
  end

  self.frames = {}
  self.lines = {}
  self.ramp = nil
  self.plan = nil
  if self.autorun then
    self.plan = {}
    for _, drive in { false, true } do
      for _, trails in { false, true } do
        for _, n in COUNTS do
          table.insert(self.plan, { drive = drive, trails = trails, n = n })
        end
      end
    end
    self.step = 0
    self.step_time = 0
    print("afterglow bench: " .. #self.plan .. " steps, then a ramp")
  end
end

local function mode_name(): string
  return if game.trails then "trails on" else "trails off"
end

local function set_drive(self, drive: boolean)
  if self.swarm.drive == drive then
    return
  end
  self.swarm:call("clear")
  self.swarm.drive = drive
  self.swarm.scene = if drive then "scenes/bench_glow.escene" else "scenes/afterglow.escene"
end

local function say(self, line: string)
  print(line)
  table.insert(self.lines, line)
  -- One Label2D a line (a Label2D draws one line); the console (native)
  -- has them all.
  local label = self:get_node("Overlay/Line" .. #self.lines)
  if label then
    label.text = line
  end
end

-- One step of the autorun plan, then the ramp, then quit.
local function autorun(self, dt)
  if self.ramp then
    return
  end
  if self.step == 0 or self.step_time >= SETTLE + MEASURE then
    if self.step > 0 then
      local s = self.plan[self.step]
      local avg, p95, worst = stats(self.measured)
      say(self, string.format("%-6s %-10s n=%4d  avg %s  p95 %s  worst %s ms  fps %.0f",
        if s.drive then "swarm" else "script", if s.trails then "trails" else "plain",
        s.n, ms(avg), ms(p95), ms(worst), if avg > 0 then 1 / avg else 0))
    end
    self.step += 1
    self.step_time = 0
    self.measured = {}
    local s = self.plan[self.step]
    if s == nil then
      -- The table is done: ramp the game's own mode, trails on.
      set_drive(self, false)
      game.trails = true
      self.c.glows = 0
      self.ramp = { next = RAMP_EVERY, slow = 0, auto = true, limit = RAMP_LIMIT_MS }
      return
    end
    set_drive(self, s.drive)
    game.trails = s.trails
    self.c.glows = s.n
    return
  end
  self.step_time += dt
  if self.step_time > SETTLE then
    table.insert(self.measured, dt)
  end
end

local function end_ramp(self)
  say(self, string.format("ramp (%s, %s): %d afterglows at %s ms a frame",
    if self.swarm.drive then "swarm" else "script", mode_name(), self.c.glows, ms((stats(self.frames)))))
  self.ramp = nil
end

local function ramp(self, dt)
  local r = self.ramp
  r.next -= dt
  if r.next > 0 then
    return
  end
  r.next = RAMP_EVERY
  local avg = stats(self.frames)
  if avg * 1000 > r.limit then
    r.slow += 1
  else
    r.slow = 0
  end
  if r.slow >= 2 or self.c.glows >= RAMP_MAX then
    end_ramp(self)
    if r.auto then
      print("afterglow bench: done")
      say(self, "done")
      if self.quit_at_end then
        tree.quit()
      end
    end
    return
  end
  self.c.glows += RAMP_STEP
end

function process(self, dt)
  game.tick(dt)
  table.insert(self.frames, dt)
  if #self.frames > WINDOW then
    table.remove(self.frames, 1)
  end
  local avg, p95, worst = stats(self.frames)
  self.stats.text = string.format("%d afterglows  %.0f fps  avg %s  p95 %s  worst %s ms",
    self.c.glows, if avg > 0 then 1 / avg else 0, ms(avg), ms(p95), ms(worst))
  self.mode.text = (if self.swarm.drive then "one script for all" else "one script each")
    .. ", " .. mode_name() .. (if self.ramp then ", ramping" else "")

  if self.plan then
    autorun(self, dt)
  end
  if self.ramp then
    ramp(self, dt)
  end
  if self.plan then
    return
  end
  if input.pressed("back") then
    self.c.glows = 0
    game.trails = self.saved_trails
    game.return_door = nil
    tree.change_scene("scenes/hearth.escene")
  elseif self.ramp then
    -- The count so far; the rest waits until the ramp is over.
    if input.pressed("ramp") then
      end_ramp(self)
    end
  elseif input.pressed("more") then
    self.c.glows += 50
  elseif input.pressed("less") then
    self.c.glows = math.max(0, self.c.glows - 50)
  elseif input.pressed("trails") then
    game.trails = not game.trails
  elseif input.pressed("mode") then
    set_drive(self, not self.swarm.drive)
  elseif input.pressed("ramp") then
    local idle = stats(self.frames)
    local limit = math.max(RAMP_LIMIT_MS, idle * 1000 * RAMP_SLOWER)
    self.ramp = { next = RAMP_EVERY, slow = 0, auto = false, limit = limit }
  end
end
