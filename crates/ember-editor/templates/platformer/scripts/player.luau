-- The player: runs with the arrow keys (or A / D), jumps with Space,
-- and starts over after falling into the pit.
export = { speed = 120.5, jump = 300.5, gravity = 900.5 }

function ready(self)
  self.start = self.position
end

function physics_process(self, dt)
  local y = self.velocity.y + self.gravity * dt
  if self:is_on_floor() and input.pressed("jump") then
    y = -self.jump
  end
  self.velocity = vec2(input.axis("left", "right") * self.speed, y)
  self:move_and_slide()
  if self.position.y > 400 then
    self.position = self.start
    self.velocity = vec2(0, 0)
  end
end
