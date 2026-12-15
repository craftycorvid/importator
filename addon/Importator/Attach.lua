-- SPDX-License-Identifier: GPL-3.0-or-later
local _, ns = ...

local started = false -- whether Auctionator's startup reached our hook
local problem         -- why prices are missing, for the one chat line
local house           -- this character's house, kept for when Auctionator starts over

local function Need(found, what)
  if not found then
    error("Auctionator's " .. what .. " has changed", 0)
  end
end

-- Runs one of Auctionator's database methods on a different price table.
local function CallOn(prices, method, database, ...)
  local live = database.db
  database.db = prices
  local ok, result = pcall(method, database, ...)
  database.db = live
  if not ok then
    error(result, 0)
  end
  return result
end

local function Attach()
  house = house or ns.PickHouse(IMPORTATOR_DATA, time())
  if not house then
    return
  end

  local database = Auctionator.Database
  Need(type(database) == "table" and type(database.db) == "table", "price database")
  Need(type(database.SetPrice) == "function" and type(database.GetItemCount) == "function", "price database")
  Need(type(Auctionator.Constants.SCAN_DAY_0) == "number", "day numbering")
  Need(type(Auctionator.Utilities.SuffixBonusIDs) == "table", "suffix list")
  Need(type(Auctionator.Utilities.SuffixLabels) == "table", "suffix list")

  local saved = database.db
  local merged = ns.Merge(saved, house, Auctionator, time(), {})

  -- Everything that can fail is done. From here on Auctionator changes. The
  -- database object has to stay the same one: BlackwaterForever checks for it.
  local setPrice, getItemCount = database.SetPrice, database.GetItemCount
  database.db = merged

  function database:SetPrice(...)
    CallOn(saved, setPrice, self, ...)
    setPrice(self, ...)
  end

  -- PriceHistoryTrends warns when this drops, which removing Importator would cause.
  function database:GetItemCount()
    return CallOn(saved, getItemCount, self)
  end

  -- Auctionator saves its own table, not this object's. This keeps our prices
  -- out of the saved file even if that changes.
  local logout = CreateFrame("Frame")
  logout:RegisterEvent("PLAYER_LOGOUT")
  logout:SetScript("OnEvent", function()
    database.db = saved
  end)
end

local variables = Auctionator.Variables
if type(variables) == "table" and type(variables.InitializeDatabase) == "function" then
  -- Runs at login, and again when a slash command makes Auctionator rebuild its
  -- database.
  hooksecurefunc(variables, "InitializeDatabase", function()
    started = true
    local ok, reason = pcall(Attach)
    problem = not ok and reason or nil
    IMPORTATOR_DATA = nil -- frees the houses this character does not use
  end)
end

local report = CreateFrame("Frame")
report:RegisterEvent("PLAYER_ENTERING_WORLD")
report:SetScript("OnEvent", function(self, event)
  self:UnregisterEvent(event)
  if not started then
    local ok, found = pcall(ns.PickHouse, IMPORTATOR_DATA, time())
    if not ok then
      problem = found
    elseif found then
      problem = "Auctionator's startup has changed"
    end
  end
  if problem then
    print("Importator: " .. problem .. ". Auctionator is working without its prices.")
  end
end)
