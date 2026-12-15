-- The tutorial: one short hint at a time, at the bottom of the screen,
-- each shown until the player has done what it says. It never stops
-- the game. `game.tutorial.step` remembers how far the player got.
local game = require("scripts/game")
local up = require("scripts/upgrades")

local tut = {}

local function glows(): number
  local n = 0
  for _, c in game.courses do
    n += c.glows
  end
  return n
end

-- Each step: when it shows (`show`, optional), its two lines, and when
-- it is done. A step with `seconds` is done once shown that long.
tut.STEPS = {
  {
    lines = { "LEFT / RIGHT move     SPACE jump", "hold SPACE to jump higher" },
    done = function()
      return game.flags.moved
    end,
  },
  {
    show = function()
      return game.current == 0
    end,
    lines = { "walk to door 1 and press UP", "to enter ash steps" },
    done = function()
      return game.current ~= 0 or game.courses[1].route ~= nil
    end,
  },
  {
    show = function()
      return game.current == 1
    end,
    lines = { "cross START, grab the embers,", "and reach FINISH" },
    done = function()
      return game.courses[1].route ~= nil
    end,
  },
  {
    lines = { "your best run is saved as a route.", "TAB or I: buy an AFTERGLOW of it" },
    done = function()
      return game.glows_made > 0
    end,
  },
  {
    lines = { "afterglows gather embers forever,", "even while you play elsewhere" },
    seconds = 7,
  },
  {
    lines = { "run a course faster and every", "afterglow on it gets faster too" },
    seconds = 7,
  },
  {
    show = function()
      return up.anything_to_buy()
    end,
    lines = { "new moves open new doors.", "TAB or I, then MOVES" },
    done = function()
      return game.unlocks.double_jump
    end,
  },
  {
    show = function()
      return (game.can_kindle())
    end,
    lines = { "the forge can be kindled:", "TAB or I, then HEARTH" },
    done = function()
      return game.kindles > 0
    end,
  },
}

-- The hint to show now (two lines), or nil. Advances past done steps.
function tut.current(dt: number): (string?, string?)
  local t = game.tutorial
  while true do
    local s = tut.STEPS[t.step]
    if s == nil then
      return nil, nil
    end
    local finished = if s.seconds then t.timer >= s.seconds else s.done()
    if not finished then
      break
    end
    t.step += 1
    t.timer = 0
  end
  local s = tut.STEPS[t.step]
  if s.show and not s.show() then
    return nil, nil
  end
  t.timer += dt
  return s.lines[1], s.lines[2]
end

return tut
