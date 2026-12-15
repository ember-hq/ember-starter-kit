-- The HUD: world-space labels kept on screen by following the camera's
-- view. (The overlay shows the other way: UI nodes on a CanvasLayer.)
local game = require("scripts/game")
local num = require("scripts/num")

export = { width = 320, height = 180 }

function ready(self)
  self.spark = tree.find("Spark")
  self.embers = self:get_node("Embers")
  self.rate = self:get_node("Rate")
  self.clock = self:get_node("Clock")
  self.best = self:get_node("Best")
  self.hint = self:get_node("Hint")
  self:connect(tree.find("Tick"), "timeout", "on_tick")
end

-- Once a second: income per second, smoothed.
function on_tick(self)
  game.rate = game.rate * 0.6 + game.earned * 0.4
  game.earned = 0
end

function process(self, dt)
  -- The camera's centre, as Camera2D computes it with its limits.
  -- The camera follows the spark, moved by its look-ahead and shake.
  self.position = game.view_origin(self.spark.position, self.width, self.height)

  local shown = not game.cheats.hide_hud
  for _, l in { self.embers, self.rate, self.clock, self.best, self.hint } do
    l.visible = shown
  end
  self.embers.text = "EMBERS " .. num.format(game.embers)
  local glows = 0
  for _, c in game.courses do
    glows += c.glows
  end
  if glows > 0 then
    self.rate.text = "+" .. num.format(game.rate) .. "/s  " .. glows .. " afterglow" .. (if glows == 1 then "" else "s")
  else
    self.rate.text = ""
  end
  local c = game.course()
  self.clock.text = if game.running then num.time(game.run_time) else ""
  self.best.text = if c and c.route then "ROUTE " .. game.route_text(c) else ""

  if game.flash_time > 0 then
    game.flash_time -= dt
    self.hint.text = game.flash
  else
    self.hint.text = ""
  end
end
