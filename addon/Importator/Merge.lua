-- SPDX-License-Identifier: GPL-3.0-or-later
local _, ns = ...

local DAY = 86400
local MAX_DAYS = 30 -- Blizzard's API terms allow keeping its data for 30 days

-- Auctionator keeps one row per item: m is the current price, and l, h and a
-- are the lowest price, highest price and largest quantity by day number (as
-- text). It leaves l out when it equals h.
local function IsRow(row)
  return type(row) == "table" and type(row.m) == "number" and type(row.h) == "table"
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

-- own is Auctionator's row for the item, if any. Returns own itself when the
-- snapshot has nothing recent enough to add.
local function MergeRow(own, item, today)
  local price, lastDay, history = item[1], item[2], item[3]
  local oldest = today - MAX_DAYS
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

  -- The file counts days in UTC, so its newest day can be ahead of local time.
  if history then
    local day = lastDay
    for entry in (history .. ";"):gmatch("([^;]*);") do
      if day < oldest then
        break
      end
      if entry ~= "" then
        local low, high, quantity = entry:match("^(%d+),(%d+),(%d+)$")
        AddDay(row, math.min(day, today), tonumber(low), tonumber(high), tonumber(quantity))
      end
      day = day - 1
    end
  else
    AddDay(row, math.min(lastDay, today), price, price)
  end

  if math.min(lastDay, today) >= scanned then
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

-- Builds a copy of Auctionator's saved price table with a house's items added.
-- Nothing passed in is changed, and the result shares no changed row with the
-- saved table.
function ns.Merge(saved, items, auctionator, now)
  local merged = {}
  for key, row in pairs(saved) do
    local kind = type(row)
    if (kind == "table" or kind == "string") and not IsRow(row) then
      error("Auctionator's price table has an unknown layout", 0)
    end
    merged[key] = row
  end

  local today = math.floor((now - auctionator.Constants.SCAN_DAY_0) / DAY)
  local suffixNumbers = SuffixNumbers(auctionator)
  local suffixed = {}
  for id, item in pairs(items) do
    if type(id) == "number" then
      local key = tostring(id)
      merged[key] = MergeRow(saved[key], item, today)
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
    merged[key] = MergeRow(saved[key], item, today)
  end
  return merged
end
