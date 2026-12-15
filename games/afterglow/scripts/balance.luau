-- The balance bot: plays the economy, not the
-- platforming, for three players and prints when each reaches each Kindle
-- (the third lights the forge: the end) and each course. Runs in its own scene (`scenes/balance.escene`), so a
-- headless test can read the table; the game's state is set aside and
-- put back after.
--
-- The model: the player always runs the newest course open to them
-- (motes and the finish bonus every `best` seconds); every course with a
-- route earns from its afterglows by the formula; the bot buys greedily
-- (the cheapest upgrade), but saves for the next course's move when it
-- is under two minutes of income away. Stride makes every route faster.
-- A course's first route takes `learn` seconds (more for later courses)
-- of trying, which earns nothing.
local game = require("scripts/game")

local PROFILES = {
  { name = "good", best = { 7, 9, 9, 10, 11, 12, 11, 16 }, learn = 90 },
  { name = "average", best = { 11, 14, 13, 15, 17, 18, 16, 24 }, learn = 180 },
  { name = "slow", best = { 16, 20, 19, 22, 25, 26, 24, 34 }, learn = 360 },
}
local LIMIT = 8 * 3600 -- seconds simulated per player
local KEYS = { "embers", "lifetime", "levels", "unlocks", "heat", "kindle_earned", "kindles", "courses",
  "current", "earned", "rate", "running", "glows_made", "play_time", "lit" }

local function fresh()
  game.embers, game.lifetime, game.earned, game.rate = 0, 0, 0, 0
  game.levels = { value = 0, stride = 0 }
  game.unlocks = { double_jump = false, dash = false, wall_jump = false, glide = false, updraft = false, blink = false }
  game.heat, game.kindle_earned, game.kindles = 0, 0, 0
  game.glows_made, game.play_time, game.lit = 0, 0, false
  game.courses = {}
  for i = 1, #game.COURSES do
    game.courses[i] = { route = nil, best = nil, glows = 0, clock = 0, glow_serial = 0 }
  end
  game.current, game.running = "balance", false
end

local function minutes(t: number?): string
  return if t then tostring(math.floor(t / 60 + 0.5)) .. "m" else "-"
end

-- Records course `id`'s route at the player's best time, with Stride.
local function route(p, id: number)
  local t = p.best[id] / game.speed_mult()
  game.courses[id].route = { time = t, motes = game.COURSES[id].motes }
  game.courses[id].best = t
end

local function play(p)
  fresh()
  local t = 0
  local active = 0 -- the course being run (0: none yet)
  local learning = 0 -- seconds left before the next course's first route
  local opened = {}
  local kindled = {}
  local function next_course()
    return if active < #game.COURSES then active + 1 else nil
  end
  local function start_next()
    local n = next_course()
    if n and game.open(n) then
      active = n
      learning = p.learn * (1 + 0.5 * (n - 1))
      opened[n] = t
      return true
    end
    return false
  end
  start_next()
  while t < LIMIT do
    -- Earn for one second.
    local income = 0
    for id = 1, #game.COURSES do
      income += game.course_rate(id)
    end
    if learning > 0 then
      learning -= 1
      if learning <= 0 then
        route(p, active)
        if active == 4 then
          game.unlocks.wall_jump = true -- the cache, found on the first run
        end
      end
    else
      local c = game.COURSES[active]
      income += (c.motes + game.FINISH_BONUS) * game.mote_value(active) / game.courses[active].route.time
    end
    game.earn(income)
    t += 1

    -- Move on when the next course opens.
    if learning <= 0 and start_next() then
      continue
    end
    -- Kindle as soon as it is allowed.
    if game.can_kindle() then
      game.kindle()
      table.insert(kindled, t)
      if game.lit then
        break
      end
    end
    -- Save for the next course's move if it is close.
    local n = next_course()
    local want = n and game.COURSES[n].needs and game.COURSES[n].needs.unlock
    local act = want and game.UPGRADES[want] and (game.UPGRADES[want].act or 1)
    if want and not game.unlocks[want] and game.UPGRADES[want] and game.act() >= act then
      local price = game.cost(want)
      if game.embers >= price then
        game.buy(want)
      elseif price <= income * 120 then
        continue
      end
    end
    -- Otherwise buy the cheapest upgrades while they are affordable.
    while true do
      local best_kind, best_course, best_price = nil, nil, math.huge
      local function consider(kind: string, course: number?)
        local u = game.UPGRADES[kind]
        if game.level(kind, course) < u.max then
          local price = game.cost(kind, course)
          if price < best_price then
            best_kind, best_course, best_price = kind, course, price
          end
        end
      end
      consider("value")
      consider("stride")
      for id = 1, #game.COURSES do
        if game.courses[id].route then
          consider("glow", id)
        end
      end
      if best_kind == nil or game.embers < best_price then
        break
      end
      game.buy(best_kind :: string, best_course)
      if best_kind == "stride" then
        for id = 1, #game.COURSES do
          if game.courses[id].route then
            route(p, id)
          end
        end
      end
    end
  end
  local glows = 0
  for _, c in game.courses do
    glows += c.glows
  end
  return {
    name = p.name,
    opened = opened,
    kindled = kindled,
    glows = glows,
  }
end

function ready(self)
  local saved = {}
  for _, k in KEYS do
    saved[k] = game[k]
  end
  local lines = {}
  for _, p in PROFILES do
    local r = play(p)
    local courses = {}
    for c = 2, #game.COURSES do
      table.insert(courses, minutes(r.opened[c]))
    end
    table.insert(lines, string.format("%-8s k1 %s  k2 %s  k3 %s  courses %s", r.name, minutes(r.kindled[1]),
      minutes(r.kindled[2]), minutes(r.kindled[3]), table.concat(courses, " ")))
  end
  for _, k in KEYS do
    game[k] = saved[k]
  end
  for i, line in lines do
    self:get_node("Line" .. i).text = line
    print(line)
  end
end
