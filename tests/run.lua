-- SPDX-License-Identifier: GPL-3.0-or-later
-- Runs every test against the installed copy of Auctionator:
--   luajit tests/run.lua "<WoW folder>/_forever_/Interface/AddOns/Auctionator"

local here = arg[0]:match("^(.*)/[^/]*$") or "."
package.path = here .. "/?.lua;" .. package.path

local function quit(message)
  io.stderr:write(message, "\n")
  os.exit(2)
end

if not setfenv then quit("These tests need LuaJIT (or Lua 5.1), like the game.") end
local auctionator = arg[1]
if not auctionator then
  quit('Usage: luajit tests/run.lua "<WoW folder>/_forever_/Interface/AddOns/Auctionator"')
end
auctionator = auctionator:gsub("/+$", "")

local Client = require("client")
local ok, missing = Client.checkAuctionator(auctionator)
if not ok then quit("Not a usable Auctionator folder: " .. auctionator .. "\nMissing file: " .. missing) end

local passed, failed, skipped = 0, 0, 0
local SKIP = {}

local T = {
  Client = Client,
  auctionator = auctionator,
  addons = auctionator:match("^(.*)/[^/]+$") or "..",
  repo = here .. "/..",
}

local function show(value, depth)
  if type(value) == "string" then return ("%q"):format(value) end
  if type(value) ~= "table" then return tostring(value) end
  if (depth or 0) > 4 then return "{...}" end
  local keys, parts = {}, {}
  for k in pairs(value) do keys[#keys + 1] = k end
  table.sort(keys, function(a, b) return tostring(a) < tostring(b) end)
  for _, k in ipairs(keys) do parts[#parts + 1] = "[" .. show(k) .. "]=" .. show(value[k], (depth or 0) + 1) end
  return "{" .. table.concat(parts, ", ") .. "}"
end

local function same(a, b)
  if type(a) ~= "table" or type(b) ~= "table" then return a == b end
  for k, v in pairs(a) do if not same(v, b[k]) then return false end end
  for k in pairs(b) do if a[k] == nil then return false end end
  return true
end
T.same = same

function T.equal(actual, expected, what)
  if not same(actual, expected) then
    error(("%sexpected %s, got %s"):format(what and what .. ": " or "", show(expected), show(actual)), 2)
  end
end

function T.skip(reason) error(setmetatable({ reason = reason }, SKIP), 0) end

function T.test(name, run)
  local success, problem = xpcall(run, function(e)
    if getmetatable(e) == SKIP then return e end
    return debug.traceback(tostring(e), 2)
  end)
  if success then
    passed = passed + 1
  elseif getmetatable(problem) == SKIP then
    skipped = skipped + 1
    print("SKIP  " .. name .. "\n      " .. problem.reason)
  else
    failed = failed + 1
    print("FAIL  " .. name .. "\n      " .. problem:gsub("\n", "\n      "))
  end
end

for _, name in ipairs({ "test_client", "test_house", "test_merge", "test_saved", "test_attach", "test_blackwater", "test_tooltip", "test_compare", "test_samples", "test_suffixes", "test_published", "test_tray" }) do
  local file = io.open(here .. "/" .. name .. ".lua")
  if file then
    file:close()
    require(name)(T)
  end
end

print(("%d passed, %d failed, %d skipped"):format(passed, failed, skipped))
os.exit(failed == 0 and 0 or 1)
