-- SPDX-License-Identifier: GPL-3.0-or-later
-- Compares the server's published prices with the last scan in Auctionator's saved file:
--   luajit tests/compare_published.lua <data folder>/public/v1 <WTF folder>/.../SavedVariables/Auctionator.lua
-- It only reads. Scan first, log out so the game saves, and run the server shortly after.

local M = {}

-- The day of a current file, and its plain items seen on that day: { [item] = price }.
function M.prices(json)
  local day = tonumber(json:match('"day":(%d+),"items"'))
  local prices = {}
  for item, price, seen in json:gmatch('"(%d+)":%[(%d+),(%d+)') do
    if tonumber(seen) == day then prices[item] = tonumber(price) end
  end
  return day, prices
end

-- The newest day in Auctionator's rows, and the plain items seen on it: { [item] = price }.
function M.scanned(rows)
  local newest, seen = 0, {}
  for key, row in pairs(rows) do
    if type(row) == "table" and key:match("^%d+$") then
      local last = 0
      for day in pairs(row.h or {}) do last = math.max(last, tonumber(day)) end
      seen[key] = last
      newest = math.max(newest, last)
    end
  end
  local prices = {}
  for key, last in pairs(seen) do
    if last == newest then prices[key] = rows[key].m end
  end
  return newest, prices
end

-- How many items are equal, and how many are in both.
function M.match(a, b)
  local same, both = 0, 0
  for item, price in pairs(a) do
    if b[item] then
      both = both + 1
      if b[item] == price then same = same + 1 end
    end
  end
  return same, both
end

local function readFile(path)
  local file, problem = io.open(path, "rb")
  if not file then error(problem, 0) end
  local text = file:read("*a")
  file:close()
  return text
end

if arg and arg[0] and arg[0]:match("compare_published%.lua$") then
  if #arg ~= 2 then
    io.stderr:write("Usage: luajit tests/compare_published.lua <published folder> <Auctionator.lua>\n")
    os.exit(2)
  end
  package.path = (arg[0]:match("^(.*)/[^/]*$") or ".") .. "/?.lua;" .. package.path
  local saved = require("compare_saved").read(arg[2])
  local manifest = readFile(arg[1] .. "/manifest.json")
  for realm, rows in pairs(saved) do
    if type(rows) == "table" then
      local day, scanned = M.scanned(rows)
      local results = {}
      for region, id, ruleset, faction, current in
        manifest:gmatch('"region":"(%a+)","id":(%d+),"ruleset":"([%a-]+)","faction":"(%a+)","snapshot":%d+,"current":"([^"]+)"')
      do
        local fileDay, prices = M.prices(readFile(arg[1] .. "/" .. current))
        local same, both = M.match(scanned, prices)
        if both > 0 then
          local name = ("%s %s %s %s"):format(region, id, ruleset, faction)
          results[#results + 1] = { share = same / both, text = ("%-26s day %d: %5.1f%% of %d items are equal"):format(name, fileDay, 100 * same / both, both) }
        end
      end
      table.sort(results, function(a, b) return a.share > b.share end)
      print(("Scanned as %s on day %d:"):format(realm, day))
      for _, result in ipairs(results) do print("  " .. result.text) end
    end
  end
end

return M
