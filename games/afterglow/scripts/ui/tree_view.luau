-- The upgrade tree modal (TAB): tabs of nodes joined by lines, a cursor
-- moved with the arrows, details of the node under it, Space to buy.
-- Data and rules: scripts/upgrades.luau and game.luau.
local game = require("scripts/game")
local num = require("scripts/num")
local sound = require("scripts/sound")
local story = require("scripts/story")
local up = require("scripts/upgrades")
local place = require("scripts/ui/place")
local save = require("scripts/save")

local view = {}

local SLOTS = 11
local LINKS = 10

-- art/icons.png (16 x 16 each) and art/slots.png (28 x 24 each), drawn
-- by tools/make_art.py.
local ICON = { double_jump = 0, dash = 1, found = 2, wall_jump = 2, glide = 3, updraft = 4, blink = 5, value = 6, stride = 7,
  glow = 8, kindle = 9 }
local SLOT = { locked = 0, poor = 1, buy = 2, owned = 3 }
-- The tabs' centres and plate widths (each label's width plus 6 px a
-- side, even so the plate's edges land on whole pixels): the grid of
-- tools/legacy/make_courses.py.
local TAB_X = { 61, 127, 193, 259 }
local TAB_W = { 30, 34, 48, 34 }

local function icon_region(n: any): vector
  return vec2((ICON[n.kind] or 0) * 16, 0)
end

local C = {
  gold = { r = 1, g = 0.8, b = 0.4, a = 1 },
  text = { r = 0.88, g = 0.82, b = 0.76, a = 1 },
  dim = { r = 0.5, g = 0.44, b = 0.42, a = 1 },
  link_on = { r = 1, g = 0.6, b = 0.25, a = 0.9 },
  link_off = { r = 0.3, g = 0.25, b = 0.36, a = 0.9 },
  tab_on = { r = 1, g = 0.8, b = 0.4, a = 1 },
  tab_off = { r = 0.51, g = 0.46, b = 0.56, a = 1 },
  white = { r = 1, g = 1, b = 1, a = 1 },
  badge_off = { r = 0.51, g = 0.46, b = 0.56, a = 1 },
  poor_icon = { r = 0.75, g = 0.72, b = 0.8, a = 1 },
  lock_icon = { r = 0.3, g = 0.27, b = 0.38, a = 0.9 },
}

function view.new(root: any): any
  local t = root:get_node("Tree")
  local v = { t = t, slots = {}, links = {}, tabs = {}, confirm = 0, flash = {} }
  for i = 1, SLOTS do
    local s = t:get_node("Slot" .. i)
    v.slots[i] = { node = s, frame = s:get_node("Frame"), icon = s:get_node("Icon"), glyph = s:get_node("Glyph"),
      badge = s:get_node("Badge"), count = s:get_node("Count") }
  end
  for i = 1, LINKS do
    v.links[i] = t:get_node("Link" .. i)
  end
  for i = 1, #up.TABS do
    v.tabs[i] = t:get_node("Tab" .. i)
  end
  v.cursor = t:get_node("Cursor")
  v.cursor_look = t:get_node("Cursor/Look")
  v.tab_mark = t:get_node("TabMark")
  v.tab_back = t:get_node("TabBack")
  v.detail_frame = t:get_node("DetailFrame")
  v.detail_icon = t:get_node("DetailIcon")
  v.name = t:get_node("Name")
  v.state = t:get_node("State")
  v.desc = t:get_node("Desc")
  v.cost = t:get_node("Cost")
  v.embers = t:get_node("Embers")
  t.visible = false
  return v
end

local function nodes(): any
  return up.TABS[up.cursor.tab].nodes
end

-- Places the tab's boxes and the lines between them.
local function layout(v)
  local list = nodes()
  for i = 1, SLOTS do
    local n = list[i]
    local s = v.slots[i]
    s.node.visible = n ~= nil
    if n then
      place.point(s.node, vec2(n.x, n.y))
      s.glyph.text = n.glyph
      -- The glyph names the node for the tests; on screen only an
      -- afterglow's course number shows, in the corner.
      s.glyph.visible = n.kind == "glow"
      s.badge.visible = n.kind == "glow"
      s.icon.region_position = icon_region(n)
    end
  end
  local k = 0
  for _, n in list do
    if n.from then
      local a = list[n.from]
      k += 1
      local link = v.links[k]
      link.visible = true
      if a.y == n.y then
        place.box(link, vec2((a.x + n.x) / 2, n.y), vec2(math.abs(n.x - a.x) - 28, 2))
      else
        place.box(link, vec2(n.x, (a.y + n.y) / 2), vec2(2, math.abs(n.y - a.y) - 24))
      end
    end
  end
  for i = k + 1, LINKS do
    v.links[i].visible = false
  end
  up.cursor.sel = math.clamp(up.cursor.sel, 1, #list)
end

function view.open(v)
  v.t.visible = true
  v.confirm = 0
  layout(v)
end

function view.close(v)
  v.t.visible = false
end

-- The node nearest the cursor in direction (dx, dy), if any.
local function step(dx: number, dy: number)
  local list = nodes()
  local here = list[up.cursor.sel]
  local best, best_d = nil, math.huge
  for i, n in list do
    local ax, ay = n.x - here.x, n.y - here.y
    local along = ax * dx + ay * dy
    if i ~= up.cursor.sel and along > 0 then
      local across = math.abs(ax * dy - ay * dx)
      local d = along + across * 2
      if d < best_d then
        best, best_d = i, d
      end
    end
  end
  if best then
    up.cursor.sel = best
    sound.play("sfx/ui_move.ogg", 0.35)
  end
end

local function buy(v)
  local n = nodes()[up.cursor.sel]
  local state, _, _, why = up.describe(n)
  if n.kind == "kindle" then
    if state ~= "buy" then
      sound.play("sfx/deny.ogg", 0.5)
      game.say(why, 1.5)
    elseif v.confirm > 0 then
      v.confirm = 0
      local gain = game.heat_gain()
      game.kindle()
      save.write()
      sound.play("sfx/kindle.ogg", 0.8)
      if game.lit then
        return "ending"
      end
      story.tell(if game.kindles == 1 then "act2" else "act3")
      game.say("the forge burns hotter: +" .. gain .. " heat, income x" .. num.format(game.heat_mult()), 5)
      layout(v)
    else
      v.confirm = 3
      sound.play("sfx/ui_open.ogg", 0.5, 0.8)
    end
    return nil
  end
  if n.kind == "found" or state == "owned" or state == "locked" then
    sound.play("sfx/deny.ogg", 0.5)
    return nil
  end
  local ok, reason = game.buy(n.kind, n.course)
  if ok then
    v.flash[up.cursor.sel] = 0.2
    sound.play(if n.kind == "glow" then "sfx/glow.ogg" else "sfx/buy.ogg", 0.6)
    if n.kind == "glow" and game.glows_made == 1 then
      story.tell("first_glow")
    end
    if game.UPGRADES[n.kind].unlock then
      game.say(string.lower(game.UPGRADES[n.kind].title) .. ": yours. " .. n.desc, 4)
    end
  else
    sound.play("sfx/deny.ogg", 0.5)
    game.say(reason :: string, 1.5)
  end
  return nil
end

local function draw(v, dt)
  local list = nodes()
  for i, tab in v.tabs do
    tab.color = if i == up.cursor.tab then C.tab_on else C.tab_off
  end
  local tx, tw = TAB_X[up.cursor.tab], TAB_W[up.cursor.tab]
  place.box(v.tab_back, vec2(tx, 17), vec2(tw, 14))
  place.box(v.tab_mark, vec2(tx, 25), vec2(tw, 2))
  v.embers.text = "EMBERS " .. num.format(game.embers)
  for i = 1, SLOTS do
    local n = list[i]
    if n then
      local s = v.slots[i]
      local state = up.describe(n)
      local f = v.flash[i] or 0
      if f > 0 then
        v.flash[i] = f - dt
      end
      s.frame.region_position = vec2(SLOT[state] * 28, 0)
      -- A locked move is a dim silhouette; one to buy, full colour; one
      -- just bought glows gold for a moment.
      s.icon.tint = if f > 0 then C.gold
        elseif state == "locked" then C.lock_icon
        elseif state == "poor" then C.poor_icon
        else C.white
      place.fill(s.badge, if state == "locked" then C.badge_off else C.gold)
      s.count.text = up.count(n)
    end
  end
  -- Lines light up when the node they lead from is owned.
  local k = 0
  for _, n in list do
    if n.from then
      k += 1
      place.fill(v.links[k], if (up.describe(list[n.from])) == "owned" then C.link_on else C.link_off)
    end
  end
  local n = list[up.cursor.sel]
  place.point(v.cursor, vec2(n.x, n.y))
  -- The cursor breathes: frames 0 and 1 of art/cursor.png (36 x 32,
  -- margin 1, spacing 2) at 2.5 a second.
  v.breath = (v.breath or 0) + (dt or 0)
  v.cursor_look.region_position = vec2(1 + (math.floor(v.breath * 2.5) % 2) * 38, 1)
  v.detail_icon.region_position = icon_region(n)
  local state, title, status, cost = up.describe(n)
  v.detail_frame.region_position = vec2(SLOT[state] * 28, 0)
  v.name.text = title
  v.state.text = status
  v.desc.text = n.desc
  if v.confirm > 0 then
    v.confirm -= dt
    cost = "press SPACE again to kindle"
  end
  v.cost.text = cost
  v.cost.color = if state == "buy" then C.gold else C.dim
end

-- One frame of the open modal. Returns "close", "ending", or nil.
function view.update(v, dt): string?
  local result = nil
  if input.pressed("back") or input.pressed("upgrades") then
    return "close"
  elseif input.pressed("tab_next") or input.pressed("tab_prev") then
    local d = if input.pressed("tab_next") then 1 else -1
    up.cursor.tab = (up.cursor.tab - 1 + d) % #up.TABS + 1
    up.cursor.sel = 1
    v.confirm = 0
    layout(v)
    sound.play("sfx/ui_move.ogg", 0.35)
  elseif input.pressed("left") then
    step(-1, 0)
  elseif input.pressed("right") then
    step(1, 0)
  elseif input.pressed("more") then
    step(0, -1)
  elseif input.pressed("less") then
    step(0, 1)
  elseif input.pressed("ok") then
    result = buy(v)
  end
  draw(v, dt)
  return result
end

return view
