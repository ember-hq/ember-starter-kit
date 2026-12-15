-- The coin: counts each pickup, then hops to its next spot.
signals = { "collected" }

local SPOTS = { 60, 260, 150, 100, 210 }

function ready(self)
  self.count = 0
  self:connect(self, "body_entered", "on_body_entered")
end

function on_body_entered(self, body)
  self.count += 1
  self.position = vec2(SPOTS[(self.count - 1) % #SPOTS + 1], self.position.y)
  tree.find("Caption").text = "coins: " .. self.count
  self:emit("collected", self.count)
end
