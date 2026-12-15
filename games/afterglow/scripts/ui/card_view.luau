-- A story card: a title and a few lines over the paused game, letter
-- by letter. Space or Enter goes on (the first press shows the rest).
local view = {}

local LINES = 6
local CPS = 45 -- letters a second

function view.new(root: any): any
  local c = root:get_node("Card")
  local v = { c = c, rows = {}, card = nil, t = 0 }
  for i = 1, LINES do
    v.rows[i] = c:get_node("Line" .. i)
  end
  v.title = c:get_node("Title")
  v.prompt = c:get_node("Prompt")
  c.visible = false
  return v
end

local function total(card: any): number
  local n = 0
  for _, l in card.lines do
    n += #l
  end
  return n
end

local function draw(v)
  local left = math.floor(v.t * CPS)
  for i = 1, LINES do
    local l = v.card.lines[i] or ""
    v.rows[i].text = string.sub(l, 1, math.max(0, left))
    left -= #l
  end
  v.prompt.text = if v.t * CPS >= total(v.card) then "SPACE" else ""
end

function view.open(v, card: any)
  v.card = card
  v.t = 0
  v.title.text = card.title
  v.c.visible = true
  draw(v)
end

function view.close(v)
  v.c.visible = false
end

function view.update(v, dt): string?
  v.t += dt
  if input.pressed("ok") or input.pressed("back") then
    if v.t * CPS < total(v.card) then
      v.t = 1000 -- show it all
    elseif v.t > 0.3 then
      return "close"
    end
  end
  draw(v)
  return nil
end

return view
