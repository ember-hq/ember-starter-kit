-- The hearth's two secrets. Use struck seven times at the anvil opens
-- the dev tools; seven pumps of the bellows open the Bench. Each blow
-- rings a note higher, so a curious player hears that it leads
-- somewhere. F1 and B still open them directly.
local game = require("scripts/game")
local dev = require("scripts/dev")
local sound = require("scripts/sound")

export = { opens = "dev" } -- "dev" (the anvil) or "bench" (the bellows)

local BLOWS = 7
local REACH = 13 -- pixels either side of the prop's middle
local MIDDLE = vec2(12, 9) -- of the 24 x 16 art, from its top-left
local FORGET = 3 -- seconds without a blow before the count starts again
-- The wait after the last blow. The panel also reads Up, so it must not
-- open on the frame of the press.
local OPEN_IN = 0.5
local NOTES = { 0, 2, 4, 7, 9, 12, 16 } -- semitones

function ready(self)
  self.spark = tree.find("Spark")
  self.burst = self:get_node("Burst")
  self.home = self.position
  self.blows = 0
  self.since = 0
  self.opening = nil
end

local function near(self): boolean
  if self.spark == nil then
    return false
  end
  local d = self.spark.position - (self.home + MIDDLE)
  return math.abs(d.x) < REACH and math.abs(d.y) < 16
end

local function blow(self)
  self.blows += 1
  self.since = 0
  self.burst.emitting = true
  local pitch = 2 ^ (NOTES[self.blows] / 12)
  if self.opens == "bench" then
    sound.play("sfx/crackle.ogg", 0.3 + 0.08 * self.blows, pitch)
  else
    sound.play("sfx/mote.ogg", 0.5, pitch)
    sound.play("sfx/land.ogg", 0.3, 1.5)
  end
  if self.blows >= BLOWS then
    self.blows = 0
    self.opening = OPEN_IN
    sound.play("sfx/kindle.ogg", 0.5)
  end
end

local function open(self)
  if self.opens == "bench" then
    -- Read on the way back: the Bench itself has no HUD.
    game.say("the bellows' secret: B opens the bench", 5)
    dev.run("warp_bench")
  else
    local panel = tree.find("Hud/Dev")
    if panel then
      panel:call("open")
    end
  end
end

function process(self, dt)
  self.since += dt
  if self.since > FORGET then
    self.blows = 0
  end
  -- The prop gives a pixel under a blow.
  self.position = self.home + vec2(0, if self.since < 0.08 then 1 else 0)
  if self.opening then
    self.opening -= dt
    if self.opening <= 0 and not game.ui_open then
      self.opening = nil
      open(self)
    end
  elseif not game.ui_open and input.pressed("use") and near(self) and (dev.ENABLED or self.opens == "bench") then
    blow(self)
  end
end
