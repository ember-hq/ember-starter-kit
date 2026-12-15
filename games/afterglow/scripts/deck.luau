-- A deck sliding back and forth (scenes/parts/deck.escene): the root is
-- the path, its `points` there and back (A, B, A: a closed path needs
-- three points, so two would jump from B to A). `speed` and `deck_width`
-- go to the deck (scripts/platform.luau on Lift). Not `width`: a Path2D
-- has a property of that name (its line's, 2 px), and a node's own
-- property hides a script's export.
export = { speed = 40, deck_width = 36 }

function ready(self)
  local lift = self:get_node("Lift")
  lift.speed = self.speed
  lift.width = self.deck_width
  local w = self.deck_width
  self:get_node("Lift/Deck/Shape").size = vec2(w, 8)
  self:get_node("Lift/Deck/Stone").size = vec2(w, 8)
  self:get_node("Lift/Deck/Seam").size = vec2(w, 2)
  self:get_node("Lift/Rider/Zone").size = vec2(w + 12, 12)
end
