-- The flame: walks with the arrow keys (or A / D), jumps with Space.
export = { speed = 90, jump = 250, gravity = 900 }

function physics_process(self, dt)
  local y = self.velocity.y + self.gravity * dt
  if self:is_on_floor() and input.pressed("jump") then
    y = -self.jump
  end
  self.velocity = vec2(input.axis("left", "right") * self.speed, y)
  self:move_and_slide()
  -- Stay on screen.
  local p = self.position
  if p.x < 8 or p.x > 312 then
    self.position = vec2(math.clamp(p.x, 8, 312), p.y)
  end
end
