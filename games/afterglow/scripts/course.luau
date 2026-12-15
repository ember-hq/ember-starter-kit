-- The root of every scene: says which scene is playing (0 the hearth, 1…
-- a course) and runs the economy's clock, so courses off screen earn.
local game = require("scripts/game")
local dev = require("scripts/dev")
local sound = require("scripts/sound")
local story = require("scripts/story")
local save = require("scripts/save")

export = { id = 0, width = 320, height = 180 }

function ready(self)
  save.load_once()
  game.current = self.id
  game.running = false
  game.ui_open, game.ui_owner = false, nil
  sound.scene_ready(self)
  -- The overlay (upgrade tree, menu, help, story cards, tutorial) and
  -- the dev panel (F1), under the HUD so they follow the camera.
  local hud = tree.find("Hud")
  if hud then
    tree.spawn("scenes/overlay.escene", hud)
    if dev.ENABLED then
      tree.spawn("scenes/dev_panel.escene", hud)
    end
  end
  if self.id ~= 0 then
    game.flash_time = 0
    story.tell("course" .. self.id)
  end
  -- A scene opening is a checkpoint: a finished run, a bought move, a
  -- door taken.
  save.write()
end

function process(self, dt)
  game.tick(dt)
  save.tick(dt)
  -- A hook for the headless tests: no key or button is bound to
  -- "test_grant", so only a test can press it. It owns every move and
  -- adds 10M embers, to test the late courses without playing to them.
  if input.pressed("test_grant") then
    dev.test_grant()
  end
end
