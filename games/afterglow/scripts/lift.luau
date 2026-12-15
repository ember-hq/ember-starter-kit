-- A lift between two floors (scenes/parts/lift.escene): the root sits on
-- the lower floor, its deck's top there, and the deck rises `height` px
-- at `rise` px/s while the spark rides it (scripts/platform.luau on
-- Shaft/Car). Sets out the rails, pulley, path and deck from the exports.
export = { height = 70, width = 36, rise = 70 }

function ready(self)
  local h, w = self.height, self.width
  for k, side in { -1, 1 } do
    local rail = self:get_node("Rail" .. k)
    rail.position = vec2(side * (w / 2 + 1), -h / 2 - 4)
    rail.size = vec2(2, h + 14)
  end
  self:get_node("Pulley").position = vec2(0, -h - 16)
  self:get_node("Shaft").points = { vec2(0, 0), vec2(0, -h) }
  local car = self:get_node("Shaft/Car")
  car.width = w
  car.rise = self.rise
  self:get_node("Shaft/Car/Deck/Shape").size = vec2(w, 8)
  self:get_node("Shaft/Car/Rider/Zone").size = vec2(w + 12, 12)
end
