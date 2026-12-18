-- A list menu (the pause menu, the title screen): Up / Down pick,
-- Space or Enter runs the item, Left / Right flips a switch item,
-- Escape closes (when the menu can be closed).
local sound = require("scripts/sound")
local place = require("scripts/ui/place")

local view = {}

local ITEMS = 8
local ON = { r = 1, g = 0.8, b = 0.4, a = 1 }
local OFF = { r = 0.8, g = 0.74, b = 0.7, a = 1 }

function view.new(root: any, path: string): any
  local m = root:get_node(path)
  local v = { m = m, items = {}, rows = {}, sel = 1 }
  for i = 1, ITEMS do
    v.rows[i] = m:get_node("Item" .. i)
  end
  v.cursor = m:get_node("Cursor")
  v.title = m:get_node("Title")
  v.top = place.at(v.rows[1]).y
  v.cursor_x = if v.cursor.min_size ~= nil
    then v.cursor.offset.x + v.cursor.min_size.x / 2
    else v.cursor.position.x
  m.visible = false
  return v
end

local function label(item: any): string
  return if type(item.label) == "function" then item.label() else item.label
end

local function draw(v)
  for i = 1, ITEMS do
    local item = v.items[i]
    v.rows[i].text = if item then label(item) else ""
    v.rows[i].color = if i == v.sel then ON else OFF
  end
  -- A line's small letters are centred 3 px under its top.
  place.centre(v.cursor, vec2(v.cursor_x, v.top + (v.sel - 1) * 12 + 3))
end

-- `items`: { label = string or function returning one, run = function,
-- switch = true for Left / Right too }.
function view.open(v, title: string, items: any)
  v.items = items
  v.sel = math.clamp(v.sel, 1, #items)
  v.title.text = title
  v.m.visible = true
  draw(v)
end

function view.close(v)
  v.m.visible = false
end


-- One frame. Returns "close" when Escape closes it and `closable`.
function view.update(v, closable: boolean): string?
  local n = #v.items
  if closable and (input.pressed("back") or input.pressed("pause")) then
    return "close"
  elseif input.pressed("more") then
    v.sel = (v.sel - 2) % n + 1
    sound.play("sfx/ui_move.ogg", 0.35)
  elseif input.pressed("less") then
    v.sel = v.sel % n + 1
    sound.play("sfx/ui_move.ogg", 0.35)
  elseif input.pressed("ok") or (v.items[v.sel].switch and (input.pressed("left") or input.pressed("right"))) then
    sound.play("sfx/ui_open.ogg", 0.4, 1.2)
    local r = v.items[v.sel].run()
    if r then
      return r
    end
  end
  draw(v)
  return nil
end

return view
