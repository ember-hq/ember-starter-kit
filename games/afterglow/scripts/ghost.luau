-- An afterimage: a still copy of the spark that fades out. The spark
-- keeps a few in its scene's Fx layer and reuses them (`show`).
local LIFE = 0.22

function ready(self)
  self.t = 0
end

-- Shows the ghost at `pos` (the sprite's top-left), as `clip` frame
-- `frame`, facing left if `flip`.
function show(self, pos: vector, clip: string, frame: number, flip: boolean)
  self.position = pos
  self.clip = clip
  self.frame = frame
  self.flip_h = flip
  self.t = LIFE
  self.visible = true
end

function process(self, dt)
  if self.t <= 0 then
    return
  end
  self.t -= dt
  if self.t <= 0 then
    self.visible = false
    return
  end
  local a = self.t / LIFE
  self.tint = { r = 1, g = 0.45 + 0.3 * a, b = 0.2, a = 0.55 * a }
end
