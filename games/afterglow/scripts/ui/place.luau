-- Placing overlay nodes by their centre, as the views think of them.
-- The overlay is UI (controls placed by `offset`, their top-left, and
-- sized by `min_size`); the title screen's menu is still 2D
-- nodes (`position` at the centre, `size`). Both work here.
local place = {}

local function is_control(node: any): boolean
  return node.min_size ~= nil
end

-- A box centred on `centre`, `size` big.
function place.box(node: any, centre: vector, size: vector)
  if is_control(node) then
    node.offset = centre - size / 2
    node.min_size = size
  else
    node.position = centre
    node.size = size
  end
end

-- Move a box (its size kept) so its centre is `centre`.
function place.centre(node: any, centre: vector)
  if is_control(node) then
    node.offset = centre - node.min_size / 2
  else
    node.position = centre
  end
end

-- A group's (or a label's) anchor point.
function place.point(node: any, at: vector)
  if is_control(node) then
    node.offset = at
  else
    node.position = at
  end
end

-- Where `place.point` put it.
function place.at(node: any): vector
  return if is_control(node) then node.offset else node.position
end

-- A filled box's colour (a Panel's background, a Shape2D's colour).
function place.fill(node: any, color: any)
  if is_control(node) then
    node.background = color
  else
    node.color = color
  end
end

return place
