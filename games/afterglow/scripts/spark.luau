-- The spark: runs, jumps (coyote time, a jump buffer, a short hop on
-- release), and once they are owned double-jumps, dashes, wall-jumps,
-- glides (hold jump while falling), rides updrafts and blinks.
-- Records its run for the afterglows and banks embers at the finish.
--
-- Every feel number is in `export` (tweak them live in the
-- editor's inspector); the sprite has a clip per move and faces the way
-- it should; squash and stretch, lean, dust, afterimages, camera
-- look-ahead and shake, and footsteps make it feel alive.
local game = require("scripts/game")
local num = require("scripts/num")
local sound = require("scripts/sound")

export = {
  speed = 100, jump = 270, air_jump = 240, gravity = 900, jump_cut = 0.45, fall_y = 200,
  -- The arc: falling is heavier, and the top of a held jump hangs.
  fall_mult = 1.2, apex_mult = 0.55, apex_band = 45,
  -- Steering: how fast the run reaches its speed (per second), on the
  -- floor, turning around on the floor, and in the air.
  grip = 22, turn_grip = 34, air_grip = 12,
  -- Forgiveness: slide past a ceiling corner, pop up onto a ledge.
  corner = 4, ledge = 4,
  -- Juice (0 turns each off).
  squash = 1, lean = 0.12, shake = 1, look_ahead = 28,
}

local COYOTE = 0.1
local BUFFER = 0.1
local STEP = 1 / 30 -- route samples per second: 30
local MAX_FALL = 420

local DASH_SPEED = 320
local DASH_TIME = 0.15
local DASH_FREEZE = 0.035 -- the hit-stop when a dash starts
local DASH_KEEP = 1.15 -- run speed kept after a dash, as a share
local GHOST_EVERY = 0.03
local WALL_SLIDE = 55 -- the fastest fall while sliding down a wall
local WALL_KICK = 150 -- a wall-jump's push away from the wall
local WALL_LOCK = 0.16 -- seconds the push overrides steering
local WALL_GRACE = 0.08 -- a wall-jump still works this long after leaving
local GLIDE_FALL = 35 -- the fastest fall while gliding
local GLIDE_SPEED = 1.15 -- run speed while gliding, as a share
local RISE = 120 -- the fastest climb on an updraft
local BLINK = 48 -- pixels
local HALF = vec2(5, 7) -- half the collision box
local SOLID = { ["#"] = true, ["="] = true, r = true }
local TILE = 12
local LOOK = vec2(-12, -24) -- the sprite's top-left from the pivot (the feet)
local FEET = vec2(0, 7)

-- One-shot clips: how long each holds before the state picks again.
local ONCE = { land = 0.15, skid = 0.17, double_jump = 0.21, wall_kick = 0.125, blink_in = 0.1, respawn = 0.31 }

function ready(self)
  self.coyote = 0
  self.buffer = 0
  self.air_jumps = 0
  self.facing = 1
  self.spawn = self.position
  self.safe = self.position
  self.pivot = self:get_node("Pivot")
  self.look = self:get_node("Pivot/Look")
  self.trail = self:get_node("Trail")
  self.burst = self:get_node("Burst")
  self.dust = self:get_node("Dust")
  self.scrape = self:get_node("Scrape")
  self.view = tree.find("View")
  self.fx = tree.find("Fx")
  self.ghosts = {}
  self.ghost_next = 1
  self.ghost_due = 0
  self.rec = nil
  self.rec_due = 0
  -- One-frame presses, caught in `process` and used by the next physics
  -- step: on a display faster than 60 Hz some frames have no physics
  -- step, and a press read only there can be missed.
  self.jump_pressed = false
  self.jump_released = false
  self.dash_pressed = false
  self.dash_time = 0
  self.dash_ready = false
  self.freeze = 0
  self.wall = 0 -- the side of a wall the spark is pressed against: -1, 1, or 0
  self.wall_time = 0
  self.wall_lock = 0
  self.last_wall = 1
  self.blink_pressed = false
  self.blink_ready = false
  self.gliding = false
  self.lift = 0 -- the updrafts the spark is in, summed (vents add to it)
  -- The sprite: the clip playing, a one-shot holding it, squash and
  -- stretch (a spring back to 1), and the run's footstep frame.
  self.clip = "idle"
  self.once = 0
  self.sq = vec2(1, 1)
  self.sq_v = vec2(0, 0)
  self.step_frame = -1
  -- The camera: where it looks (it starts on the spark, already
  -- settled: no swoop on entering a scene), and shake.
  self.cam = vec2(0, 0)
  snap_camera(self)
  self.shake_t = 0
  self.shake_k = 0
  local ground = tree.find("Ground")
  self.rows = if ground then ground.rows else {}
  play(self, "respawn")
end

-- Vents call these as the spark enters and leaves them.
function add_lift(self, strength: number)
  self.lift += strength
end

function remove_lift(self, strength: number)
  self.lift = math.max(0, self.lift - strength)
end

-- Whether the collision box centred on `p` overlaps a solid tile of the
-- Ground map (the map sits at the origin). Blink, corner correction and
-- the ledge pop use it; there is no physics query from Luau.
local function blocked(self, p: vector): boolean
  local c0 = math.floor((p.x - HALF.x + 0.5) / TILE)
  local c1 = math.floor((p.x + HALF.x - 0.5) / TILE)
  local r0 = math.floor((p.y - HALF.y + 0.5) / TILE)
  local r1 = math.floor((p.y + HALF.y - 0.5) / TILE)
  for r = r0, r1 do
    local row = self.rows[r + 1]
    if row then
      for c = c0, c1 do
        if SOLID[string.sub(row, c + 1, c + 1)] then
          return true
        end
      end
    end
  end
  return false
end

-- --- Juice -----------------------------------------------------------------

-- Starts `clip`; a one-shot (ONCE) holds until it is done.
function play(self, clip: string)
  self.clip = clip
  self.once = ONCE[clip] or 0
  self.look.clip = clip
  self.look.playing = true
end

-- A squash (x wide, y short) or stretch, springing back to round.
local function squash(self, x: number, y: number)
  local k = self.squash
  self.sq = vec2(1 + (x - 1) * k, 1 + (y - 1) * k)
  self.sq_v = vec2(0, 0)
end

-- The camera's feel. CAM_ABOVE: how far above the ground under the
-- spark the view centres (more room to see up). CAM_UP / CAM_DOWN: the
-- window the spark leaves before the camera follows it off the ground.
-- CAM_SLACK: the most the view trails the spark. CAM_TURN_DELAY: how
-- long a new facing is held before the look-ahead swings to it.
local CAM_ABOVE = 10
local CAM_UP = 30
local CAM_DOWN = 18
local CAM_SLACK_X = 70
local CAM_SLACK_Y = 60
local CAM_TURN_DELAY = 0.22
-- How long the view takes to catch up (a critically damped spring, so it
-- eases in and settles, with no slow crawl at the end): across, up and
-- down, and down while falling fast. CAM_LEAD_TIME: how fast the
-- look-ahead grows and shrinks with the spark's speed.
local CAM_TIME_X = 0.32
local CAM_TIME_Y = 0.24
local CAM_TIME_FALL = 0.1
local CAM_LEAD_TIME = 0.45

-- One step of a critically damped spring from `cur` toward `target`
-- (`vel` its speed): eases out and arrives, whatever the frame rate.
local function smooth_damp(cur: number, target: number, vel: number, time: number, dt: number): (number, number)
  local omega = 2 / time
  local x = omega * dt
  local decay = 1 / (1 + x + 0.48 * x * x + 0.235 * x * x * x)
  local change = cur - target
  local temp = (vel + omega * change) * dt
  vel = (vel - omega * temp) * decay
  local out = target + (change + temp) * decay
  -- Settled: stop exactly, so the pixel-snapped view never ticks.
  if math.abs(out - target) < 0.05 and math.abs(vel) < 1 then
    return target, 0
  end
  return out, vel
end

-- Puts the camera on the spark at once (scene entry, a respawn).
function snap_camera(self)
  self.cam_face = self.facing or 1
  self.cam_turn = 0
  self.cam_floor = self.position.y
  self.cam_lead = self.cam_face * self.look_ahead * 0.4
  self.cam_lead_v = 0
  self.cam_v = vec2(0, 0)
  self.focus = self.position + vec2(self.cam_lead, -CAM_ABOVE)
end

local function shake(self, strength: number, seconds: number)
  if strength * self.shake > self.shake_k or self.shake_t <= 0 then
    self.shake_k = strength * self.shake
    self.shake_t = seconds
  end
end

local function puff(self)
  self.dust.emitting = true
end

-- Leaves an afterimage of the current frame where the spark is.
local function ghost(self)
  if self.fx == nil then
    return
  end
  if #self.ghosts < 6 then
    table.insert(self.ghosts, tree.spawn("scenes/ghost.escene", self.fx))
  end
  local g = self.ghosts[self.ghost_next]
  self.ghost_next = self.ghost_next % 6 + 1
  if g then
    g:call("show", self.position + FEET + LOOK, self.clip, self.look.frame, self.facing < 0)
  end
end

-- A sound with a little pitch jitter, so repeats never sound canned.
local function sfx(path: string, volume: number, pitch: number?)
  sound.play(path, volume, (pitch or 1) * (0.92 + math.random() * 0.16))
end

-- --- Moves -----------------------------------------------------------------

-- Blink: up to BLINK pixels ahead (more with its upgrades), to the
-- furthest free spot.
local function blink(self): boolean
  for d = BLINK + 12 * math.min(game.tier("blink"), 2), 16, -4 do
    local to = self.position + vec2(self.facing * d, 0)
    if not blocked(self, to) then
      self.position = to
      return true
    end
  end
  return false
end

function process(self, dt)
  -- A panel (the dev tools) has the input.
  if game.ui_open then
    return
  end
  if input.pressed("jump") then
    self.jump_pressed = true
  end
  if input.released("jump") then
    self.jump_released = true
  end
  if input.pressed("dash") then
    self.dash_pressed = true
  end
  if input.pressed("blink") then
    self.blink_pressed = true
  end
  if input.pressed("restart") then
    if game.current == 0 then
      self.position = self.spawn
      self.velocity = vec2(0, 0)
    else
      home(self)
    end
  elseif input.pressed("bench") and game.current == 0 then
    tree.change_scene("scenes/bench.escene")
  end
end

local function record(self)
  local r = self.rec
  while game.run_time >= self.rec_due do
    local p = self.position
    table.insert(r.x, p.x)
    table.insert(r.y, p.y)
    table.insert(r.clip, game.CLIP_INDEX[self.clip])
    table.insert(r.flip, self.facing < 0)
    self.rec_due += STEP
  end
end

-- Dev: fly through walls, no gravity, no run (a flight would record a
-- route no one could run).
local FLY = 200

local function fly(self, dt)
  if game.running then
    game.running = false
    self.rec = nil
  end
  local d = input.vector("left", "right", "more", "less")
  self.position += d * FLY * dt
  self.velocity = vec2(0, 0)
  if d.x ~= 0 then
    self.facing = if d.x > 0 then 1 else -1
  end
  if self.clip ~= "apex" then
    play(self, "apex")
  end
  self.look.flip_h = self.facing < 0
end

-- Which clip the state calls for (when no one-shot holds the sprite).
local function pick_clip(self, on_floor: boolean, dir: number, vx: number): string
  local vy = self.velocity.y
  if self.dash_time > 0 or self.freeze > 0 then
    return "dash"
  end
  if on_floor then
    if self.turning then
      return "skid"
    end
    return if math.abs(vx) > 12 then "run" else "idle"
  end
  if self.wall ~= 0 and game.unlocks.wall_jump and vy >= 0 then
    return "wall_slide"
  end
  if self.gliding then
    return if game.unlocks.updraft and self.lift > 0 then "updraft" else "glide"
  end
  if vy < -self.apex_band then
    return "jump_rise"
  elseif vy < self.apex_band then
    return "apex"
  end
  return "fall"
end

-- The sprite, the juice and the camera, once the spark has moved.
local function animate(self, dt, was_on_floor: boolean, on_floor: boolean, dir: number, vx: number, impact: number)
  -- Landing: a squash as deep as the fall was fast, dust, a thud.
  if on_floor and not was_on_floor then
    local k = math.clamp(impact / MAX_FALL, 0, 1)
    if impact > 60 then
      squash(self, 1 + 0.4 * k, 1 - 0.35 * k)
      play(self, "land")
      puff(self)
      sfx("sfx/land.ogg", 0.2 + 0.25 * k)
    end
    if impact > 380 then
      shake(self, 3, 0.18)
    end
  end
  -- Leaving the floor cancels the floor's one-shots.
  if not on_floor and (self.clip == "land" or self.clip == "skid") then
    self.once = 0
  end

  if self.once > 0 then
    self.once -= dt
  end
  if self.once <= 0 then
    local clip = pick_clip(self, on_floor, dir, vx)
    if clip == "skid" and self.clip ~= "skid" then
      puff(self)
      sfx("sfx/skid.ogg", 0.25)
      play(self, "skid")
    elseif clip ~= self.clip then
      play(self, clip)
    end
  end

  -- Footsteps on the run's contact frames.
  if self.clip == "run" then
    local f = self.look.frame
    if f ~= self.step_frame and (f == 1 or f == 5) then
      sfx("sfx/step.ogg", 0.18)
    end
    self.step_frame = f
  else
    self.step_frame = -1
  end

  -- Facing: the input, except on a wall (face away from it) and while a
  -- dash or a wall-kick carries the spark.
  if self.wall ~= 0 and game.unlocks.wall_jump and not on_floor then
    self.facing = -self.wall
  elseif dir ~= 0 and self.dash_time <= 0 and self.wall_lock <= 0 and self.freeze <= 0 then
    self.facing = dir
  end
  self.look.flip_h = self.facing < 0

  -- Squash and stretch: a spring back to 1, a little bouncy.
  local d = vec2(1, 1) - self.sq
  self.sq_v += d * (420 * dt) - self.sq_v * math.min(1, 16 * dt)
  self.sq += self.sq_v * dt
  self.pivot.scale = self.sq
  -- Lean into the run (the pivot is at the feet, so the top tips).
  local lean = math.clamp(vx / 160, -1, 1) * self.lean
  if self.clip == "wall_slide" or self.clip == "dash" then
    lean = 0
  end
  self.pivot.rotation = self.pivot.rotation + (lean - self.pivot.rotation) * math.min(1, dt * 12)

  -- Particles.
  self.trail.rate = if self.clip == "idle" then 0 else 28
  if self.clip == "wall_slide" then
    self.scrape.position = vec2(self.wall * 5, 0)
    self.scrape.rate = 40
  else
    self.scrape.rate = 0
  end
  if self.dash_time > 0 then
    self.ghost_due -= dt
    if self.ghost_due <= 0 then
      self.ghost_due = GHOST_EVERY
      ghost(self)
    end
  end

  -- The camera: a point it looks at (self.focus, in the world), moved
  -- like a platformer camera, then turned into the Camera2D's offset.
  -- Across: it leads the way the spark has faced for a moment (a quick
  -- turn and back does not swing the view), further when it runs.
  if self.facing ~= self.cam_face then
    self.cam_turn += dt
    if self.cam_turn >= CAM_TURN_DELAY then
      self.cam_face = self.facing
      self.cam_turn = 0
    end
  else
    self.cam_turn = 0
  end
  local p = self.position
  -- The look-ahead grows with speed (0.4 of it standing, all of it at a
  -- run), itself eased, so stopping or turning never jerks the view.
  local speed = math.clamp(math.abs(vx) / math.max(self.speed, 1), 0, 1)
  local lead_target = self.cam_face * self.look_ahead * (0.4 + 0.6 * speed)
  self.cam_lead, self.cam_lead_v = smooth_damp(self.cam_lead, lead_target, self.cam_lead_v, CAM_LEAD_TIME, dt)
  local fx, vfx = smooth_damp(self.focus.x, p.x + self.cam_lead, self.cam_v.x, CAM_TIME_X, dt)
  if fx < p.x - CAM_SLACK_X or fx > p.x + CAM_SLACK_X then
    fx = math.clamp(fx, p.x - CAM_SLACK_X, p.x + CAM_SLACK_X)
    vfx = vx
  end
  -- Up and down: it settles on the ground the spark stands on (or the
  -- wall it clings to), so a jump does not bob the view; it follows a
  -- spark that climbs out of a window above, or falls out of one below,
  -- and leads a long fall.
  if on_floor or self.wall ~= 0 then
    self.cam_floor = p.y
  elseif p.y < self.cam_floor - CAM_UP then
    self.cam_floor = p.y + CAM_UP
  elseif p.y > self.cam_floor + CAM_DOWN then
    self.cam_floor = p.y - CAM_DOWN
  end
  local below = math.clamp((self.velocity.y - 150) * 0.15, 0, 34)
  local ty = self.cam_floor - CAM_ABOVE + below
  local time_y = if self.velocity.y > 150 then CAM_TIME_FALL else CAM_TIME_Y
  local fy, vfy = smooth_damp(self.focus.y, ty, self.cam_v.y, time_y, dt)
  if fy < p.y - CAM_SLACK_Y or fy > p.y + CAM_SLACK_Y then
    fy = math.clamp(fy, p.y - CAM_SLACK_Y, p.y + CAM_SLACK_Y)
    vfy = self.velocity.y
  end
  self.cam_v = vec2(vfx, vfy)
  self.focus = vec2(fx, fy)
  self.cam = self.focus - p
  local off = self.cam
  if self.shake_t > 0 then
    self.shake_t -= dt
    local k = self.shake_k * math.max(0, self.shake_t) / 0.2
    off += vec2((math.random() * 2 - 1) * k, (math.random() * 2 - 1) * k)
  end
  -- Pixel-perfect view: the camera centres on the spark plus this
  -- offset, and the spark sits between pixels, so the offset carries the
  -- spark's fraction and the centre lands on a whole pixel. The world then
  -- never draws half a pixel off, and the HUD (placed by game.view_origin
  -- on the same whole pixel) stays still on screen.
  local centre = p + off
  off = vec2(math.floor(centre.x + 0.5), math.floor(centre.y + 0.5)) - p
  game.cam = off
  if self.view then
    self.view.offset = off
  end
end

function physics_process(self, dt)
  if game.ui_open then
    return -- frozen under a panel
  end
  if game.cheats.fly then
    fly(self, dt)
    return
  end
  local v = self.velocity
  local was_on_floor = self:is_on_floor()
  local u = game.unlocks
  -- The moves' upgrades (game.tier, 0..3).
  local t_jump, t_dash, t_wall = game.tier("double_jump"), game.tier("dash"), game.tier("wall_jump")
  local t_glide, t_draft = game.tier("glide"), game.tier("updraft")
  local air_jumps = if u.double_jump then (if t_jump >= 3 then 2 else 1) else 0
  local dashes = if u.dash then (if t_dash >= 3 then 2 else 1) else 0
  local blinks = if u.blink then (if game.tier("blink") >= 3 then 2 else 1) else 0

  if was_on_floor then
    self.coyote = COYOTE
    self.air_jumps = air_jumps
    self.dash_ready = dashes > 0
    self.dashes = dashes
    self.blink_ready = blinks > 0
    self.blinks = blinks
  else
    self.coyote -= dt
  end
  local pressed, released, dash = self.jump_pressed, self.jump_released, self.dash_pressed
  local blinking = self.blink_pressed
  self.jump_pressed = false
  self.jump_released = false
  self.dash_pressed = false
  self.blink_pressed = false
  if pressed then
    self.buffer = BUFFER
  else
    self.buffer -= dt
  end
  -- Touching a wall in the air (with wall-jump owned) gives back the
  -- air jump and the dash, like the floor.
  if u.wall_jump and self.wall ~= 0 then
    self.wall_time = WALL_GRACE
    self.air_jumps = air_jumps
    self.dash_ready = dashes > 0
    self.dashes = dashes
    self.blink_ready = blinks > 0
    self.blinks = blinks
  else
    self.wall_time -= dt
  end

  -- Blink: once per air time (or any time on the floor).
  if blinking and self.blink_ready then
    local dir = input.axis("left", "right")
    if dir ~= 0 then
      self.facing = dir
    end
    local from = self.position
    if blink(self) then
      self.blinks = (self.blinks or 1) - 1
      self.blink_ready = was_on_floor or self.blinks > 0
      self.dash_time = 0
      v = vec2(v.x, math.min(v.y, 0))
      local p = self.position
      self.position = from
      play(self, "blink_out")
      ghost(self)
      self.position = p
      play(self, "blink_in")
      squash(self, 0.7, 1.3)
      self.burst.emitting = true
      shake(self, 1.5, 0.1)
      sfx("sfx/blink.ogg", 0.5)
    else
      sfx("sfx/deny.ogg", 0.4)
    end
  end

  local dir = input.axis("left", "right")
  local top = self.speed * game.speed_mult()
  local vx, vy
  -- Turning around at speed on the floor (the sprite skids).
  self.turning = was_on_floor and dir ~= 0 and v.x * dir < -40
  if dash and self.dash_ready and self.dash_time <= 0 then
    self.dashes = (self.dashes or 1) - 1
    self.dash_ready = self.dashes > 0
    self.dash_time = DASH_TIME
    self.freeze = DASH_FREEZE
    self.ghost_due = 0
    if dir ~= 0 then
      self.facing = dir
    end
    squash(self, 1.4, 0.7)
    self.burst.emitting = true
    shake(self, 1.5, 0.1)
    sfx("sfx/dash.ogg", 0.45)
  end
  if self.freeze > 0 then
    -- The hit-stop: the spark holds in the air for two frames.
    self.freeze -= dt
    vx, vy = 0, 0
  elseif self.dash_time > 0 then
    -- A dash: straight and fast, no gravity, no steering.
    self.dash_time -= dt
    vx, vy = self.facing * DASH_SPEED * (1 + 0.12 * math.min(t_dash, 2)), 0
    if self.dash_time <= 0 then
      vx = self.facing * top * DASH_KEEP
    end
  else
    -- Gravity: heavier falling, lighter at the top of a held jump.
    local g = self.gravity
    if v.y > 0 then
      g *= self.fall_mult
    elseif math.abs(v.y) < self.apex_band and input.down("jump") then
      g *= self.apex_mult
    end
    vy = math.min(v.y + g * dt, MAX_FALL)
    if self.buffer > 0 and self.coyote > 0 then
      vy = -self.jump
      self.buffer = 0
      self.coyote = 0
      squash(self, 0.75, 1.3)
      puff(self)
      sfx("sfx/jump.ogg", 0.5)
    elseif pressed and self.wall_time > 0 and self.coyote <= 0 then
      -- Wall-jump: up and away from the wall.
      vy = -self.jump
      v = vec2(-self.last_wall * WALL_KICK * (if t_wall >= 2 then 1.15 else 1), v.y)
      self.facing = -self.last_wall
      self.wall_lock = WALL_LOCK
      self.wall_time = 0
      self.buffer = 0
      squash(self, 0.8, 1.25)
      play(self, "wall_kick")
      sfx("sfx/jump.ogg", 0.5, 1.15)
    elseif pressed and self.air_jumps > 0 and self.coyote <= 0 then
      vy = -self.air_jump * (1 + 0.06 * math.min(t_jump, 2))
      self.air_jumps -= 1
      self.buffer = 0
      squash(self, 0.8, 1.25)
      play(self, "double_jump")
      self.burst.emitting = true
      sfx("sfx/double_jump.ogg", 0.5)
    end
    if released and vy < 0 then
      vy *= self.jump_cut
    end
    -- Sliding down a wall: slower with its upgrades; at the third it
    -- clings while pushed into the wall.
    local slide = WALL_SLIDE * (if t_wall >= 1 then 0.65 else 1)
    if t_wall >= 3 and dir == self.wall then
      slide = 0
    end
    if u.wall_jump and self.wall ~= 0 and vy > slide then
      vy = slide
    end
    -- Glide: jump held in the air, falling. On an updraft (owned), rise.
    self.gliding = u.glide and not was_on_floor and input.down("jump") and (vy > 0 or self.lift > 0)
      and self.wall == 0
    if self.gliding then
      local fall = GLIDE_FALL * (if t_glide >= 3 then 0.6 elseif t_glide >= 1 then 0.8 else 1)
      if u.updraft and self.lift > 0 then
        local lift = self.lift * (if t_draft >= 3 then 1.3 elseif t_draft >= 1 then 1.15 else 1)
        vy = math.max(vy - lift * dt, -RISE * (if t_draft >= 2 then 1.2 else 1))
      elseif vy > fall then
        vy = fall
      end
      top *= GLIDE_SPEED + (if t_glide >= 2 then 0.12 else 0)
    end
    if self.wall_lock > 0 then
      self.wall_lock -= dt
      vx = v.x
    else
      -- Turning around on the floor bites harder than starting.
      local grip = if not was_on_floor then self.air_grip
        elseif dir ~= 0 and v.x * dir < 0 then self.turn_grip
        else self.grip
      vx = v.x + (dir * top - v.x) * math.min(1, dt * grip)
    end
  end

  -- Corner correction: rising into a ceiling's corner by a few pixels
  -- slides the spark past it instead of stopping the jump.
  if vy < 0 and self.corner > 0 then
    local up = self.position + vec2(0, vy * dt - 1)
    if blocked(self, up) then
      local pref = if vx < 0 then -1 else 1
      for d = 1, self.corner do
        local done = false
        for _, s in { pref, -pref } do
          if not blocked(self, up + vec2(s * d, 0)) and not blocked(self, self.position + vec2(s * d, 0)) then
            self.position += vec2(s * d, 0)
            done = true
            break
          end
        end
        if done then
          break
        end
      end
    end
  end
  -- Ledge pop: brushing a ledge's lip near the top of a jump lifts the
  -- spark onto it.
  if not was_on_floor and vy > -self.apex_band and vx ~= 0 and self.ledge > 0 then
    local side = if vx > 0 then 1 else -1
    local ahead = self.position + vec2(side * 2, 0)
    if blocked(self, ahead) then
      for d = 1, self.ledge do
        if not blocked(self, ahead - vec2(0, d)) and not blocked(self, self.position - vec2(0, d)) then
          self.position -= vec2(0, d)
          vy = math.min(vy, 0)
          break
        end
      end
    end
  end

  local impact = v.y
  self.velocity = vec2(vx, vy)
  self:move_and_slide()

  -- A wall: pushing sideways in the air and stopped (the slide zeroes the
  -- velocity into a wall).
  self.wall = 0
  if not self:is_on_floor() and math.abs(vx) > 1 and math.abs(self.velocity.x) < 0.01 then
    self.wall = if vx > 0 then 1 else -1
    self.last_wall = self.wall
    if self.dash_time > 0 then
      self.dash_time = 0
    end
  end

  local on_floor = self:is_on_floor()
  if on_floor then
    self.safe = self.position -- where god mode puts the spark back
  end
  if math.abs(vx) > 30 then
    game.flags.moved = true -- the tutorial's first step
  end
  animate(self, dt, was_on_floor, on_floor, dir, vx, impact)

  if game.running then
    game.run_time += dt
    record(self)
  end

  if self.position.y > self.fall_y then
    fell(self)
  end
end

-- Called by the start gate.
function start_run(self)
  game.running = true
  game.run_time = 0
  game.run_motes = 0
  self.rec = { step = STEP, x = {}, y = {}, clip = {}, flip = {} }
  self.rec_due = 0
  for _, mote in tree.group("motes") do
    mote:call("reset")
  end
  for _, n in tree.group("crumbles") do
    n:call("reset")
  end
end

-- Called by the finish gate.
function finish_run(self)
  if not game.running then
    return
  end
  game.running = false
  local c = game.course()
  local t = game.run_time
  local bonus = game.FINISH_BONUS * game.mote_value()
  game.earn(bonus)
  sound.play("sfx/finish.ogg", 0.6)
  local motes = game.run_motes
  local record = c.best == nil or t < c.best
  if record then
    c.best = t
  end
  -- The route is the run that earns the most per second (game.takes_route),
  -- so embers count as much as speed.
  self.rec.time = #self.rec.x * STEP
  self.rec.motes = motes
  if game.takes_route(c, motes, self.rec.time) then
    local first = c.route == nil
    c.route = self.rec
    c.retake = false
    if first then
      game.say("route saved: " .. motes .. " embers in " .. num.time(t) .. "s. buy an afterglow!", 5)
    else
      game.say("new route: " .. motes .. " embers in " .. num.time(t) .. "s", 4)
    end
  elseif record then
    game.say("best time " .. num.time(t) .. "s, but the route " .. game.route_text(c) .. " earns more", 4)
  else
    game.say(motes .. " embers in " .. num.time(t) .. "s: the route earns more  +" .. num.format(bonus), 3)
  end
  self.rec = nil
  home(self)
end

-- Fell in a pit or the soot: back to the start, the run lost.
function fell(self)
  if game.cheats.fly then
    return
  end
  if game.cheats.god and self.safe then
    -- Dev: back on the last floor, the run goes on.
    self.position = self.safe
    self.velocity = vec2(0, 0)
    self.dash_time = 0
    return
  end
  sound.play("sfx/fall.ogg", 0.5)
  game.running = false
  self.rec = nil
  self.position = self.spawn
  self.velocity = vec2(0, 0)
  self.dash_time = 0
  self.freeze = 0
  self.wall_lock = 0
  self.lift = 0
  self.cam = vec2(0, 0)
  snap_camera(self)
  shake(self, 2, 0.15)
  play(self, "respawn")
  for _, n in tree.group("crumbles") do
    n:call("reset")
  end
  if game.current ~= 0 then
    game.say("lost the run. try again!")
  end
end

-- Back to the hearth, at this course's door.
function home(self)
  game.running = false
  self.rec = nil
  game.return_door = game.current
  tree.change_scene("scenes/hearth.escene")
end
