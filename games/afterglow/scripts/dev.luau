-- Dev tools: every shortcut a tester needs, in one place. The commands
-- are plain functions here; `dev_panel.luau` only shows them and runs
-- the one picked. Tests call them directly, so the panel and the tests
-- can never disagree about what a command does.
--
-- Adding a command: append an entry to a page in `dev.PAGES` with an
-- `id`, a `label` and either `run` (an action) or `flag` (a switch in
-- `game.cheats`). Nothing else needs to change. `wipes = true` marks one
-- that loses progress: the panel asks for a second press.
--
-- On in the released game too: Afterglow is there to try the engine
-- with, and the panel reaches all of it without playing two hours.
-- Every cheat starts off. Set it to false to ship without the panel:
-- it is then never spawned and F1 does nothing.
local game = require("scripts/game")
local sound = require("scripts/sound")
local story = require("scripts/story")

local dev = {}

dev.ENABLED = true

-- Where the panel was left (page, row), kept across scenes: a warp
-- reopens the same page on the same row.
dev.cursor = { page = 1, row = 1 }

-- The scenes a warp can reach, by name.
local function warp(scene: string, course: number?)
  return function()
    game.running = false
    game.ui_open, game.ui_owner = false, nil
    game.return_door = course
    tree.change_scene(scene)
  end
end

-- Every movement unlock.
function dev.unlock_moves()
  for k in game.unlocks do
    game.unlocks[k] = true
  end
end

-- Every move, and every shop upgrade at its top level (afterglows,
-- bought per course, are left alone).
function dev.max_upgrades()
  dev.unlock_moves()
  for kind, u in game.UPGRADES do
    if not u.per_course and not u.unlock then
      game.levels[kind] = u.max
    elseif u.tiers then
      game.tiers[kind] = #u.tiers.perks
    end
  end
end

-- Embers ×10 (at least +1K, so it helps from zero).
function dev.more_embers()
  game.earn(math.max(1000, game.embers * 9))
end

-- A Kindle now, whatever the act needs. The third lights the forge and
-- plays the ending, as in the game.
function dev.kindle()
  if not game.kindle(true) then
    game.say("dev: the forge is already lit")
    return
  end
  if game.lit then
    game.ui_open, game.ui_owner = false, nil
    tree.change_scene("scenes/ending.escene")
  else
    game.say("dev: kindled, act " .. game.act() .. ", heat " .. game.heat)
  end
end

-- Forget every route and best time (to replay the first-run flow).
function dev.clear_routes()
  for _, c in game.courses do
    c.route = nil
    c.best = nil
    c.glows = 0
  end
end

-- A new game: progress gone, dev switches kept, back to the hearth.
function dev.new_game()
  game.new_game()
  game.ui_open, game.ui_owner = false, nil
  tree.change_scene("scenes/hearth.escene")
end

-- Ten more afterglows on every course that has a route.
function dev.more_glows()
  local n = 0
  for _, c in game.courses do
    if c.route then
      c.glows += 10
      game.glows_made += 10
      n += 1
    end
  end
  if n == 0 then
    game.say("dev: no course has a route yet", 2)
  end
end

-- Ten minutes of income at once, as if the afterglows ran that long.
function dev.skip_time()
  local before = game.embers
  local current = game.current
  game.current = 0 -- the course on screen earns too
  game.tick(600)
  game.current = current
  game.say("dev: +" .. math.floor(game.embers - before) .. " embers in 10 minutes", 2)
end

-- The intro again (it ends in the hearth).
function dev.play_intro()
  game.running = false
  game.ui_open, game.ui_owner = false, nil
  tree.change_scene("scenes/intro.escene")
end

-- The tutorial from its first hint.
function dev.reset_tutorial()
  game.tutorial = { step = 1, timer = 0 }
  game.flags.moved = false
end

-- Every story card unread again (each shows on the next visit).
function dev.reset_story()
  local intro = game.story_seen.intro
  game.story_seen = { intro = intro }
  table.clear(story.queue)
end

function dev.toggle_music()
  sound.set_music(not sound.music)
end

function dev.toggle_sfx()
  sound.set_sfx(not sound.sfx)
end

-- What the tests' `test_grant` action does: every move and 10M embers.
function dev.test_grant()
  dev.unlock_moves()
  game.earn(10000000)
end

local function warps()
  local list = { { id = "warp_hearth", label = "HEARTH", run = warp("scenes/hearth.escene") } }
  for i, c in game.COURSES do
    table.insert(list, { id = "warp_" .. i, label = i .. " " .. c.name, run = warp("scenes/course" .. i .. ".escene") })
  end
  table.insert(list, { id = "warp_ending", label = "ENDING", run = warp("scenes/ending.escene") })
  table.insert(list, { id = "warp_bench", label = "BENCH", run = warp("scenes/bench.escene") })
  return list
end

-- The panel's pages, in order. A command with `flag` toggles
-- `game.cheats[flag]`; one with `run` calls it.
dev.PAGES = {
  {
    title = "PROGRESS",
    commands = {
      { id = "unlock_moves", label = "unlock every move", run = dev.unlock_moves },
      { id = "max_upgrades", label = "max every upgrade", run = dev.max_upgrades },
      { id = "embers", label = "embers x10", run = dev.more_embers },
      { id = "glows", label = "+10 afterglows (routed courses)", run = dev.more_glows },
      { id = "skip", label = "skip 10 minutes of income", run = dev.skip_time },
      { id = "open_doors", label = "open every door", flag = "open_doors" },
      { id = "free_shop", label = "free shop", flag = "free_shop" },
      { id = "kindle", label = "kindle now (next act)", run = dev.kindle },
      { id = "clear_routes", label = "clear routes and bests", wipes = true, run = dev.clear_routes },
      { id = "new_game", label = "new game", wipes = true, run = dev.new_game },
    },
  },
  { title = "WARP", commands = warps() },
  {
    title = "SPARK",
    commands = {
      { id = "god", label = "god mode (no falls)", flag = "god" },
      { id = "fly", label = "fly through walls", flag = "fly" },
      { id = "info", label = "debug info", flag = "info" },
    },
  },
  {
    title = "STORY & SCREEN",
    commands = {
      { id = "intro", label = "play the intro", run = dev.play_intro },
      { id = "ending", label = "play the ending", run = warp("scenes/ending.escene") },
      { id = "title", label = "title screen", run = warp("scenes/title.escene") },
      { id = "reset_tutorial", label = "restart the tutorial", run = dev.reset_tutorial },
      { id = "reset_story", label = "unread every story card", run = dev.reset_story },
      { id = "hide_hud", label = "hide the HUD", flag = "hide_hud" },
      { id = "music", label = "music", run = dev.toggle_music, state = function()
        return sound.music
      end },
      { id = "sfx", label = "sounds", run = dev.toggle_sfx, state = function()
        return sound.sfx
      end },
    },
  },
}

-- A command by id, or nil.
function dev.find(id: string): any
  for _, page in dev.PAGES do
    for _, cmd in page.commands do
      if cmd.id == id then
        return cmd
      end
    end
  end
  return nil
end

-- Runs command `id` (or flips its switch). Returns false if there is no
-- such command.
function dev.run(id: string): boolean
  local cmd = dev.find(id)
  if cmd == nil then
    return false
  end
  if cmd.flag then
    game.cheats[cmd.flag] = not game.cheats[cmd.flag]
    game.say("dev: " .. cmd.label .. (if game.cheats[cmd.flag] then " on" else " off"), 1.5)
  else
    cmd.run()
    if not string.find(cmd.id, "^warp_") and cmd.id ~= "kindle" then
      game.say("dev: " .. cmd.label, 1.5)
    end
  end
  return true
end

-- How a command reads in the panel: a switch shows its state.
function dev.line(cmd: any): string
  if cmd.flag then
    return (if game.cheats[cmd.flag] then "[x] " else "[ ] ") .. cmd.label
  elseif cmd.state then
    return (if cmd.state() then "[x] " else "[ ] ") .. cmd.label
  end
  return cmd.label
end

return dev
