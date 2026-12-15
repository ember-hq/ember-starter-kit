-- A fire jet: off, then sparks for a warning, then a column of flame
-- that sends the spark back to the start, every `period` seconds
-- (`phase` shifts it, so jets in a row can take turns).
-- (An export's type comes from its default: `phase` is a fraction, so
-- its default must not be a whole number.)
export = { period = 2.6, phase = 0.5 }

local WARN = 0.45
local BURN = 1.0

function ready(self)
  self.spark = tree.find("Spark")
  self.flame = self:get_node("Flame")
  self.sparks = self:get_node("Sparks")
  self.inside = false
  self.t = self.phase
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
  self.t = (self.t + dt) % self.period
  local left = self.period - self.t
  local burning = left <= BURN
  self.sparks.emitting = left <= BURN + WARN and not burning
  self.flame.visible = burning
  if burning and self.inside then
    self.spark:call("fell")
  end
end
