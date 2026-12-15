-- The title screen: start or continue, a new game, help, and the sound
-- switches. A new game starts with the intro. The save is read here,
-- once, so "continue" picks up where the last session stopped.
local game = require("scripts/game")
local sound = require("scripts/sound")
local menu_view = require("scripts/ui/menu_view")
local save = require("scripts/save")

local function started(): boolean
  return game.lifetime > 0 or game.story_seen.intro == true
end

function ready(self)
  -- The saved game, the first time the title opens.
  save.load_once()
  game.current = "title"
  game.running = false
  game.ui_open, game.ui_owner = false, nil
  sound.scene_ready(self)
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
