-- Saves: the player's progress in the game's `storage`, so a
-- closed game comes back where it was. There are no offline gains: the
-- afterglows earn only while the game is open.
--
-- What is kept: embers, shop levels, moves and their upgrades, relics,
-- heat and Kindles, each course's best time, afterglows and route,
-- story cards seen, the tutorial's step, play time, and the sound
-- switches. Not kept: the run in progress, the dev switches.
--
-- Keys: "save" holds everything but the routes; "route1"… hold each
-- course's route (x / y in whole pixels), written only when it
-- changes, since a route is the bulk of a save.
--
-- When: every AUTOSAVE_EVERY seconds of play, when a scene opens (a
-- door, a finished run, back from the ending), after a Kindle, a new
-- game or a sound switch. Never from the Bench or the balance bot.
local game = require("scripts/game")
local sound = require("scripts/sound")

local save = {}

save.VERSION = 1
save.AUTOSAVE_EVERY = 30

-- Seconds since the last write, and the route tables last written (by
-- course), so an unchanged route is not written again.
local since = 0
local written_routes = {}
local loaded = false

-- Scenes whose state is a test or a tool, not the player's.
local function playing(): boolean
  return game.current ~= "bench" and game.current ~= "balance"
end

local function copy(t: any): any
  local out = {}
  for k, v in t do
    out[k] = v
  end
  return out
end

local function route_out(r: any): any
  local x, y, flip = {}, {}, {}
  for i = 1, #r.x do
    x[i] = math.floor(r.x[i] + 0.5)
    y[i] = math.floor(r.y[i] + 0.5)
    flip[i] = r.flip[i] == true
  end
  return { step = r.step, time = r.time, motes = r.motes, x = x, y = y, clip = copy(r.clip), flip = flip }
end

-- A saved route, or nil when it does not hold together.
local function route_in(r: any): any
  if type(r) ~= "table" or type(r.x) ~= "table" or type(r.y) ~= "table" or #r.x == 0 then
    return nil
  end
  if #r.y ~= #r.x or type(r.clip) ~= "table" or type(r.flip) ~= "table" then
    return nil
  end
  if type(r.step) ~= "number" or type(r.time) ~= "number" or type(r.motes) ~= "number" or r.time <= 0 then
    return nil
  end
  return { step = r.step, time = r.time, motes = r.motes, x = r.x, y = r.y, clip = r.clip, flip = r.flip }
end

function save.snapshot(): any
  local relics = {}
  for id in game.relics do
    table.insert(relics, id)
  end
  table.sort(relics)
  local courses = {}
  for i = 1, #game.COURSES do
    local c = game.courses[i]
    courses[i] = { best = c.best or -1, glows = c.glows }
  end
  return {
    version = save.VERSION,
    embers = game.embers,
    lifetime = game.lifetime,
    levels = copy(game.levels),
    unlocks = copy(game.unlocks),
    tiers = copy(game.tiers),
    relics = relics,
    glows_made = game.glows_made,
    play_time = game.play_time,
    lit = game.lit,
    heat = game.heat,
    kindle_earned = game.kindle_earned,
    kindles = game.kindles,
    courses = courses,
    story_seen = copy(game.story_seen),
    tutorial = game.tutorial.step,
    moved = game.flags.moved,
    music = sound.music,
    sfx = sound.sfx,
  }
end

-- Write the save now (unless the Bench or the bot is running).
function save.write()
  if not playing() then
    return
  end
  -- Never over a save that was not read.
  save.load_once()
  since = 0
  storage.set("save", save.snapshot())
  for i = 1, #game.COURSES do
    local r = game.courses[i].route
    if r ~= written_routes[i] then
      if r then
        storage.set("route" .. i, route_out(r))
      else
        storage.remove("route" .. i)
      end
      written_routes[i] = r
    end
  end
end

-- Every frame of play, from the scenes that run the game's clock.
function save.tick(dt: number)
  since += dt
  if since >= save.AUTOSAVE_EVERY then
    save.write()
  end
end

local function number(v: any, default: number): number
  return if type(v) == "number" then v else default
end

-- Put the saved game into `game` (a new game first, so what a save
-- lacks starts fresh). Returns whether there was a save.
function save.load(): boolean
  local s = storage.get("save")
  if type(s) ~= "table" or number(s.version, 0) < 1 or number(s.version, 0) > save.VERSION then
    return false
  end
  game.new_game()
  game.embers = number(s.embers, 0)
  game.lifetime = number(s.lifetime, 0)
  game.glows_made = number(s.glows_made, 0)
  game.play_time = number(s.play_time, 0)
  game.lit = s.lit == true
  game.heat = number(s.heat, 0)
  game.kindle_earned = number(s.kindle_earned, 0)
  game.kindles = number(s.kindles, 0)
  for _, group in { "levels", "tiers" } do
    if type(s[group]) == "table" then
      for k in game[group] do
        game[group][k] = number(s[group][k], 0)
      end
    end
  end
  if type(s.unlocks) == "table" then
    for k in game.unlocks do
      game.unlocks[k] = s.unlocks[k] == true
    end
  end
  if type(s.relics) == "table" then
    for _, id in s.relics do
      if type(id) == "number" and game.COURSES[id] then
        game.relics[id] = true
      end
    end
  end
  for i = 1, #game.COURSES do
    local c = game.courses[i]
    local saved = if type(s.courses) == "table" then s.courses[i] else nil
    if type(saved) == "table" then
      local best = number(saved.best, -1)
      c.best = if best >= 0 then best else nil
      c.glows = number(saved.glows, 0)
    end
    c.route = route_in(storage.get("route" .. i))
    written_routes[i] = c.route
  end
  if type(s.story_seen) == "table" then
    for k, v in s.story_seen do
      game.story_seen[k] = v == true
    end
  end
  game.tutorial.step = number(s.tutorial, 1)
  game.flags.moved = s.moved == true
  if type(s.music) == "boolean" then
    sound.music = s.music
  end
  if type(s.sfx) == "boolean" then
    sound.sfx = s.sfx
  end
  since = 0
  return true
end

-- Load the save once, when the game opens: from the title screen, or
-- from the scene the editor plays alone (F6), which once wrote an empty
-- game over the save.
function save.load_once(): boolean
  if loaded then
    return false
  end
  loaded = true
  return save.load()
end

-- A new game: everything back to zero, and saved so.
function save.new_game()
  loaded = true
  game.new_game()
  save.write()
end

return save
