-- Sound and music switches, shared by every script. Every sound in the
-- game goes through `sound.play`, so one switch silences them all.
--
-- Music: a MusicPlayer cannot be stopped from Luau, but freeing it stops
-- its sound. So music off frees the scene's `Music` node, and music on
-- spawns `scenes/music/<track>.escene` (one per loop) under the scene.
local sound = {
  sfx = true,
  music = true,
}

-- The loops, by the stream each scene's Music node plays.
local TRACKS = {
  ["sfx/hearth.ogg"] = "hearth",
  ["sfx/act2.ogg"] = "act2",
  ["sfx/act3.ogg"] = "act3",
  ["sfx/ending.ogg"] = "ending",
}

function sound.play(path: string, volume: number?, pitch: number?)
  if sound.sfx then
    audio.play(path, volume or 1, pitch or 1)
  end
end

-- The scene's music node (a Music node from the scene, or one spawned
-- here), and the track it plays.
local current = { node = nil, stream = nil }

-- Called by each scene root in `ready`: remembers the scene's music, and
-- silences it if music is off.
function sound.scene_ready(root: any)
  local m = tree.find("Music")
  current.node = m
  current.stream = if m then m.stream else nil
  current.root = root
  if m and not sound.music then
    m:free()
    current.node = nil
  end
end

function sound.set_music(on: boolean)
  sound.music = on
  if not on then
    if current.node and current.node:is_valid() then
      current.node:free()
    end
    current.node = nil
  elseif current.stream and (current.node == nil or not current.node:is_valid()) then
    local track = TRACKS[current.stream]
    if track and current.root then
      current.node = tree.spawn("scenes/music/" .. track .. ".escene", current.root)
    end
  end
end

function sound.set_sfx(on: boolean)
  sound.sfx = on
end

sound.TRACKS = TRACKS

return sound
