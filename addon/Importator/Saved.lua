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

-- Skips whatever can't be read or isn't valid.
local function Unpack(parts, isValid)
  local entries = {}
  for _, part in ipairs(type(parts) == "table" and parts or {}) do
    local ok, read = pcall(C_EncodingUtil.DeserializeCBOR, part)
    for key, value in pairs(ok and type(read) == "table" and read or {}) do
      if type(key) == "string" and isValid(value) then
        entries[key] = value
      end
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
  return type(row) == "table" and type(row.m) == "number" and IsDays(row.l) and IsDays(row.h) and IsDays(row.a)
end

local function IsTime(value)
  return type(value) == "number"
end

-- Returns a house's own prices and scan times, as far as they can be read.
function ns.LoadHouse(name)
  local packed = Houses()[name]
  if type(packed) ~= "table" then
    packed = {}
  end
  return { prices = Unpack(packed.prices, IsOwnRow), times = Unpack(packed.times, IsTime) }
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
