-- A slag block (a StaticBody2D) that crumbles: the spark lands on it, it
-- shakes for `delay` seconds, falls away, and comes back `back` seconds
-- later. A run's start (and a fall) puts every block back.
--
-- The timing is in the script: a Timer or Tween cannot be started from
-- Luau yet (no methods), so they would only run once, at `ready`.
local sound = require("scripts/sound")
export = { delay = 0.35, back = 2.5 }

local FALL = 260

function ready(self)
  self.home = self.position
  self.spark = tree.find("Spark")
  self.stone = self:get_node("Stone")
  self.dust = self:get_node("Dust")
  self:connect(self:get_node("Top"), "body_entered", "on_step")
  reset(self)
end

function reset(self)
  self.state = "still"
  self.t = 0
  self.vy = 0
  self.position = self.home
  self.stone.visible = true
end

function on_step(self, body)
  if body == self.spark and self.state == "still" then
    self.state = "shaking"
    self.t = self.delay
  end
end

function process(self, dt)
  if self.state == "shaking" then
    self.t -= dt
    local shake = if math.floor(self.t * 40) % 2 == 0 then 1 else -1
    self.position = self.home + vec2(shake, 0)
    if self.t <= 0 then
      self.state = "falling"
      self.t = 0.6
      self.vy = 0
      self.dust.emitting = true
      sound.play("sfx/land.ogg", 0.4, 0.6)
    end
  elseif self.state == "falling" then
    self.t -= dt
    self.vy += FALL * dt * 3
    self.position += vec2(0, self.vy * dt)
    if self.t <= 0 then
      -- Out of the way until it comes back.
      self.state = "gone"
      self.t = self.back
      self.stone.visible = false
      self.position = self.home + vec2(0, 2000)
    end
  elseif self.state == "gone" then
    self.t -= dt
    if self.t <= 0 then
      reset(self)
    end
  end
end
