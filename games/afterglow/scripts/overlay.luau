-- The overlay: every panel drawn over the game, UI nodes on a
-- CanvasLayer (screen space, laid out by `Ui`, a UiRoot that
-- leaves the keys to the game). One panel at a
-- time has the screen (game.take_ui): the upgrade tree (TAB), the menu
-- (ESC), help (H) and story cards. The tutorial hint shows under them
-- and never stops the game.
--
-- On the title screen (game.current == "title") only help exists: no
-- tree, menu, story cards or tutorial.
local game = require("scripts/game")
local save = require("scripts/save")
local sound = require("scripts/sound")
local story = require("scripts/story")
local tutorial = require("scripts/tutorial")
local tree_view = require("scripts/ui/tree_view")
local menu_view = require("scripts/ui/menu_view")
local help_view = require("scripts/ui/help_view")
local card_view = require("scripts/ui/card_view")
local up = require("scripts/upgrades")

local PANELS = { tree = true, menu = true, help = true, card = true }

function ready(self)
  self.mode = if game.current == "title" then "title" else "game"
  local ui = self:get_node("Ui")
  self.tree = tree_view.new(ui)
  self.menu = menu_view.new(ui, "Menu")
  self.help = help_view.new(ui)
  self.card = card_view.new(ui)
  self.dim = ui:get_node("Dim")
  self.hint = ui:get_node("Hint")
  self.hint1 = ui:get_node("Hint/Line1")
  self.hint2 = ui:get_node("Hint/Line2")
  self.badge = ui:get_node("Badge")
  self.dim.visible = false
  self.hint.visible = false
end

local function switch_label(name: string, on: boolean): string
  return name .. (if on then ":  on" else ":  off")
end

-- The pause menu's items.
local function menu_items(self): any
  local items = {
    { label = "resume", run = function()
      return "close"
    end },
    { label = "upgrades", run = function()
      return "tree"
    end },
    { label = "help", run = function()
      return "help"
    end },
    { label = function()
      return switch_label("music", sound.music)
    end, switch = true, run = function()
      sound.set_music(not sound.music)
      save.write()
      return nil
    end },
    { label = function()
      return switch_label("sounds", sound.sfx)
    end, switch = true, run = function()
      sound.set_sfx(not sound.sfx)
      save.write()
      return nil
    end },
  }
  if type(game.current) == "number" and game.current > 0 then
    -- Take the next run as the route even if it earns less: to start over
    -- on a course, say after learning a better line.
    table.insert(items, { label = function()
      local c = game.course()
      return "next run sets route:  " .. (if c and c.retake then "yes" else "no")
    end, switch = true, run = function()
      local c = game.course()
      if c then
        c.retake = not c.retake
      end
      return nil
    end })
    table.insert(items, { label = "back to the hearth", run = function()
      return "home"
    end })
  end
  table.insert(items, { label = "title screen", run = function()
    return "title"
  end })
  return items
end

local function close_current(self)
  local owner = game.ui_owner
  if owner == "tree" then
    tree_view.close(self.tree)
  elseif owner == "menu" then
    menu_view.close(self.menu)
  elseif owner == "help" then
    help_view.close(self.help)
  elseif owner == "card" then
    card_view.close(self.card)
  end
  if owner and PANELS[owner] then
    game.release_ui(owner)
    sound.play("sfx/ui_close.ogg", 0.4)
  end
end

-- Opens panel `name` ("tree", "menu", "help", "card"), closing ours.
-- Other scripts call it too (the forge opens the tree).
function open(self, name: string, arg: any?): boolean
  if PANELS[game.ui_owner or ""] then
    close_current(self)
  end
  if not game.take_ui(name) then
    return false
  end
  if name == "tree" then
    tree_view.open(self.tree)
  elseif name == "menu" then
    self.menu.sel = 1 -- on "resume"
    menu_view.open(self.menu, "PAUSED", menu_items(self))
  elseif name == "help" then
    help_view.open(self.help)
  elseif name == "card" then
    card_view.open(self.card, arg)
  end
  sound.play(if name == "card" then "sfx/glow.ogg" else "sfx/ui_open.ogg", if name == "card" then 0.3 else 0.45)
  return true
end

-- Closes whichever of our panels is open (the dev panel takes over).
function close_panel(self)
  if PANELS[game.ui_owner or ""] then
    close_current(self)
  end
end

-- What a panel asked for when it closed.
local function follow(self, result: string?)
  if result == nil then
    return
  end
  if result == "tree" or result == "help" then
    open(self, result)
    return
  end
  close_current(self)
  if result == "ending" then
    tree.change_scene("scenes/ending.escene")
  elseif result == "home" then
    game.running = false
    game.return_door = game.current
    tree.change_scene("scenes/hearth.escene")
  elseif result == "title" then
    game.running = false
    tree.change_scene("scenes/title.escene")
  end
end

function process(self, dt)
  local owner = game.ui_owner
  if owner == "tree" then
    follow(self, tree_view.update(self.tree, dt))
  elseif owner == "menu" then
    follow(self, menu_view.update(self.menu, true))
  elseif owner == "help" then
    follow(self, help_view.update(self.help))
  elseif owner == "card" then
    follow(self, card_view.update(self.card, dt))
  elseif not game.ui_open then
    local card = if self.mode == "game" then story.next() else nil
    if card then
      open(self, "card", card)
    elseif self.mode == "game" and input.pressed("upgrades") then
      open(self, "tree")
    elseif self.mode == "game" and input.pressed("pause") then
      open(self, "menu")
    elseif input.pressed("help") then
      open(self, "help")
    end
  end
  self.dim.visible = PANELS[game.ui_owner or ""] == true
  -- Help's guard against the key that opened it lasts only to the end of
  -- this frame: it is for help opened by a script that runs before this
  -- one (the title's menu), whose key help's update above has just seen.
  -- Help opened here, after that update, needs no guard.
  self.help.fresh = false

  -- The tutorial's hint, when nothing covers the game.
  local l1, l2 = nil, nil
  if self.mode == "game" and not game.cheats.hide_hud then
    l1, l2 = tutorial.current(dt)
  end
  self.hint.visible = l1 ~= nil and not game.ui_open
  if l1 then
    self.hint1.text = l1
    self.hint2.text = l2 or ""
  end
  -- A small "TAB" badge when something in the tree can be bought.
  if self.mode == "game" then
    self.badge.visible = not game.ui_open and not game.cheats.hide_hud and up.anything_to_buy()
  else
    self.badge.visible = false
  end
end
