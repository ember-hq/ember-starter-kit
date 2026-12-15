-- A moving platform (a PathFollow2D carrying a StaticBody2D deck): carries
-- the spark while it stands on the deck. Bodies are not carried by the
-- engine, so this script moves the spark by the deck's motion each frame.
--
-- The Rider area only says the spark is near. It is carried when it is
-- also on the floor, its feet are at the deck's top, and it overlaps the
-- deck sideways: so a spark standing on the ground beside the deck is
-- not dragged along, and one standing on the deck's very edge is.
-- With `lift` on it is a lift instead (a two-point path, not looping):
-- still at the bottom, it rises at `rise` px/s while the spark rides it,
-- and sinks back `wait` seconds after the spark steps off.
-- The deck's `position` is along its path: `origin` is the path's place
-- in the world (parts are not turned or scaled, so positions add up).
export = { width = 36, lift = false, rise = 70, wait = 0.6 }

local HALF_SPARK = vec2(5, 7) -- half the spark's collision box
local DECK_HALF_HEIGHT = 4

local function world(node): vector
  local at = vec2(0, 0)
  local n = node
  while n do
    if n.position then
      at += n.position
    end
    n = n:get_node("..")
  end
  return at
end

function ready(self)
  self.origin = world(self:get_node(".."))
  self.away = 0
  self.last = self.position
  self.near = false
  self.spark = tree.find("Spark")
  local rider = self:get_node("Rider")
  self:connect(rider, "body_entered", "on_enter")
  self:connect(rider, "body_exited", "on_exit")
end

function on_enter(self, body)
  if body == self.spark then
    self.near = true
  end
end

function on_exit(self, body)
  if body == self.spark then
    self.near = false
  end
end

-- Whether the spark stands on this deck, with the deck where it was
-- last frame (`at`, in world space).
local function standing(self, at: vector): boolean
  if not (self.near and self.spark:is_on_floor()) then
    return false
  end
  local s = self.spark.position
  local feet = s.y + HALF_SPARK.y
  local top = at.y - DECK_HALF_HEIGHT
  return math.abs(feet - top) < 2.5 and math.abs(s.x - at.x) < self.width / 2 + HALF_SPARK.x
end

function process(self, dt)
  local p = self.position
  local delta = p - self.last
  local riding = standing(self, self.origin + self.last)
  if riding then
    self.spark.position += delta
  end
  self.last = p
  if self.lift then
    if riding then
      self.away = 0
      self.speed = self.rise
    else
      self.away += dt
      if self.away > self.wait then
        self.speed = -self.rise
      end
    end
  end
end
