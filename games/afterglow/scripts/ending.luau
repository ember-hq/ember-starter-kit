-- The ending (the third Kindle): the cold forge flares alight, every
-- afterglow ever made flies home to circle it, the spark's story ends,
-- and the numbers of the run. Space goes back to the hearth, where the
-- courses still glow.
local game = require("scripts/game")
local save = require("scripts/save")
local num = require("scripts/num")
local sound = require("scripts/sound")
local story = require("scripts/story")

export = { cap = 240 }

local CENTER = vec2(160, 84)
local LIGHT = 1.5 -- when the forge catches
local LINE_EVERY = 3.2
local CPS = 32

function ready(self)
  game.current = "ending"
  save.write()
  game.running = false
  game.ui_open, game.ui_owner = false, nil
  sound.scene_ready(self)
  self.t = 0
  self.lit = false
  self.glows = {}
  self.from = {}
  self.forge = self:get_node("Forge")
  self.fire = self:get_node("Forge/Fire")
  self.sparks = self:get_node("Forge/Sparks")
  self.flash = self:get_node("Flash")
  self.glow = self:get_node("Glow")
  self.halo = self:get_node("Halo")
  self.view = self:get_node("View")
  self.text = {}
  for _, n in { "Title", "Line1", "Line2", "Made", "Time", "Embers", "Back" } do
    self.text[n] = self:get_node("Text/" .. n)
  end
  local made = math.max(game.glows_made, 1)
  self.count = math.min(made, self.cap)
  self.ring = self:get_node("Ring")
end

-- Where afterglow `i` circles at time `t`: three rings, each its own way.
local function orbit(i: number, t: number): vector
  local ring = i % 3
  local a = t * (0.35 + 0.12 * ring) * (if ring == 1 then -1 else 1) + i * 2.399
  local r = 30 + ring * 20 + math.sin(t * 0.8 + i) * 3
  return CENTER + vec2(math.cos(a) * r * 1.6, math.sin(a) * r * 0.5)
end

local function light(self)
  self.lit = true
  self.fire.visible = true
  self.forge.modulate = { r = 1, g = 1, b = 1, a = 1 }
  self.sparks.rate = 30
  self.halo.color = { r = 1, g = 0.45, b = 0.15, a = 0.14 }
  sound.play("sfx/kindle.ogg", 0.9)
end

-- Story line `k` (1-based), typed out, on the two text rows.
local function story_line(self, k: number, t: number)
  local text = story.ENDING[k] or ""
  return string.sub(text, 1, math.max(0, math.floor(t * CPS)))
end

function process(self, dt)
  self.t += dt
  local t = self.t
  game.tick(dt)
  save.tick(dt)

  -- The forge catches: a flash, a shake, the fire.
  if not self.lit and t >= LIGHT then
    light(self)
  end
  local since = t - LIGHT
  if since >= 0 then
    self.flash.color = { r = 1, g = 0.9, b = 0.7, a = math.max(0, 0.8 - since * 1.2) }
    local k = math.max(0, 0.6 - since) * 6
    self.view.position = vec2(160 + (math.random() * 2 - 1) * k, 90 + (math.random() * 2 - 1) * k)
    self.glow.radius = math.min(140, since * 60)
    self.text.Title.text = "THE FORGE IS LIT"
  end

  -- The afterglows fly home, a few at a time, from all around.
  if since > 0.5 and #self.glows < self.count then
    local due = math.min(self.count, math.floor((since - 0.5) * 40) + 1)
    while #self.glows < due do
      local g = tree.spawn("scenes/bench_glow.escene", self.ring)
      local a = math.random() * math.pi * 2
      table.insert(self.from, { p = CENTER + vec2(math.cos(a) * 260, math.sin(a) * 160), t = t })
      table.insert(self.glows, g)
    end
  end
  for i, g in self.glows do
    local f = self.from[i]
    local k = math.clamp((t - f.t) / 1.6, 0, 1)
    k = 1 - (1 - k) ^ 3
    local target = orbit(i, t)
    g.position = f.p + (target - f.p) * k
  end

  -- The story's last lines, then the run in numbers.
  local first = LIGHT + 2.5
  local n = #story.ENDING
  if t >= first and t < first + n * LINE_EVERY then
    local k = math.floor((t - first) / LINE_EVERY) + 1
    self.text.Line1.text = story_line(self, k, t - first - (k - 1) * LINE_EVERY)
    self.text.Line2.text = ""
  elseif t >= first + n * LINE_EVERY then
    self.text.Line1.text = ""
    local minutes = math.floor(game.play_time / 60)
    self.text.Made.text = "every afterglow you made: " .. num.format(game.glows_made)
    self.text.Time.text = string.format("relit in %d:%02d", minutes // 60, minutes % 60)
    self.text.Embers.text = num.format(game.lifetime) .. " embers in all.  thank you for playing."
    self.text.Back.text = "SPACE  back to the hearth"
    if input.pressed("ok") or input.pressed("use") then
      tree.change_scene("scenes/hearth.escene")
    end
  end
  if t > 3 and (input.pressed("back") or input.pressed("pause")) then
    self.t = math.max(self.t, first + n * LINE_EVERY) -- skip to the end
  end
end
