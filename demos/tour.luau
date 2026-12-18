-- The Grand Tour: a small game, Firefly Night, made from nothing on the
-- editor's own UI. Starts on the start screen, ends with a saved game.
--
--   make demo DEMO=demos/tour.luau GAME=          (a window, from the start screen)
--   ember-editor demo demos/tour.luau --check     (headless, a test)
--
-- Help › "Demo: Make a Game from Nothing" plays it too. Given a game, it
-- starts with File › New Game instead.
--
-- Chapters: a new game, the window, nodes, the inspector, light and
-- water, a script, the input map, play, the Shell, export, settings.
-- How to write or change a demo: docs/guides/demos.md.

-- Helpers ---------------------------------------------------------------

-- Open Add Node (from the toolbar, or a row's menu when `menu` names
-- the row), search `query` and add the class `class`.
local function add_node(query, class, menu)
  if menu then
    demo.right_click({ text = menu, within = "left dock", exact = true, index = 1 })
    demo.click({ text = "Add Child Node", within = "left dock" })
  else
    demo.click({ tooltip = "Add a node" })
  end
  demo.wait_for({ text = "Search nodes by name or by what they do" })
  demo.type(query)
  -- The first row of the list (the description beside it has the name too).
  demo.double_click({ text = class, within = "dialog", exact = true, index = 1 })
  demo.wait_gone({ text = "Search nodes by name or by what they do" })
end

-- Select a node by its row in the Scene tree.
local function pick(name)
  demo.click({ text = name, within = "left dock", exact = true, index = 1 })
end

-- Name the selected node in the inspector.
local function rename(name)
  demo.click({ tooltip = "The node's name" })
  demo.key("cmd+a")
  demo.type(name)
  demo.key("enter")
end

-- Scroll the inspector until the row `row` shows.
local function reveal(row)
  for i = 1, 20 do
    if demo.find({ row = row, within = "right dock" }) then
      return
    end
    -- Down first, then back up.
    demo.scroll({ within = "right dock" }, if i <= 4 then 3 else -3)
  end
end

-- Type a value into an inspector row's field.
local function set(row, field, value)
  reveal(row)
  demo.click({ row = row, field = field })
  demo.key("cmd+a")
  demo.type(value)
  demo.key("enter")
end

-- Do `steps` twice as fast: steps the viewer has seen once already.
-- Captions keep their reading time.
local function quickly(steps)
  demo.speed(2)
  steps()
  demo.speed(1)
end

-- Pick a choice in a dropdown row.
local function choose(row, choice)
  reveal(row)
  demo.click({ row = row, field = 1 })
  demo.click({ text = choice, within = "list" })
end

-- 1. A new game -----------------------------------------------------------
print("chapter 1: A new game")

demo.say("Welcome to Ember. In a few minutes, we will make a small game.")
if demo.find({ text = "New Game…" }) then
  demo.say("Every game starts here, on the start screen.")
  demo.click("New Game")
else
  -- Started on a game (make demo opens one): File has New Game too.
  demo.say("File › New Game starts a new one, next to this one.")
  demo.click({ text = "File", within = "top bar" })
  demo.click("New Game")
end
demo.wait_for({ text = "Template" })
demo.say("A game needs a name. Its folder name follows.")
demo.click({ text = "My Game" })
demo.key("cmd+a")
demo.type("Firefly Night")
demo.say("Empty gives a scene and a camera: just what we need.")
demo.click("Empty")
demo.say("640 × 360 pixels, scaled up sharp: a pixel-art look.")
demo.click("640×360")
demo.click("Pixel")
demo.wait(1)
demo.say("Create makes its folder and opens it.")
demo.click("Create")
demo.wait_for({ text = "Inspector" })

-- 2. The window -----------------------------------------------------------
print("chapter 2: The window")

demo.wait(1)
demo.say("The editor: the Scene tree on the left, the inspector on the right.")
demo.hover({ text = "Main", within = "left dock", exact = true }, 0.5)
demo.hover({ text = "Inspector", within = "right dock", exact = true }, 0.5)
demo.say("The scene view in the middle; below it, four tool tabs.")
demo.hover({ within = "scene view" }, 0.5)
demo.hover({ text = "Console", within = "bottom strip" }, 0.5)
demo.say("A dock hides with a shortcut, and comes back with it.")
demo.key("cmd+b")
demo.wait(1)
demo.key("cmd+b")
demo.say("Drag a dock's edge to give it room.")
demo.drag({ within = "right dock", fx = 0, dx = -1 }, { dx = -50 })
demo.say("The zoom bar zooms the view. The last button fits the screen.")
demo.click({ tooltip = "Zoom in" })
demo.click({ tooltip = "Fit the game's screen" })

-- 3. Nodes ----------------------------------------------------------------
print("chapter 3: Nodes")

demo.say("A scene is a tree of nodes. Let's add the hero: a firefly.")
pick("Main")
add_node("body moved", "KinematicBody2D")
demo.say("A KinematicBody2D is a body moved by code. Give it a name.")
rename("Firefly")
demo.say("Drag a node in the scene view to move it…")
demo.drag({ node = "Firefly" }, { dx = 90, dy = 120 })
demo.say("…or type exact values in the inspector.")
set("Position", 1, "160")
set("Position", 2, "180")

demo.say("A firefly needs a glow.")
demo.say("A Shape2D draws a shape, with no picture needed.")
add_node("Shape2D", "Shape2D")
quickly(function()
  rename("Glow")
end)

-- 4. The inspector --------------------------------------------------------
print("chapter 4: The inspector")

demo.say("Choices are dropdowns: a circle,")
choose("Shape", "Circle")
set("Radius", 1, "6")
demo.say("added light, so it glows,")
choose("Blend", "Add")
demo.say("and a colour from the picker.")
demo.click({ row = "Color" })
demo.click({ tooltip = "Pick a colour" })
demo.click({ text = "#FFFFFF", within = "right dock", index = 2 })
demo.key("cmd+a")
demo.type("FFE066")
demo.key("enter")
demo.key("escape")
demo.wait(1)

demo.say("Now a pond. Open Add Node from a row's menu this time.")
add_node("rectangle", "Shape2D", "Main")
quickly(function()
  rename("Pond")
  set("Position", 1, "320")
  set("Position", 2, "330")
  set("Size", 1, "640")
  set("Size", 2, "60")
  set("Color", 1, "#3A6EA5")
end)

demo.say("And a meadow: one more rectangle, as big as the screen.")
add_node("rectangle", "Shape2D", "Main")
quickly(function()
  rename("Meadow")
  set("Position", 1, "320")
  set("Position", 2, "180")
  set("Size", 1, "640")
  set("Size", 2, "360")
  set("Color", 1, "#3F7A4C")
end)
demo.wait(1)
demo.say("It hides the rest: nodes draw in tree order.")
demo.say("Drag its row to the top, so it draws first.")
demo.drag(
  { text = "Meadow", within = "left dock", exact = true },
  { text = "Firefly", within = "left dock", exact = true, fy = 0, dy = -4 }
)
demo.wait(1.5)

-- 5. Light and water ------------------------------------------------------
print("chapter 5: Light and water")

demo.say("Shaders: the picker lists the built-in ones.")
pick("Pond")
reveal("Material")
demo.click({ tooltip = "Pick a file", within = "right dock" })
demo.say("Water makes the pond ripple.")
demo.click({ text = "water", within = "right dock", exact = true })
demo.wait(2.5)
demo.say("Its parameters show up in the inspector, ready to tune.")
set("Amplitude", 1, "2")
demo.wait(1.5)

demo.say("A Tween animates one property. Let's make the waves breathe.")
add_node("Tween", "Tween")
quickly(function()
  rename("Waves")
end)
demo.say("The list offers what it can move, shader parameters included.")
demo.click({ tooltip = "Choose what it moves" })
demo.scroll({ text = "Choose what it moves", within = "right dock", dy = 120 }, 6)
demo.click({ text = "material_params/amplitude", within = "right dock" })
quickly(function()
  set("From", 1, "0.5")
  set("To", 1, "3")
  set("Duration", 1, "2")
  choose("Repeat", "PingPong")
end)
demo.say("Process mode Always: the waves keep moving when the game pauses.")
choose("Process mode", "Always")
demo.wait(1.5)

demo.say("Now night falls.")
demo.say("A Darkness2D darkens everything drawn under it.")
add_node("dark", "Darkness2D", "Main")
quickly(function()
  rename("Night")
end)
demo.wait(2)
demo.say("And a Light2D lets the firefly light its way.")
add_node("lamp", "Light2D", "Firefly")
demo.wait(2)
demo.say("A wider, warmer light.")
quickly(function()
  set("Radius", 1, "110")
  set("Color", 1, "#FFD98A")
end)
demo.wait(1.5)
demo.say("Sparks, from a Particles2D.")
add_node("sparks", "Particles2D", "Firefly")
quickly(function()
  set("Speed max", 1, "30")
end)
demo.wait(1.5)

demo.say("Last, a title.")
add_node("text in the world", "Label2D", "Main")
quickly(function()
  rename("Title")
  set("Text", 1, "Firefly Night")
  set("Position", 1, "230")
  set("Position", 2, "40")
  set("Font size", 1, "32")
end)
demo.say("It is in the dark. A z above the darkness keeps it bright.")
set("Z", 1, "60")
demo.wait(2)
demo.say("Save the scene with ⌘S.")
demo.key("cmd+s")

-- 6. A script -------------------------------------------------------------
print("chapter 6: A script")

demo.say("The firefly needs to fly. Attach a new Luau script to it.")
pick("Firefly")
demo.click("Attach a script")
demo.click("+ New script")
demo.click({ tooltip = "Open the script" })
demo.wait_for({ text = "Reload" })
demo.say("The script view. A few lines move the body with four actions.")
demo.click({ text = "end", index = 2 })
demo.key("end")
demo.type("\n\nexport = { speed = 120 }\n\nfunction physics_process(self, dt)\n"
  .. "local move = input.vector(\"left\", \"right\", \"up\", \"down\")\n"
  .. "self.velocity = move * self.speed\n"
  .. "self:move_and_slide()\n\bend")
demo.wait(1.5)
demo.say("Save with ⌘S, and back to the scene.")
demo.key("cmd+s")
demo.click({ tab = "Scene", within = "scene view" })

-- 7. The input map --------------------------------------------------------
print("chapter 7: The input map")

demo.say("Those four actions live in Project Settings, under Input map.")
demo.click({ text = "File", within = "top bar" })
demo.click("Project Settings")
demo.wait_for({ text = "The game, its window and its canvas" })
demo.say("The General page holds the game's name, version and window.")
demo.click({ tab = "Input map" })
demo.say("Name an action, add it, then press its key.")
for i, action in { "left", "right", "up", "down" } do
  -- The first at the viewer's pace, the other three quicker.
  demo.speed(if i == 1 then 1 else 2)
  demo.click("New action, like dash")
  demo.type(action)
  demo.click("Add action")
  demo.key(action)
end
demo.speed(1)
demo.click("Save")
demo.wait_gone({ text = "Keys and buttons" })

-- 8. Play -----------------------------------------------------------------
print("chapter 8: Play")

demo.say("Play runs the game right here, in the editor.")
demo.click({ tooltip = "Play the game from its main scene" })
demo.wait_for({ text = "Stop" })
demo.wait(2.5)
demo.say("The arrow keys fly the firefly.")
demo.key("right", 1.2)
demo.key("down", 0.5)
demo.key("left", 0.6)
demo.key("up", 0.8)

demo.say("The Console runs Luau inside the running game.")
demo.click({ tab = "Console" })
demo.say("Where is the firefly now?")
demo.click({ text = "Type Luau, Enter runs it" })
demo.type("tree.find(\"Firefly\").position\n")
demo.wait(2)
demo.say("speed() slows the whole game down.")
demo.type("speed(0.5)\n")
demo.click({ within = "scene view" })
demo.key("left", 1)
demo.click({ text = "Type Luau, Enter runs it" })
demo.type("speed(1)\n")

demo.say("The Scene tree can show the running game.")
demo.click({ text = "● Running" })
demo.say("Pick a node to see it live.")
pick("Firefly")
demo.say("Change a value while it plays: twice as fast.")
set("Speed", 1, "240")
demo.click({ within = "scene view" })
demo.key("right", 0.8)
demo.say("Keep puts the live value back into the scene.")
demo.click({ text = "Keep", within = "right dock", exact = true })
demo.wait(2.5)

demo.say("The Profiler shows where each frame's time goes.")
demo.click({ tab = "Profiler" })
demo.wait(1)
demo.hover({ tooltip = "The frame's time" }, 1.5)
demo.say("And names the slowest scripts: ours costs almost nothing.")
demo.hover({ text = "scripts/firefly", within = "bottom dock" }, 1.5)
demo.say("Stop goes back to the scene as it was, with the kept value.")
demo.click({ tooltip = "Stop the game" })
demo.wait_for({ text = "Play", within = "top bar" })
demo.wait(1)

-- 9. The Shell ------------------------------------------------------------
print("chapter 9: The Shell")

demo.say("The Shell is a terminal in the game's folder.")
demo.click({ tab = "Shell" })
demo.click({ within = "bottom dock" })
demo.shell("ls")
demo.wait(1)
demo.say("The actions we made are in a plain text file.")
demo.shell("cat actions.ron")
demo.wait(2)

-- 10. Export --------------------------------------------------------------
print("chapter 10: Export")

demo.say("File › Export makes a folder players can run.")
demo.click({ text = "File", within = "top bar" })
demo.say("A desktop app, or a web page for itch.io.")
demo.hover("Export for Desktop", 1.5)
demo.hover("Export for Web", 2)
demo.key("escape")

-- 11. Editor settings -----------------------------------------------------
print("chapter 11: Editor settings")

demo.say("Editor Settings are yours alone, for every game.")
demo.click({ text = "Edit", within = "top bar" })
demo.click("Settings…")
demo.click({ text = "Appearance", within = "dialog" })
demo.say("Try Ember Light…")
demo.click("Ember Light")
demo.wait(1.5)
demo.say("…and another accent.")
demo.click({ tooltip = "#4FB6A0" })
demo.wait(1.5)
demo.say("Put back the defaults sets the page as it came.")
demo.click({ text = "Reset", within = "dialog" })
demo.wait(1.5)
demo.say("The Layout page puts the docks back where they started.")
demo.click({ text = "Layout", within = "dialog" })
demo.click({ text = "Reset", within = "dialog" })
demo.wait(1)
demo.click("Done")

-- 12. Save ----------------------------------------------------------------
print("chapter 12: Save")

demo.say("Save, and the game is ready to grow.")
demo.key("cmd+s")
demo.say("That's Firefly Night: a scene, a script, light, water and a title.")
demo.say("All made here, in the editor.")
demo.wait(1)
demo.say()
