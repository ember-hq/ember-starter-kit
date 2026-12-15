-- The help modal (H, or "help" in a menu): controls, what the game is
-- about, and tips, a page at a time. The pages are laid out in the scene
-- (written once by tools/legacy/make_courses.py, help_panel); this shows one and moves the tab
-- plate under its name.
local sound = require("scripts/sound")
local place = require("scripts/ui/place")

local view = {}

view.PAGES = { "CONTROLS", "THE GAME", "TIPS" }

-- Each tab's centre and plate width (the grid of help_panel).
local TAB_X = { 72, 160, 248 }
local TAB_W = { 40, 40, 26 }

local ON = { r = 1, g = 0.843, b = 0.478, a = 1 }
local OFF = { r = 0.506, g = 0.463, b = 0.561, a = 1 }

function view.new(root: any): any
  local h = root:get_node("Help")
  local v = { h = h, page = 1, pages = {}, tabs = {}, fresh = false }
  for i = 1, #view.PAGES do
    v.pages[i] = h:get_node("Page" .. i)
    v.tabs[i] = h:get_node("Tab" .. i)
  end
  v.title = h:get_node("Title")
  v.tab_back = h:get_node("TabBack")
  v.tab_mark = h:get_node("TabMark")
  h.visible = false
  return v
end

local function draw(v)
  for i = 1, #view.PAGES do
    v.pages[i].visible = i == v.page
    v.tabs[i].color = if i == v.page then ON else OFF
  end
  place.box(v.tab_back, vec2(TAB_X[v.page], 17), vec2(TAB_W[v.page], 14))
  place.box(v.tab_mark, vec2(TAB_X[v.page], 25), vec2(TAB_W[v.page], 2))
  v.title.text = view.PAGES[v.page] .. "   " .. v.page .. " / " .. #view.PAGES
end

function view.open(v)
  v.h.visible = true
  -- The key that opened help (SPACE on "help" in a menu) is still down
  -- this frame: without this, it would close help again at once.
  v.fresh = true
  draw(v)
end

function view.close(v)
  v.h.visible = false
end

function view.update(v): string?
  local fresh = v.fresh
  v.fresh = false
  if input.pressed("back") or input.pressed("help") or input.pressed("pause") or input.pressed("ok") then
    -- A close key in help's first update is the one that opened it (the
    -- title runs before the overlay, in the same frame): ignore it once.
    if fresh then
      return nil
    end
    return "close"
  elseif input.pressed("left") or input.pressed("right") then
    local d = if input.pressed("right") then 1 else -1
    v.page = (v.page - 1 + d) % #view.PAGES + 1
    sound.play("sfx/ui_move.ogg", 0.35)
    draw(v)
  end
  return nil
end

return view
