-- A course's door in the hearth: its name, and under it its income or
-- that it is locked. The door the spark stands by shows a card with the
-- rest (route, afterglows, what opens it): one at a time, so the texts
-- of two doors never meet. Use opens it, and the spark comes back here
-- after a run.
local game = require("scripts/game")
local num = require("scripts/num")
local sound = require("scripts/sound")

export = { course = 1 }

local OPEN = { r = 1, g = 0.78, b = 0.35, a = 1 }
local SHUT = { r = 0.5, g = 0.42, b = 0.4, a = 1 }
-- The side courses under the mountain, in the afterglows' teal: they
-- open on their own terms, not after the door on their left.
local SIDE = { r = 0.45, g = 0.85, b = 0.78, a = 1 }
local NEAR = 26 -- px from the door's middle

function ready(self)
  self.inside = false
  self.spark = tree.find("Spark")
  self.name = self:get_node("Name")
  self.tag = self:get_node("Tag")
  self.card = self:get_node("Card")
  self.info = self:get_node("Card/Info")
  self.pay = self:get_node("Card/Pay")
  self.keys = self:get_node("Card/Keys")
  self.glow = self:get_node("Glow")
  self.look = self:get_node("Look")
  self.emblem = self:get_node("Emblem")
  self.emblem.region_position = vec2((self.course - 1) * 8, 0)
  self:connect(self, "body_entered", "on_enter")
  self:connect(self, "body_exited", "on_exit")
  if game.return_door == self.course then
    game.return_door = nil
    self.spark.position = self.position + vec2(0, 7)
  end
end

function on_enter(self, body)
  if body == self.spark then
    self.inside = true
  end
end

function on_exit(self, body)
  if body == self.spark then
    self.inside = false
  end
end

function process(self, dt)
  local info = game.COURSES[self.course]
  local c = game.courses[self.course]
  local open, why = game.open(self.course)
  self.name.text = self.course .. " " .. info.name
  self.name.color = if not open then SHUT elseif info.side then SIDE else OPEN
  self.glow.visible = open
  local clip = if open then "open" else "shut"
  if self.look.clip ~= clip then
    self.look.clip = clip
    self.look.playing = true
  end
  local rate = game.course_rate(self.course)
  local pay = "+" .. num.format(rate) .. "/s"
  self.tag.text = if not open then "locked" elseif rate > 0 then pay elseif c.route then "no afterglow" else "new"

  -- The card of the door the spark is at.
  if not open then
    self.info.text = why :: string
    self.pay.text = if info.side then "to open this side course" else "to open this door"
  elseif c.route == nil then
    self.info.text = "no route yet"
    self.pay.text = if info.side then "a side course" else "finish a run to make one"
  else
    self.info.text = c.route.motes .. " embers in " .. num.time(c.route.time) .. "s"
    self.pay.text = if c.glows > 0
      then c.glows .. (if c.glows == 1 then " afterglow  " else " afterglows  ") .. pay
      elseif info.side then "side course, no afterglow yet"
      else "no afterglow runs it yet"
  end
  self.keys.text = if open and self.inside then "[up] enter" else ""
  -- A shut door has no third line: its two sit in the middle of the card.
  local top = if open then -13 else -8
  self.info.position = vec2(0, top)
  self.pay.position = vec2(0, top + 10)
  self.card.visible = not game.ui_open and not game.cheats.hide_hud
    and math.abs(self.spark.position.x - self.position.x) < NEAR

  if self.inside and not game.ui_open and input.pressed("use") then
    if open then
      sound.play("sfx/buy.ogg", 0.4, 0.8)
      tree.change_scene("scenes/course" .. self.course .. ".escene")
    else
      sound.play("sfx/deny.ogg", 0.5)
      game.say(why :: string, 1.5)
    end
  end
end
