-- An updraft (course 7): an Area2D column that lifts the
-- spark while it glides through it, once Updraft is owned. The spark
-- sums the vents it is in; this only says when it enters and leaves.
-- scenes/parts/vent.escene: the root is the column's middle; `width` and
-- `height` size it, its haze and its three streams of sparks.
export = { strength = 1100, width = 48, height = 96 }

function ready(self)
  self.spark = tree.find("Spark")
  local size = vec2(self.width, self.height)
  self:get_node("Column").size = size
  self:get_node("Haze").size = size
  for i, fx in { -0.33, 0, 0.33 } do
    local stream = self:get_node("Stream" .. i)
    stream.position = vec2(fx * self.width, self.height / 2 - 2)
    stream.lifetime = self.height / 90
  end
  self:connect(self, "body_entered", "on_enter")
  self:connect(self, "body_exited", "on_exit")
end

function on_enter(self, body)
  if body == self.spark then
    self.spark:call("add_lift", self.strength)
  end
end

function on_exit(self, body)
  if body == self.spark then
    self.spark:call("remove_lift", self.strength)
  end
end
