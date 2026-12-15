-- Afterglow's state and economy, shared by every script that requires it.
-- It lives as long as the script host, so it survives scene changes
-- (hearth ↔ courses). `scripts/save.luau` keeps it between sessions.
local num = require("scripts/num")

-- The player's progress (embers, levels, unlocks, heat, the courses'
-- routes…) is set by `game.new_game()` below, so a new game and the
-- first load start from the same place.
local game = {
  -- The scene playing: 0 is the hearth, 1… a course, "bench" the Bench.
  current = 0,
  -- The course whose door the spark comes back to in the hearth.
  return_door = nil,

  -- The run in progress (in a course).
  running = false,
  run_time = 0,
  run_motes = 0,

  -- Afterglow trails (particles): off in the game for now, a Bench switch.
  trails = false,

  -- Income per second, smoothed by the HUD's one-second tick.
  earned = 0,
  rate = 0,

  -- A message for the HUD, and how long it stays.
  flash = "",
  flash_time = 0,

  -- A panel over the game (the dev tools, the upgrade tree, the menu,
  -- help, a story card) takes the input: the spark and doors ignore it
  -- meanwhile. `ui_owner` names which panel has it.
  ui_open = false,
  ui_owner = nil,

  -- Dev tool switches (scripts/dev.luau). All off in a normal game; they
  -- survive `new_game` so a tester keeps them across a reset.
  cheats = {
    open_doors = false, -- every door opens, whatever it needs
    free_shop = false, -- buying costs nothing
    god = false, -- pits and soot put the spark back on its last floor, the run goes on
    fly = false, -- the spark flies through walls (no gravity, no collision)
    info = false, -- a line of debug info at the bottom of the screen
    hide_hud = false, -- no counters, hints or tutorial (for screenshots)
  },
}

-- The courses. `route` is the best run, which the afterglows replay:
-- { step, time, motes, x = {}, y = {}, clip = {}, flip = {} }.
-- `needs`: an unlock, or a course that must have a route first.
-- `motes`: how many the course holds (the balance bot's input).
game.COURSES = {
  { name = "ASH STEPS", motes = 25, needs = nil },
  { name = "BELLOWS", motes = 24, needs = { course = 1 } },
  { name = "CHIMNEY", motes = 23, needs = { unlock = "double_jump", course = 2 } },
  { name = "SLAG RUN", motes = 27, needs = { unlock = "dash", course = 3 } },
  { name = "FLUE", motes = 25, needs = { unlock = "wall_jump", course = 4 } },
  { name = "CINDER SKY", motes = 29, needs = { unlock = "glide", course = 5 } },
  { name = "UPDRAFT", motes = 26, needs = { unlock = "updraft", course = 6 } },
  { name = "CROWN", motes = 35, needs = { unlock = "blink", course = 7 } },
  -- Under the mountain: harder side courses, with lifts and traps.
  { name = "GLASS MINE", side = true, motes = 39, needs = { unlock = "dash", course = 4 } },
  { name = "FURNACE HEART", side = true, motes = 52, needs = { unlock = "blink", course = 8 } },
  -- Built in the editor alone: a long low run through soot.
  { name = "DEEP SEAM", side = true, motes = 25, needs = { unlock = "glide", course = 9 } },
}

-- A route's worth: what one loop gathers per second, which is what the
-- afterglows earn on it. A finished run replaces the route when it is
-- worth more, not only when it is faster: a quick run past every ember
-- must not lock the course on a poor route. `retake` (a menu switch)
-- makes the next run the route whatever it is worth.
function game.route_worth(motes: number, time: number): number
  return motes / math.max(time, 0.001)
end

function game.takes_route(c: any, motes: number, time: number): boolean
  if c.route == nil or c.retake then
    return true
  end
  return game.route_worth(motes, time) > game.route_worth(c.route.motes, c.route.time) + 1e-6
end

-- "12 embers in 18.3s", for doors, the HUD and the tree.
function game.route_text(c: any): string
  if c == nil or c.route == nil then
    return ""
  end
  return c.route.motes .. " embers in " .. num.time(c.route.time) .. "s"
end

-- How a missing unlock is named on a shut door.
game.UNLOCK_HINTS = {
  double_jump = "needs double jump",
  dash = "needs dash",
  wall_jump = "find wall-jump in slag run",
  glide = "needs glide",
  updraft = "needs updraft",
  blink = "needs blink",
}

local function new_course()
  return { route = nil, best = nil, glows = 0, clock = 0, glow_serial = 0, retake = false }
end

-- Everything the player has earned back to zero: a new game. Settings
-- (trails) and the dev switches stay.
function game.new_game()
  game.embers = 0
  game.lifetime = 0
  game.levels = { value = 0, stride = 0 }
  game.unlocks = { double_jump = false, dash = false, wall_jump = false, glide = false, updraft = false, blink = false }
  -- Each owned move's upgrades (0..3): game.UPGRADES[move].tiers. They
  -- stay through a Kindle, like the moves.
  game.tiers = { double_jump = 0, dash = 0, wall_jump = 0, glide = 0, updraft = 0, blink = 0 }
  -- Relics found (one hidden in each course, see relic.luau): each adds
  -- RELIC_BONUS to all income, for good.
  game.relics = {}
  -- For the ending: every afterglow ever bought, seconds played, and
  -- whether the third Kindle has lit the forge.
  game.glows_made = 0
  game.play_time = 0
  game.lit = false
  -- Kindle (the soft reset): heat multiplies all income, and
  -- `kindle_earned` counts the embers earned since the last Kindle.
  game.heat = 0
  game.kindle_earned = 0
  game.kindles = 0
  game.courses = {}
  for i = 1, #game.COURSES do
    game.courses[i] = new_course()
  end
  game.return_door = nil
  game.running = false
  game.run_time = 0
  game.run_motes = 0
  game.earned = 0
  game.rate = 0
  -- Story cards already shown, and tutorial steps done.
  game.story_seen = {}
  game.tutorial = { step = 1, timer = 0 }
  -- Things the tutorial watches for.
  game.flags = { moved = false }
end

-- Opens or closes the panel `owner` over the game. Only one at a time:
-- returns false if another panel has the screen.
function game.take_ui(owner: string): boolean
  if game.ui_open and game.ui_owner ~= owner then
    return false
  end
  game.ui_open = true
  game.ui_owner = owner
  return true
end

function game.release_ui(owner: string)
  if game.ui_owner == owner then
    game.ui_open = false
    game.ui_owner = nil
  end
end

game.new_game()

-- The hearth's upgrades (a first pass). `per_course`
-- upgrades are bought at a course's door, for that course.
game.UPGRADES = {
  value = { title = "MOTE VALUE", base = 10, growth = 1.5, max = 50 },
  stride = { title = "STRIDE", base = 40, growth = 1.8, max = 8 },
  glow = { title = "AFTERGLOW", base = 15, growth = 1.45, max = 500, per_course = true },
  -- Moves. `tiers`: what an owned move's node buys next, three times
  -- (base × growth^tier), each step named by `perks`.
  double_jump = { title = "DOUBLE JUMP", base = 150, growth = 1, max = 1, unlock = true,
    tiers = { base = 900, growth = 5, perks = { "higher air jump", "higher still", "a third jump" } } },
  -- `requires`: the move before it in the upgrade tree.
  dash = { title = "DASH", base = 1500, growth = 1, max = 1, unlock = true, requires = "double_jump",
    tiers = { base = 8000, growth = 5, perks = { "longer dash", "longer still", "a second air dash" } } },
  -- Found in slag run's cache, not bought; its upgrades are.
  wall_jump = { title = "WALL-JUMP", base = 0, growth = 1, max = 1, unlock = true, found = true,
    tiers = { base = 25000, growth = 5, perks = { "slower wall slide", "stronger kick", "cling to walls" } } },
  -- Act 2 (after the first Kindle) and act 3 (after the second).
  glide = { title = "GLIDE", base = 40000, growth = 1, max = 1, unlock = true, act = 2, requires = "dash",
    tiers = { base = 200000, growth = 5, perks = { "slower fall", "faster glide", "slower still" } } },
  updraft = { title = "UPDRAFT", base = 1000000, growth = 1, max = 1, unlock = true, act = 2, requires = "glide",
    tiers = { base = 4000000, growth = 5, perks = { "stronger lift", "faster climb", "stronger still" } } },
  blink = { title = "BLINK", base = 15000000, growth = 1, max = 1, unlock = true, act = 3, requires = "updraft",
    tiers = { base = 60000000, growth = 5, perks = { "longer blink", "longer still", "blink twice" } } },
}

-- A move's upgrades bought, 0 when it is not owned.
function game.tier(move: string): number
  return if game.unlocks[move] then game.tiers[move] or 0 else 0
end

-- The most an upgrade's level can be: a move counts its tiers.
function game.max_level(kind: string): number
  local u = game.UPGRADES[kind]
  return u.max + (if u.tiers then #u.tiers.perks else 0)
end

-- Relics: each found one adds this share to all income.
game.RELIC_BONUS = 0.1

function game.relic_mult(): number
  local n = 0
  for _ in game.relics do
    n += 1
  end
  return 1 + game.RELIC_BONUS * n
end

-- Kindle, once an act: possible once the act's last course has a route,
-- for floor(log10(embers since the last Kindle)) - KINDLE_K[act] heat (1
-- at 100K in act 1, 2 at 1M). The third Kindle lights the forge: the end.
game.KINDLE_AFTER = { 5, 7, 8 }
game.KINDLE_K = { 4, 5, 6 }

game.FINISH_BONUS = 5

-- The spark's clips (sprites/spark.esprites), by number: a route
-- records the number, an afterglow plays the name.
game.CLIPS = {
  "idle", "run", "skid", "jump_rise", "apex", "fall", "land", "double_jump", "dash",
  "wall_slide", "wall_kick", "glide", "updraft", "blink_out", "blink_in", "respawn", "finish",
}
game.CLIP_INDEX = {}
for i, name in game.CLIPS do
  game.CLIP_INDEX[name] = i
end

-- The camera's offset from the spark (look-ahead and shake), set by the
-- spark every frame. The HUD adds it too, so it stays on screen.
game.cam = vec2(0, 0)

-- The course being played, or nil in the hearth. The Bench keeps its
-- own entry under "bench".
function game.course(id: any?): any
  id = id or game.current
  if id == 0 then
    return nil
  end
  if game.courses[id] == nil then
    game.courses[id] = new_course()
  end
  return game.courses[id]
end

function game.level(kind: string, course: number?): number
  local u = game.UPGRADES[kind]
  if u.per_course then
    return game.course(course).glows
  elseif u.unlock then
    return if game.unlocks[kind] then 1 + game.tier(kind) else 0
  end
  return game.levels[kind]
end

function game.cost(kind: string, course: number?): number
  local u = game.UPGRADES[kind]
  if u.tiers and game.unlocks[kind] then
    return math.floor(u.tiers.base * u.tiers.growth ^ game.tier(kind) + 0.5)
  end
  local base = u.base
  if u.per_course then
    base *= (course or 1) ^ 2
  end
  return math.floor(base * u.growth ^ game.level(kind, course) + 0.5)
end

-- What one mote is worth in course `c`: later courses pay more.
function game.mote_value(c: number?): number
  c = c or (if type(game.current) == "number" and game.current > 0 then game.current else 1)
  return (1 + game.levels.value) * c * game.heat_mult() * game.relic_mult()
end

-- Every heat doubles income (first pass; heat upgrades come later).
function game.heat_mult(): number
  return 2 ^ game.heat
end

-- Afterglows of the course being played.
function game.glows(): number
  local c = game.course()
  return if c then c.glows else 0
end

function game.speed_mult(): number
  return 1 + 0.08 * game.levels.stride
end

function game.earn(n: number)
  game.embers += n
  game.lifetime += n
  game.earned += n
  game.kindle_earned += n
end

-- Heat a Kindle would give now, and whether one is allowed (with why not).
function game.act(): number
  return math.min(game.kindles + 1, #game.KINDLE_AFTER)
end

function game.heat_gain(): number
  local k = game.KINDLE_K[game.act()]
  return math.max(0, math.floor(math.log10(math.max(1, game.kindle_earned))) - k)
end

function game.can_kindle(): (boolean, string?)
  if game.lit then
    return false, "the forge is lit"
  end
  local last = game.KINDLE_AFTER[game.kindles + 1]
  if last == nil or game.COURSES[last] == nil then
    return false, "the next act is still cold"
  end
  if game.courses[last].route == nil then
    return false, "finish " .. string.lower(game.COURSES[last].name)
  end
  if game.heat_gain() < 1 then
    local target = 10 ^ (game.KINDLE_K[game.act()] + 1)
    return false, "earn " .. num.format(target) .. " embers this act (" .. num.format(game.kindle_earned) .. ")"
  end
  return true, nil
end

-- The soft reset: embers, shop levels and afterglows go; routes, best
-- times and movement stay; heat grows.
-- `force` (the dev tools) skips the checks and gives at least one heat.
function game.kindle(force: boolean?): boolean
  if force then
    if game.lit then
      return false
    end
  elseif not game.can_kindle() then
    return false
  end
  game.heat += if force then math.max(1, game.heat_gain()) else game.heat_gain()
  game.kindles += 1
  if game.kindles >= #game.KINDLE_AFTER then
    game.lit = true
  end
  game.embers = 0
  game.kindle_earned = 0
  game.levels = { value = 0, stride = 0 }
  for _, c in game.courses do
    c.glows = 0
  end
  return true
end

-- Whether course `id` can be entered, and if not, why.
function game.open(id: number): (boolean, string?)
  local needs = game.COURSES[id].needs
  if needs == nil or game.cheats.open_doors then
    return true, nil
  end
  if needs.course and game.courses[needs.course].route == nil then
    return false, "finish " .. string.lower(game.COURSES[needs.course].name)
  end
  if needs.unlock and not game.unlocks[needs.unlock] then
    return false, game.UNLOCK_HINTS[needs.unlock]
  end
  return true, nil
end

-- Buy one level of `kind` (for `course` if it is per course). Returns
-- whether it was bought, and why not.
function game.buy(kind: string, course: number?): (boolean, string?)
  local u = game.UPGRADES[kind]
  if u.per_course and game.course(course).route == nil then
    return false, "finish a run first"
  end
  if u.act and game.act() < u.act then
    return false, "kindle first"
  end
  if u.requires and not game.unlocks[u.requires] then
    return false, "needs " .. string.lower(game.UPGRADES[u.requires].title)
  end
  if game.level(kind, course) >= game.max_level(kind) then
    return false, "maxed"
  end
  if u.found and not game.unlocks[kind] then
    return false, "not found yet"
  end
  local price = if game.cheats.free_shop then 0 else game.cost(kind, course)
  if game.embers < price then
    return false, "not enough embers"
  end
  game.embers -= price
  if u.per_course then
    game.course(course).glows += 1
    game.glows_made += 1
  elseif u.unlock and game.unlocks[kind] then
    game.tiers[kind] += 1
  elseif u.unlock then
    game.unlocks[kind] = true
  else
    game.levels[kind] += 1
  end
  return true, nil
end

-- Embers a second from the afterglows of course `id`: what one loop of its
-- route gathers, over the route's time.
function game.course_rate(id: any): number
  local c = game.courses[id]
  if c == nil or c.route == nil or c.glows == 0 then
    return 0
  end
  return c.glows * c.route.motes * game.mote_value(id) / c.route.time
end

-- Every frame, from any scene: the courses not on screen earn by the
-- formula; the one on screen earns through its real afterglows.
function game.tick(dt: number)
  game.play_time += dt
  local income = 0
  for id = 1, #game.COURSES do
    if id ~= game.current then
      income += game.course_rate(id)
    end
  end
  if income > 0 then
    game.earn(income * dt)
  end
end

-- Where afterglow `slot` of the course on screen is on its route now:
-- its place, clip and flip. The afterglows are spaced evenly.
function game.route_at(slot: number): (vector, number, boolean)
  local c = game.course()
  local r = c.route
  local n = math.max(1, c.glows)
  local t = (c.clock + ((slot - 1) % n) * r.time / n) % r.time
  local f = t / r.step
  local k = math.floor(f) + 1
  local a = f - (k - 1)
  local x1, y1 = r.x[k], r.y[k]
  local x2, y2 = r.x[k + 1] or x1, r.y[k + 1] or y1
  return vec2(x1 + (x2 - x1) * a, y1 + (y2 - y1) * a), r.clip[k], r.flip[k]
end

-- The camera's top-left in the world, as Camera2D computes it: the spark
-- plus the camera offset, kept inside the scene's limits. The HUD and the
-- parallax skies both use it, so they agree to the pixel.
function game.view_origin(spark_pos: vector, width: number, height: number): vector
  local p = spark_pos + game.cam
  local cx = math.clamp(p.x, 160, math.max(160, width - 160))
  local cy = math.clamp(p.y, 90, math.max(90, height - 90))
  return vec2(math.floor(cx - 160 + 0.5), math.floor(cy - 90 + 0.5))
end

-- Motes gathered close together climb a major pentatonic scale (the
-- chime is tuned to A5), so a good run plays a little tune; a pause of
-- more than a second starts it again at the bottom.
local PENTATONIC = { 0, 2, 4, 7, 9, 12, 14, 16, 19, 21, 24 }
local chain = { step = 0, last = -10 }
function game.mote_pitch(): number
  if game.play_time - chain.last > 1.0 then
    chain.step = 0
  end
  chain.last = game.play_time
  chain.step = math.min(chain.step + 1, #PENTATONIC)
  return 2 ^ ((PENTATONIC[chain.step] - 5) / 12) -- starts at E5, under the A
end

function game.say(text: string, seconds: number?)
  game.flash = text
  game.flash_time = seconds or 2.5
end

return game
