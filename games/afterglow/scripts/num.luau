-- Big numbers for people: 999, 1.2K, 34.5M, 1.20e18.
local num = {}

local SUFFIXES = { "K", "M", "B", "T", "Qa", "Qi" }

function num.format(n: number): string
  if n < 1000 then
    return tostring(math.floor(n))
  end
  local tier = math.floor(math.log10(n) / 3)
  if tier > #SUFFIXES then
    return string.format("%.2fe%d", n / 10 ^ math.floor(math.log10(n)), math.floor(math.log10(n)))
  end
  local scaled = n / 10 ^ (tier * 3)
  if scaled < 100 then
    return string.format("%.1f%s", math.floor(scaled * 10) / 10, SUFFIXES[tier])
  end
  return string.format("%d%s", math.floor(scaled), SUFFIXES[tier])
end

-- Seconds as 12.34.
function num.time(t: number): string
  return string.format("%.2f", t)
end

-- A long time in words: "23 min", "1 h 05 min".
function num.duration(t: number): string
  local minutes = math.max(1, math.floor(t / 60))
  if minutes < 60 then
    return minutes .. " min"
  end
  return string.format("%d h %02d min", minutes // 60, minutes % 60)
end

return num
