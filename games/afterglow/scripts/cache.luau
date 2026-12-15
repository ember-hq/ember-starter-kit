-- A hidden cache: touching it grants a movement unlock for good. It stays
-- gone once found.
local game = require("scripts/game")
local sound = require("scripts/sound")

export = { unlock = "wall_jump", message = "found: wall-jump! push into a wall and jump" }

function ready(self)
  self.spark = tree.find("Spark")
  self.gem = self:get_node("Gem")
  self:connect(self, "body_entered", "on_enter")
  self.gem.visible = not game.unlocks[self.unlock]
end

function on_enter(self, body)
  if body == self.spark and not game.unlocks[self.unlock] then
    game.unlocks[self.unlock] = true
    self.gem.visible = false
    self:get_node("Burst").emitting = true
    sound.play("sfx/finish.ogg", 0.7, 1.3)
    game.say(self.message, 5)
  end
end
