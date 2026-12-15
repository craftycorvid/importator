-- SPDX-License-Identifier: GPL-3.0-or-later
local _, ns = ...

local DAY = 86400
local FILE_DAY_0 = 1577836800 -- 1 January 2020 00:00 UTC
local MAX_DAYS = 30 -- Blizzard's API terms allow keeping its data for 30 days

-- Auctionator keeps one row per item: m is the current price, and l, h and a
-- are the lowest price, highest price and largest quantity by day number (as
-- text). It leaves l out when it equals h. m can be missing: Auctionator's
-- selling tab records an auction without a buyout or a bid as no price.
local function IsRow(row)
  return type(row) == "table" and type(row.h) == "table" and (row.m == nil or type(row.m) == "number")
end

-- Auctionator also keeps a few notes of its own in the table, which are neither
-- tables nor text.
function ns.IsKnownLayout(saved)
  for _, row in pairs(saved) do
    local kind = type(row)
    if (kind == "table" or kind == "string") and not IsRow(row) then
      return false
    end
  end
  return true
end

local function CopyRow(row)
  local copy = {}
  for field, value in pairs(row) do
    if type(value) == "table" then
      local days = {}
      for day, number in pairs(value) do
        days[day] = number
      end
      value = days
    end
    copy[field] = value
  end
  return copy
end

local function AddDay(row, day, low, high, quantity)
  day = tostring(day)
  row.l[day] = math.min(row.l[day] or low, low)
  row.h[day] = math.max(row.h[day] or high, high)
  if quantity then
    row.a[day] = math.max(row.a[day] or quantity, quantity)
  end
end

-- own is the saved row for the item, if any, and isNewer whether it is known to
-- be newer than the snapshot. shift turns the file's days into Auctionator's.
-- Returns own itself when the snapshot has nothing recent enough to add.
local function MergeRow(own, isNewer, item, shift, oldest)
  local price, lastDay, history = item[1], item[2] + shift, item[3]
  if lastDay < oldest then
    return own
  end

  local row = own and CopyRow(own) or { h = {} }
  row.l, row.a = row.l or {}, row.a or {}
  local scanned = -math.huge
  for day, high in pairs(row.h) do
    -- Auctionator's average skips days without a low.
    row.l[day] = row.l[day] or high
    scanned = math.max(scanned, tonumber(day))
  end

  if history then
    local day = lastDay
    for entry in (history .. ";"):gmatch("([^;]*);") do
      if day < oldest then
        break
      end
      if entry ~= "" then
        local low, high, quantity = entry:match("^(%d+),(%d+),(%d+)$")
        AddDay(row, day, tonumber(low), tonumber(high), tonumber(quantity))
      end
      day = day - 1
    end
  else
    AddDay(row, lastDay, price, price)
  end

  -- isNewer goes first: Auctionator files a scan after midnight under the day
  -- the player logged in.
  if not row.m or not isNewer and lastDay >= scanned then
    row.m = price
  end
  return row
end

-- Auctionator numbers suffixes itself and has two numbers for some names.
-- Returns every number that shares a name with each bonus ID.
local function SuffixNumbers(auctionator)
  local labels, byLabel, byBonusID = auctionator.Utilities.SuffixLabels, {}, {}
  for number, label in ipairs(labels) do
    byLabel[label] = byLabel[label] or {}
    table.insert(byLabel[label], number)
  end
  for bonusID, number in pairs(auctionator.Utilities.SuffixBonusIDs) do
    byBonusID[bonusID] = byLabel[labels[number]]
  end
  return byBonusID
end

local function IsBetter(item, other)
  if item[2] ~= other[2] then
    return item[2] > other[2]
  end
  return item[1] < other[1]
end

-- Builds a copy of a saved price table in Auctionator's layout with a house's
-- items added. times says when a key was last scanned, where that is known.
-- Nothing passed in is changed, and the result shares no changed row with the
-- saved table.
function ns.Merge(saved, house, auctionator, now, times)
  local merged = {}
  for key, row in pairs(saved) do
    merged[key] = row
  end

  -- The file counts days in UTC, Auctionator in local time. Shifting every day
  -- by the same amount puts the snapshot on the local day it was taken. A clock
  -- that runs behind must not put it in the future.
  local localDay0 = auctionator.Constants.SCAN_DAY_0
  local snapshotDay = math.floor((math.min(house.snapshot, now) - localDay0) / DAY)
  local shift = snapshotDay - math.floor((house.snapshot - FILE_DAY_0) / DAY)
  local oldest = math.floor((now - localDay0) / DAY) - MAX_DAYS

  local function Add(key, item)
    local scanned = times[key]
    local isNewer = scanned ~= nil and scanned > house.snapshot and scanned <= now
    merged[key] = MergeRow(saved[key], isNewer, item, shift, oldest)
  end

  local suffixNumbers = SuffixNumbers(auctionator)
  local suffixed = {}
  for id, item in pairs(house.items()) do
    if type(id) == "number" then
      Add(tostring(id), item)
    else
      local itemID, bonusID = id:match("^(%d+):(%d+)$")
      for _, number in ipairs(suffixNumbers[tonumber(bonusID)] or {}) do
        local key = "gr:" .. itemID .. ":" .. number
        if not suffixed[key] or IsBetter(item, suffixed[key]) then
          suffixed[key] = item
        end
      end
    end
  end
  for key, item in pairs(suffixed) do
    Add(key, item)
  end
  return merged
end
