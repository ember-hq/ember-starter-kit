-- Soot, lava and spikes: the spark falls back to the start gate.
-- `width` (scenes/parts/soot.escene) stretches the Zone over a run of
-- soot; 0 keeps the scene's own.
export = { width = 0 }

function ready(self)
  self.spark = tree.find("Spark")
  if self.width > 0 then
    local zone = self:get_node("Zone")
    zone.size = vec2(self.width, zone.size.y)
  end
  self:connect(self, "body_entered", "on_enter")
end

function on_enter(self, body)
  if body == self.spark then
    body:call("fell")
  end
end
