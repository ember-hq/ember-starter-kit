-- The spark's story: the intro, a card the first time each course
-- opens, one for the first afterglow, one per act, and the ending. All
-- the words are here, so the story reads in one place.
--
-- `story.tell(id)` queues the card `id` once per game (game.story_seen);
-- the overlay shows queued cards when no other panel is open.
local game = require("scripts/game")

local story = {}

story.INTRO = {
  "the forge at the foot of the mountain burned for a thousand years.",
  "then the mountain wind came down and blew it out.",
  "in the cold ashes, one spark was left.",
  "you.",
  "the wind scattered the forge's embers up the mountain.",
  "climb. gather them. bring them home, and the forge may burn again.",
}

story.CARDS = {
  course1 = { title = "1  ASH STEPS", lines = { "the lowest slopes.", "the wind left embers in every crack." } },
  course2 = { title = "2  BELLOWS", lines = { "old iron decks still move here,", "breathing like the forge once did." } },
  course3 = { title = "3  CHIMNEY", lines = { "the forge's smoke once rose up this shaft.", "now you must." } },
  course4 = { title = "4  SLAG RUN", lines = { "cooled slag, brittle as old bread.", "don't stop moving." } },
  course5 = { title = "5  FLUE", lines = { "narrow walls.", "the last warm air still clings to them." } },
  course6 = { title = "6  CINDER SKY", lines = { "above the smoke the mountain breaks", "into islands of ash." } },
  course7 = { title = "7  UPDRAFT", lines = { "the mountain still breathes.", "ride its breath." } },
  course8 = { title = "8  CROWN", lines = { "the summit.", "where the wind was born." } },
  course9 = { title = "9  GLASS MINE", lines = { "under the mountain, the old miners' lifts", "still answer a spark's weight." } },
  course10 = { title = "10  FURNACE HEART", lines = { "the mountain's own fire.", "it keeps its own time. learn it." } },
  course11 = { title = "11  DEEP SEAM", lines = { "below the mine, a seam of old soot.", "it remembers every spark that fell." } },
  first_glow = {
    title = "AN AFTERGLOW",
    lines = { "a glow of you stays behind,", "running your path again and again.", "", "you are not alone anymore." },
  },
  act2 = { title = "ACT II", lines = { "the forge stirs.", "it remembers what heat was." } },
  act3 = { title = "ACT III", lines = { "the forge roars.", "far above, the wind is listening." } },
}

story.ENDING = {
  "the forge is lit.",
  "every glow you left on the mountain came home.",
  "the wind will come down again. it always does.",
  "but now the mountain remembers how to burn.",
}

story.queue = {}

-- Queues card `id` unless it was already told this game.
function story.tell(id: string)
  if game.story_seen[id] or story.CARDS[id] == nil then
    return
  end
  game.story_seen[id] = true
  table.insert(story.queue, id)
end

-- The next queued card, or nil.
function story.next(): any
  local id = table.remove(story.queue, 1)
  return if id then story.CARDS[id] else nil
end

return story
