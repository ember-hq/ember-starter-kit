-- First Scene: a short tour of the Ember editor, played on its own UI.
--
--   make demo DEMO=demos/first-scene.luau          (a window)
--   ember-editor demo demos/first-scene.luau crates/ember-player/demo --check
--
-- Written for the player's demo game (crates/ember-player/demo), which
-- the demo plays on a copy of. How to write one: docs/guides/demos.md.
--
-- Each caption comes before the steps it explains and stays until it has
-- been read; the player waits a moment after each step on its own.

demo.say("Welcome to Ember. Let's add a hero to this scene.")
demo.wait(1)

-- The game's files, and the scene this game opens on.
demo.say("The Project tab holds every file of the game.")
demo.click({ tab = "Project" })
demo.say("A double click opens a scene.")
demo.double_click({ text = "main.escene", within = "left dock" })
demo.wait(1)
demo.click({ tab = "Scene", within = "left dock" })

-- A new node, from the Add Node dialog.
demo.say("Pick where the new node goes, then open Add Node.")
demo.click({ text = "Demo", within = "left dock" })
demo.click({ tooltip = "Add a node" })
demo.wait_for({ text = "Search nodes by name or by what they do" })
demo.say("Search by name, or by what a node does.")
demo.type("Sprite")
demo.wait(1)
demo.double_click({ text = "Sprite", within = "dialog" })
demo.wait_gone({ text = "Search nodes by name or by what they do" })
demo.wait(1)

-- The inspector: a name, a position typed, then dragged.
demo.say("The inspector edits the selected node. First, a name.")
demo.click({ tooltip = "The node's name" })
demo.key("cmd+a")
demo.type("Hero")
demo.key("enter")

demo.say("Type a value: down to the ground.")
demo.click({ row = "Position", field = 2 })
demo.key("cmd+a")
demo.type("148")
demo.key("enter")
demo.say("Or drag the X tag to scrub it.")
demo.say("⌘ takes big steps, Shift fine ones.")
demo.drag({ row = "Position", field = 1, fx = 0.1 }, { dx = 75 }, "cmd")
demo.wait(1)

-- A list of choices: the dropdown every enum property has.
demo.say("Choices are dropdowns. Pixel art reads best with Nearest.")
demo.click({ row = "Filter", field = 1 })
demo.click({ text = "Nearest", within = "list" })
demo.wait(1)

-- The console runs Luau on the open scene.
demo.say("The Console runs Luau on the scene.")
demo.click({ tab = "Console" })
demo.say("Every line it runs is one undo step.")
demo.click({ text = "Type Luau, Enter runs it" })
demo.type("help()")
demo.key("enter")
demo.wait(2.5)
demo.say("Our hero needs a picture: one line gives it the flame.")
demo.type('editor.set("Hero", "texture", "art/flame.png")')
demo.key("enter")
demo.wait(2.5)

-- Save.
demo.say("Save with ⌘S.")
demo.key("cmd+s")
demo.wait_gone({ text = "main.escene ●" })
demo.say("That's a scene, edited by hand and by script.")
demo.wait(1)
demo.say()
