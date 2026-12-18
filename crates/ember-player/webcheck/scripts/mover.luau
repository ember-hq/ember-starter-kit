-- The box the arrows move, to see keys reach the game.
function process(self, dt)
  self.position = self.position + vec2(input.axis("left", "right") * 60 * dt, 0)
end
