-- The title screen: start or continue, a new game, help, and the sound
-- switches. A new game starts with the intro. The save is read here,
-- once, so "continue" picks up where the last session stopped.
--
-- The scene is the workshop by night (tools/make_title.py draws it): the
-- fire's light wavers, snow falls behind the window, and a candle on the
-- mantle burns for each Kindle.
local game = require("scripts/game")
local sound = require("scripts/sound")
local menu_view = require("scripts/ui/menu_view")
local save = require("scripts/save")

local function started(): boolean
  return game.lifetime > 0 or game.story_seen.intro == true
end

local SNOW_TILE = 40 -- the flakes repeat every this many pixels

local function scenery(self, dt)
  self.t += dt
  local t = self.t
  -- Three slow waves that never line up: a fire's light, not a pulse.
  local a = 0.8 + 0.09 * math.sin(t * 2.3) + 0.06 * math.sin(t * 5.1 + 1) + 0.04 * math.sin(t * 11.7)
  self.light.modulate = { r = 1, g = 1, b = 1, a = a }
  local y = math.floor(t * 7) % SNOW_TILE
  self.snow.position = self.snow_top + vec2(0, y - SNOW_TILE)
end

function ready(self)
  self.t = 0
  self.light = self:get_node("Light")
  self.snow = self:get_node("Snow")
  self.snow_top = self.snow.position
  -- The saved game, the first time the title opens.
  save.load_once()
  game.current = "title"
  game.running = false
  game.ui_open, game.ui_owner = false, nil
  sound.scene_ready(self)
  for i = 1, 3 do
    self:get_node("Candle" .. i).visible = game.kindles >= i
  end
  if game.lit then
    self:get_node("Sub").text = "the forge is lit. stay a while"
  end
  self.sure = false
  self.overlay = tree.spawn("scenes/overlay.escene", self)
  self.menu = menu_view.new(self, "Menu")
  local items = {}
  table.insert(items, { label = if started() then "continue" else "start", run = function()
    return "start"
  end })
  if started() then
    -- It erases the save: the first press asks, the second does it.
    table.insert(items, { label = function()
      return if self.sure then "erase everything? again" else "new game"
    end, run = function()
      if not self.sure then
        self.sure = true
        sound.play("sfx/deny.ogg", 0.4)
        return nil
      end
      return "new"
    end })
  end
  table.insert(items, { label = "help", run = function()
    return "help"
  end })
  table.insert(items, { label = function()
    return "music:  " .. (if sound.music then "on" else "off")
  end, switch = true, run = function()
    sound.set_music(not sound.music)
    save.write()
    return nil
  end })
  table.insert(items, { label = function()
    return "sounds:  " .. (if sound.sfx then "on" else "off")
  end, switch = true, run = function()
    sound.set_sfx(not sound.sfx)
    save.write()
    return nil
  end })
  menu_view.open(self.menu, "", items)
end

function process(self, dt)
  scenery(self, dt)
  if game.ui_open then
    return -- help is open
  end
  local at = self.menu.sel
  local r = menu_view.update(self.menu, false)
  if self.menu.sel ~= at then
    self.sure = false
  end
  if r == "start" then
    tree.change_scene(if game.story_seen.intro then "scenes/hearth.escene" else "scenes/intro.escene")
  elseif r == "new" then
    save.new_game()
    tree.change_scene("scenes/intro.escene")
  elseif r == "help" then
    self.overlay:call("open", "help")
  end
end
