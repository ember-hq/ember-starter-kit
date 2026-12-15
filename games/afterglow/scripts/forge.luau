-- The forge in the hearth: stand by it and press Use to open the
-- upgrade tree (TAB opens it anywhere).
local game = require("scripts/game")
local sound = require("scripts/sound")

function ready(self)
  self.inside = false
  self.crackle_in = 0.5
  self.spark = tree.find("Spark")
  self.label = self:get_node("Label")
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

-- The fire crackles now and then, louder the closer the spark is.
local function crackle(self, dt)
  self.crackle_in -= dt
  if self.crackle_in > 0 or self.spark == nil then
    return
  end
  self.crackle_in = 0.7 + math.random() * 1.8
  local d = math.abs(self.spark.position.x - self.position.x)
  local vol = math.clamp(1 - d / 260, 0, 1) * 0.5
  if vol > 0.03 then
    sound.play("sfx/crackle.ogg", vol, 0.85 + math.random() * 0.3)
  end
end

function process(self, dt)
  crackle(self, dt)
  self.label.text = if self.inside then "[up] the forge: upgrades" else ""
  if self.inside and not game.ui_open and input.pressed("use") then
    local overlay = tree.find("Hud/Overlay")
    if overlay then
      overlay:call("open", "tree")
    end
  end
end
