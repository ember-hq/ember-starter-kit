-- The door a course begins at: Up in it takes the spark back to the
-- hearth without finishing (the run is dropped, the route kept).
local game = require("scripts/game")
local sound = require("scripts/sound")

local DIM = { r = 0.6, g = 0.54, b = 0.5, a = 1 }
local LIT = { r = 1, g = 0.78, b = 0.35, a = 1 }

function ready(self)
  self.inside = false
  self.spark = tree.find("Spark")
  self.sign = self:get_node("Sign")
  self:connect(self, "body_entered", "on_enter")
  self:connect(self, "body_exited", "on_exit")
end

function on_enter(self, body)
  if body == self.spark then
    self.inside = true
  end
end

function on_exit(self, body)
  if body == self.spark then
    self.inside = false
  end
end

function process(self, dt)
  self.sign.text = if self.inside then "[up] hearth" else "hearth"
  self.sign.color = if self.inside then LIT else DIM
  if self.inside and not game.ui_open and input.pressed("use") then
    sound.play("sfx/ui_close.ogg", 0.5)
    self.spark:call("home")
  end
end
