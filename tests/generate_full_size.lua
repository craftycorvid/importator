-- SPDX-License-Identifier: GPL-3.0-or-later
-- Prints a data file as large as real ones are expected to get, with made-up
-- prices, to see how the game copes with it:
--   luajit tests/generate_full_size.lua [EU|US] > addon/dev/Importator_Data/Data.lua
--   git restore addon/dev/Importator_Data/Data.lua    (afterwards)

local M = {}

local PLAIN, SUFFIXED_ITEMS, DAYS = 7600, 642, 21
local FIRST_SUFFIX, LAST_SUFFIX = 12722, 12761
local HOUSES = {
  { 110, "PvP", "Alliance" }, { 113, "PvP", "Horde" }, { 116, "PvP", "Blackwater" },
  { 111, "Normal", "Alliance" }, { 114, "Normal", "Horde" }, { 117, "Normal", "Blackwater" },
}

function M.write(out, region, now)
  math.randomseed(1)
  local today = math.floor((now - 1577836800) / 86400)
  local function price() return math.floor(math.exp(math.random() * 13)) + 1 end
  local function history(from)
    local days = {}
    for i = 1, DAYS do
      local low = math.floor(from * (0.8 + math.random() * 0.4)) + 1
      days[i] = ("%d,%d,%d"):format(low, math.floor(low * (1 + math.random() * 0.3)), math.random(400))
    end
    return table.concat(days, ";")
  end

  out(("IMPORTATOR_DATA = { format = 1, region = %q, written = %d, houses = {\n"):format(region, now))
  for _, house in ipairs(HOUSES) do
    out(("{ id = %d, ruleset = %q, faction = %q, snapshot = %d, items = function() return {\n")
      :format(house[1], house[2], house[3], now - 3600))
    for id = 1, PLAIN do
      local p = price()
      out(("[%d]={%d,%d,%q},\n"):format(id, p, today, history(p)))
    end
    out(("[17010]={%d,%d},\n"):format(price(), today))
    for id = 9800, 9800 + SUFFIXED_ITEMS - 1 do
      for bonusID = FIRST_SUFFIX, LAST_SUFFIX do
        out(("[\"%d:%d\"]={%d,%d},\n"):format(id, bonusID, price(), today - math.random(0, 20)))
      end
    end
    out("} end },\n")
  end
  out("} }\n")
end

if arg and arg[0] and arg[0]:match("generate_full_size%.lua$") then
  local region = arg[1] or "EU"
  if region ~= "EU" and region ~= "US" then
    io.stderr:write("Usage: luajit tests/generate_full_size.lua [EU|US]\n")
    os.exit(2)
  end
  M.write(function(text) io.write(text) end, region, os.time())
end

return M
