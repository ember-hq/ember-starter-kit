-- The upgrade tree: what the modal shows, tab by tab. Buying goes
-- through `game.buy` / `game.kindle`, so the rules live in game.luau and
-- this module only lays them out and describes them.
--
-- A node: `kind` (a key of game.UPGRADES, or "glow" with a `course`, or
-- "kindle", or "found" for a move found in a course), a `glyph` (the
-- short text in its box), `x`, `y` (its box's centre on the 320 × 180
-- screen), `from` (the node it hangs from: a line is drawn) and `desc`.
local game = require("scripts/game")
local num = require("scripts/num")

local up = {}

local COL = { 48, 104, 160, 216, 272 }
-- Screen positions, on the panel grid of tools/make_art.py (TREE).
local ROW = { 46, 85 }

local function at(c: number, r: number)
  return COL[c], ROW[r]
end

local function node(t)
  t.x, t.y = at(t.c, t.r)
  return t
end

up.TABS = {
  {
    title = "MOVES",
    nodes = {
      node({ kind = "double_jump", glyph = "2J", c = 1, r = 1, desc = "jump again in the air" }),
      node({ kind = "dash", glyph = ">>", c = 2, r = 1, from = 1, desc = "X: a burst sideways. opens slag run" }),
      node({ kind = "wall_jump", glyph = "WJ", c = 2, r = 2,
        desc = "push into a wall in the air, then jump" }),
      node({ kind = "glide", glyph = "GL", c = 3, r = 1, from = 2, desc = "hold jump while falling. opens cinder sky" }),
      node({ kind = "updraft", glyph = "UP", c = 4, r = 1, from = 4, desc = "vents lift you while gliding" }),
      node({ kind = "blink", glyph = "BL", c = 5, r = 1, from = 5, desc = "C: pass through thin walls. opens crown" }),
    },
  },
  {
    title = "EMBERS",
    nodes = {
      node({ kind = "value", glyph = "+1", c = 2, r = 1, desc = "every mote is worth one more ember" }),
      node({ kind = "stride", glyph = "ST", c = 4, r = 1, desc = "+8% run speed: faster routes, faster afterglows" }),
    },
  },
  { title = "AFTERGLOWS", nodes = {} },
  {
    title = "HEARTH",
    nodes = {
      node({ kind = "kindle", glyph = "KI", c = 3, r = 1,
        desc = "reset embers, upgrades, afterglows for heat. moves stay" }),
    },
  },
}

-- One afterglow node per course, six a row.
for i = 1, #game.COURSES do
  local c = (i - 1) % 6
  local r = (i - 1) // 6
  table.insert(up.TABS[3].nodes, {
    kind = "glow", course = i, glyph = tostring(i), x = 48 + 45 * c, y = ROW[r + 1],
    desc = "a copy of you replaying this course's best run",
  })
end

-- Where the modal's cursor was left (tab, node), kept across scenes.
up.cursor = { tab = 1, sel = 1 }

-- What node `n` shows: a state ("owned", "buy", "poor", "locked"), its
-- title, a status line (level, count), and the cost line.
function up.describe(n: any): (string, string, string, string)
  if n.kind == "found" then
    local owned = game.unlocks[n.move]
    return if owned then "owned" else "locked", n.title, if owned then "found" else "hidden",
      if owned then "owned" else "find it in slag run"
  end
  if n.kind == "kindle" then
    local ok, why = game.can_kindle()
    local status = "heat " .. game.heat .. "  income x" .. num.format(game.heat_mult())
    if game.lit then
      return "owned", "KINDLE", status, "the forge is lit"
    end
    if ok then
      return "buy", "KINDLE", status, "+" .. game.heat_gain() .. " heat"
    end
    return "locked", "KINDLE", status, why :: string
  end
  local u = game.UPGRADES[n.kind]
  local course = n.course
  local level = game.level(n.kind, course)
  local title = u.title
  local status
  if n.kind == "glow" then
    local c = game.courses[course]
    title = "AFTERGLOWS  " .. course .. " " .. game.COURSES[course].name
    status = "x" .. level
    if c.route then
      status ..= "  " .. c.route.motes .. " in " .. num.time(c.route.time) .. "s"
    end
    local rate = game.course_rate(course)
    if rate > 0 then
      status ..= "  +" .. num.format(rate) .. "/s"
    end
    if c.route == nil then
      return "locked", title, status, "finish a run there first"
    end
  elseif u.unlock then
    status = if level > 0 then "owned" else "not owned"
    if u.tiers and level > 0 then
      status = "upgrades " .. (level - 1) .. " / " .. #u.tiers.perks
    end
  else
    status = "level " .. level .. " / " .. u.max
  end
  local top = game.max_level(n.kind)
  if level >= top then
    return "owned", title, status, if u.unlock then "fully upgraded" else "max"
  end
  if u.found and level == 0 then
    return "locked", title, "hidden", "find it in slag run"
  end
  -- An owned move: the next upgrade, named.
  if u.tiers and level > 0 then
    title ..= "  +" .. u.tiers.perks[level]
  end
  if u.act and game.act() < u.act then
    return "locked", title, status, if u.act == 2 then "after a kindle" else "after two kindles"
  end
  if u.requires and not game.unlocks[u.requires] then
    return "locked", title, status, "needs " .. string.lower(game.UPGRADES[u.requires].title)
  end
  if game.cheats.free_shop then
    return "buy", title, status, "free"
  end
  local price = game.cost(n.kind, course)
  return if game.embers >= price then "buy" else "poor", title, status, num.format(price) .. " embers"
end

-- The count in a node's box: a level, an afterglow count, or nothing.
function up.count(n: any): string
  if n.kind == "glow" then
    local g = game.courses[n.course].glows
    return if g > 0 then "x" .. g else ""
  elseif n.kind == "value" or n.kind == "stride" then
    local l = game.levels[n.kind]
    return if l > 0 then tostring(l) else ""
  elseif n.kind == "kindle" then
    return if game.heat > 0 then tostring(game.heat) else ""
  else
    local u = game.UPGRADES[n.kind]
    local t = if u and u.tiers then game.tier(n.kind) else 0
    return if t > 0 then "+" .. t else ""
  end
end

-- Whether any node of the tree can be bought right now (the HUD hints).
function up.anything_to_buy(): boolean
  for _, tab in up.TABS do
    for _, n in tab.nodes do
      if n.kind ~= "kindle" and n.kind ~= "found" and (up.describe(n)) == "buy" then
        return true
      end
    end
  end
  return false
end

return up
