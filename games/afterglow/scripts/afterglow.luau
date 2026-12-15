-- An afterglow: replays the course's best run, spaced evenly with the
-- others along it. It never moves itself (no move_and_slide), so it can
-- never drift from the route; it is a body only so motes see it.
local game = require("scripts/game")

function ready(self)
  local c = game.course()
  c.glow_serial += 1
  self.slot = c.glow_serial
  self.look = self:get_node("Look")
  self.trail = self:get_node("Trail")
  self.trails = false
  self.clip = 0
end

function physics_process(self, dt)
  local c = game.course()
  if c == nil or c.route == nil or #c.route.x == 0 then
    return
  end
  local p, clip, flip = game.route_at(self.slot)
  self.position = p
  if clip ~= self.clip then
    self.clip = clip
    self.look.clip = game.CLIPS[clip]
    self.look.playing = true
  end
  self.look.flip_h = flip
  if self.trails ~= game.trails then
    self.trails = game.trails
    self.trail.emitting = game.trails
  end
end
