-- The afterglows' parent: keeps one afterglow per level bought (spawning
-- or freeing at most `batch` a frame), and runs their shared clock.
--
-- With `drive` off (the game), each afterglow runs its own script. With
-- `drive` on (a Bench mode), the afterglows have no script and this one
-- script moves them all: one Lua callback a frame instead of one each.
local game = require("scripts/game")


export = { scene = "scenes/afterglow.escene", drive = false, batch = 50 }

function ready(self)
  self.glows = {}
  self.looks = {}
  self.trails = {}
  self.clips = {}
end

-- Free every afterglow now (before a change of `scene` or `drive`).
function clear(self)
  for _, glow in self.glows do
    glow:free()
  end
  self.glows = {}
  self.looks = {}
  self.trails = {}
  self.clips = {}
end

local function drive(self)
  local trails = game.trails
  for i, glow in self.glows do
    local p, clip, flip = game.route_at(i)
    glow.position = p
    local look = self.looks[i]
    if clip ~= self.clips[i] then
      self.clips[i] = clip
      look.clip = game.CLIPS[clip]
    end
    look.flip_h = flip
    local trail = self.trails[i]
    if trail and trail.emitting ~= trails then
      trail.emitting = trails
    end
  end
end

function physics_process(self, dt)
  local c = game.course()
  if c == nil or c.route == nil then
    return
  end
  c.clock += dt
  local want = c.glows
  local n = #self.glows
  local changed = 0
  while n < want and changed < self.batch do
    local glow = tree.spawn(self.scene, self)
    table.insert(self.glows, glow)
    if self.drive then
      table.insert(self.looks, glow:get_node("Look"))
      table.insert(self.trails, glow:get_node("Trail") or false)
      table.insert(self.clips, 0)
    end
    n += 1
    changed += 1
  end
  while n > want and changed < self.batch do
    table.remove(self.glows):free()
    if self.drive then
      table.remove(self.looks)
      table.remove(self.trails)
      table.remove(self.clips)
    end
    n -= 1
    changed += 1
  end
  if self.drive then
    drive(self)
  end
end
