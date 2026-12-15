-- A parallax sky layer: its sprites (copies of one 320 x 180 picture,
-- side by side) scroll at `factor` of the camera's speed across, and stay
-- fixed to the screen up and down. 0 is painted on the sky, 1 moves with
-- the world.
local game = require("scripts/game")

export = { factor = 0.2, width = 320, height = 180 }

function ready(self)
  self.spark = tree.find("Spark")
end

function process(self, dt)
  if self.spark == nil then
    return
  end
  local o = game.view_origin(self.spark.position, self.width, self.height)
  -- The layer's copies start at x = 0; shifted by the part of the
  -- camera's travel it does not follow.
  self.position = vec2(math.floor(o.x * (1 - self.factor) + 0.5), o.y)
end
