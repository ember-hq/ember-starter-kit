-- The dev panel (F1): shows the commands of `dev.luau`, a page at a
-- time, and runs the one picked. It holds no logic of its own.
--
--   F1             open / close          Escape   close
--   Up / Down      pick a command        Space    run it
--   Left / Right   change page
--
-- Spawned under the HUD by `course.luau` (only when `dev.ENABLED`), so
-- it follows the camera like the HUD. While it is open `game.ui_open`
-- is set: the spark freezes, doors and pedestals ignore Use.
local game = require("scripts/game")
local dev = require("scripts/dev")
local sound = require("scripts/sound")

local ROWS = 11
local ROW_Y = 30 -- the first row's y, in the panel
local ROW_H = 10
local ON = { r = 1, g = 0.8, b = 0.4, a = 1 }
local OFF = { r = 0.78, g = 0.72, b = 0.68, a = 1 }

function ready(self)
  self.panel = self:get_node("Panel")
  self.cursor_bar = self:get_node("Panel/Cursor")
  self.title = self:get_node("Panel/Title")
  self.info = self:get_node("Info")
  self.rows = {}
  for i = 1, ROWS do
    self.rows[i] = self:get_node("Panel/Row" .. i)
  end
  self.spark = tree.find("Spark")
  self.fps = 60
  self.armed = nil -- the command that waits for its second press
  self.panel.visible = false
end

local function page(): any
  return dev.PAGES[dev.cursor.page]
end

local function set_open(self, open: boolean)
  if open then
    -- F1 wins over the game's own panels (tree, menu, help, a card).
    local overlay = tree.find("Hud/Overlay")
    if game.ui_open and overlay then
      overlay:call("close_panel")
    end
    if not game.take_ui("dev") then
      return -- another panel has the screen
    end
  else
    game.release_ui("dev")
  end
  self.panel.visible = open
  self.armed = nil
  sound.play(if open then "sfx/ui_open.ogg" else "sfx/ui_close.ogg", 0.4)
end

-- Opened from a script (the anvil's secret, `secret.luau`).
function open(self)
  set_open(self, true)
end

local function move(self, dr: number, dp: number)
  self.armed = nil
  local c = dev.cursor
  if dp ~= 0 then
    c.page = (c.page - 1 + dp) % #dev.PAGES + 1
    c.row = math.min(c.row, #page().commands)
  end
  if dr ~= 0 then
    local n = #page().commands
    c.row = (c.row - 1 + dr) % n + 1
  end
  sound.play("sfx/ui_move.ogg", 0.35)
end

local function draw(self)
  local p = page()
  self.title.text = "DEV   < " .. p.title .. " >   " .. dev.cursor.page .. "/" .. #dev.PAGES
  -- A page longer than the panel scrolls with the cursor.
  local scroll = math.max(0, dev.cursor.row - ROWS)
  for i = 1, ROWS do
    local cmd = p.commands[i + scroll]
    local row = self.rows[i]
    if cmd then
      row.text = if cmd == self.armed then "press again: progress is lost" else dev.line(cmd)
      row.color = if cmd.flag and game.cheats[cmd.flag] then ON else OFF
    else
      row.text = ""
    end
  end
  local y = ROW_Y + (dev.cursor.row - scroll - 1) * ROW_H
  self.cursor_bar.position = vec2(160, y + 3)
end

local function info(self, dt)
  local c = game.cheats
  if not c.info or self.spark == nil then
    self.info.text = ""
    return
  end
  if dt > 0 then
    self.fps = self.fps * 0.9 + (1 / dt) * 0.1
  end
  local p, v = self.spark.position, self.spark.velocity
  local flags = ""
  for _, k in { "god", "fly", "open_doors", "free_shop" } do
    if c[k] then
      flags ..= " " .. string.upper(k)
    end
  end
  self.info.text = string.format("%s  x%d y%d  vx%d vy%d  %dfps%s", tostring(game.current), math.floor(p.x),
    math.floor(p.y), math.floor(v.x), math.floor(v.y), math.floor(self.fps + 0.5), flags)
end

function process(self, dt)
  local mine = game.ui_owner == "dev"
  if input.pressed("dev") then
    set_open(self, not mine)
  elseif mine then
    if input.pressed("back") then
      set_open(self, false)
    elseif input.pressed("more") then
      move(self, -1, 0)
    elseif input.pressed("less") then
      move(self, 1, 0)
    elseif input.pressed("left") then
      move(self, 0, -1)
    elseif input.pressed("right") then
      move(self, 0, 1)
    elseif input.pressed("jump") then
      local cmd = page().commands[dev.cursor.row]
      if cmd.wipes and self.armed ~= cmd then
        self.armed = cmd
        sound.play("sfx/deny.ogg", 0.4)
      else
        self.armed = nil
        sound.play("sfx/buy.ogg", 0.35, 1.2)
        dev.run(cmd.id)
      end
    end
  end
  if game.ui_owner == "dev" then
    draw(self)
  end
  info(self, dt)
end
