-- A mote of ember: the spark takes it once per run; afterglows take it
-- on every pass.
local game = require("scripts/game")
local sound = require("scripts/sound")

-- `worth`: motes it counts for. A shard (worth 5) is a big gold mote,
-- put somewhere risky.
export = { worth = 1 }

function ready(self)
  self.taken = false
  self.look = self:get_node("Look")
  if self.worth > 1 then
    self.look.scale = vec2(1.75, 1.75)
    self.look.position = vec2(-7, -7)
    self.look.tint = { r = 1, g = 0.95, b = 0.55, a = 1 }
  end
  self.burst = self:get_node("Burst")
  self.spark = tree.find("Spark")
  self:connect(self, "body_entered", "on_enter")
end

function reset(self)
  self.taken = false
  self.look.visible = true
end

function on_enter(self, body)
  if body == self.spark then
    if self.taken or not game.running then
      return
    end
    self.taken = true
    self.look.visible = false
    game.run_motes += self.worth
    sound.play("sfx/mote.ogg", if self.worth > 1 then 0.6 else 0.4,
      game.mote_pitch() * (if self.worth > 1 then 0.5 else 1))
  end
  game.earn(game.mote_value() * self.worth)
  self.burst.emitting = true
end
