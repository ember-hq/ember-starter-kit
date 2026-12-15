-- A relic: one hidden in each course, off the racing line. Found once,
-- it adds game.RELIC_BONUS to all income for good (Kindles keep it).
-- A found one stays as a faint outline.
local game = require("scripts/game")
local sound = require("scripts/sound")

local function show(self)
  local found = game.relics[game.current]
  self.look.modulate = if found then { r = 0.4, g = 0.38, b = 0.5, a = 0.5 } else { r = 1, g = 1, b = 1, a = 1 }
end

function ready(self)
  self.spark = tree.find("Spark")
  self.look = self:get_node("Look")
  self.t = 0
  self.base = self.position
  self:connect(self, "body_entered", "on_enter")
  show(self)
end

function on_enter(self, body)
  if body ~= self.spark or game.relics[game.current] then
    return
  end
  game.relics[game.current] = true
  self:get_node("Burst").emitting = true
  sound.play("sfx/finish.ogg", 0.7, 1.5)
  local n = 0
  for _ in game.relics do
    n += 1
  end
  game.say("relic found! income +" .. math.floor(game.RELIC_BONUS * 100 + 0.5) .. "% for good  (" .. n .. "/"
    .. #game.COURSES .. ")", 5)
  show(self)
end

function process(self, dt)
  self.t += dt
  self.look.position = vec2(0, math.floor(math.sin(self.t * 2.5) * 1.5 + 0.5))
end
