-- SPDX-License-Identifier: GPL-3.0-or-later
local _, ns = ...

-- IMPORTATOR_SAVED keeps two tables per house: the player's own Blackwater
-- prices in Auctionator's layout, and when each price was last scanned. Both
-- are packed into text, in parts. As plain tables they could hold more
-- different values than the game can load from one file.
local FORMAT = 1
local PART = 10000 -- entries
local MAX_AGE = 30 * 86400

local function Houses()
  local saved = IMPORTATOR_SAVED
  if type(saved) ~= "table" or saved.format ~= FORMAT or type(saved.houses) ~= "table" then
    saved = { format = FORMAT, houses = {} }
    IMPORTATOR_SAVED = saved
  end
  return saved.houses
end

local function Pack(entries)
  local parts, part, size = {}, {}, 0
  for key, value in pairs(entries) do
    if size == PART then
      table.insert(parts, C_EncodingUtil.SerializeCBOR(part))
      part, size = {}, 0
    end
    part[key] = value
    size = size + 1
  end
  if size > 0 then
    table.insert(parts, C_EncodingUtil.SerializeCBOR(part))
  end
  return parts
end

-- Raises an error for anything that Pack didn't write.
local function Unpack(parts, isValid)
  local entries = {}
  for _, part in ipairs(parts) do
    assert(type(part) == "string")
    for key, value in pairs(C_EncodingUtil.DeserializeCBOR(part)) do
      assert(type(key) == "string" and isValid(value))
      entries[key] = value
    end
  end
  return entries
end

local function IsDays(days)
  if type(days) ~= "table" then
    return false
  end
  for day, value in pairs(days) do
    if not tonumber(day) or type(value) ~= "number" then
      return false
    end
  end
  return true
end

local function IsOwnRow(row)
  return ns.IsRow(row) and IsDays(row.l) and IsDays(row.h) and IsDays(row.a)
end

local function IsTime(value)
  return type(value) == "number"
end

-- Returns a house's own prices and scan times. Whatever can't be read is empty.
function ns.LoadHouse(name)
  local packed = Houses()[name]
  local function Load(field, isValid)
    local ok, entries = pcall(function()
      return Unpack(packed[field], isValid)
    end)
    return ok and entries or {}
  end
  return { prices = Load("prices", IsOwnRow), times = Load("times", IsTime) }
end

function ns.SaveHouse(name, entry)
  Houses()[name] = { prices = Pack(entry.prices), times = Pack(entry.times) }
end

-- Drops the times that can't decide anything any more: those up to the
-- snapshot's, if there is one, and those from a clock that ran ahead.
function ns.TidyTimes(times, snapshot, now)
  local oldest = snapshot or now - MAX_AGE
  for key, scanned in pairs(times) do
    if scanned <= oldest or scanned > now then
      times[key] = nil
    end
  end
end
