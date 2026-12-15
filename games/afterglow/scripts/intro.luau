-- The intro: the cold forge, the wind, the last spark. One line at a
-- time, letter by letter; Space goes on, Escape skips to the hearth.
local game = require("scripts/game")
local sound = require("scripts/sound")
local story = require("scripts/story")

local CPS = 30
local HOLD = 3.5 -- seconds a full line stays before the next

function ready(self)
  game.current = "intro"
  game.running = false
  game.ui_open, game.ui_owner = false, nil
  sound.scene_ready(self)
  self.line = self:get_node("Line1")
  self.prompt = self:get_node("Prompt")
  self.spark = self:get_node("Spark")
  self.scatter = self:get_node("Scatter")
  self.wind = self:get_node("Wind")
  self.halo = self:get_node("Halo")
  self.i = 0
  self.t = 0
  nxt(self)
end

local function finish(self)
  game.story_seen.intro = true
  tree.change_scene("scenes/hearth.escene")
end

-- The next beat, with what happens on screen as it starts.
function nxt(self)
  self.i += 1
  self.t = 0
  local i = self.i
  if i > #story.INTRO then
    finish(self)
    return
  end
  if i == 2 then
    self.wind.rate = 30 -- the wind comes down
    sound.play("sfx/fall.ogg", 0.3, 0.5)
  elseif i == 3 then
    self.wind.rate = 0
    self.spark.visible = true
    self.spark.clip = "respawn"
    self.spark.playing = true
    sound.play("sfx/glow.ogg", 0.5)
  elseif i == 4 then
    self.spark.clip = "idle"
  elseif i == 5 then
    self.scatter.emitting = true -- the embers fly up the mountain
    sound.play("sfx/dash.ogg", 0.4, 0.7)
  elseif i == 6 then
    self.spark.clip = "run"
  end
end

function process(self, dt)
  self.t += dt
  local text = story.INTRO[self.i] or ""
  local shown = math.floor(self.t * CPS)
  self.line.text = string.sub(text, 1, shown)
  local full = shown >= #text
  self.prompt.text = if full then "SPACE" else ""
  if self.i == 6 then
    self.spark.position += vec2(40 * dt, 0) -- off it goes
  end
  if input.pressed("back") or input.pressed("pause") then
    finish(self)
  elseif input.pressed("ok") then
    if full then
      nxt(self)
    else
      self.t = 100
    end
  elseif full and self.t > #text / CPS + HOLD then
    nxt(self)
  end
end
