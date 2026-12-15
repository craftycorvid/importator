-- SPDX-License-Identifier: GPL-3.0-or-later
local _, ns = ...

local started = false -- whether Auctionator's startup reached our hook
local problem         -- what went wrong, for the one chat line

-- This character's two markets, or nil while Importator isn't attached. Each
-- has a saved table, a merged one that adds the snapshot's prices, and the time
-- of each scan. Reading follows the auction house that is open. Recording
-- follows the one opened last, because Auctionator goes on saving a scan after
-- the window closes.
local markets
local reading, recording = "faction", "faction"

local hasTooltips = false -- whether the tooltips are hooked, which happens once
local own    -- what the player scanned, by market, for as long as the game runs
local isSaving = false -- whether own belongs in the saved file
local houses -- the snapshots, kept for when Auctionator starts over

local function Need(found, what)
  if not found then
    error("Auctionator's " .. what .. " has changed", 0)
  end
end

local function CheckAuctionator()
  if not (ns.LoadHouse and ns.HookTooltips) then
    error("restart the game to finish updating this addon", 0)
  end
  local database = Auctionator.Database
  Need(type(database) == "table" and type(database.db) == "table", "price database")
  Need(type(database.SetPrice) == "function" and type(database.GetItemCount) == "function", "price database")
  Need(ns.IsKnownLayout(database.db), "price table")
  Need(type(Auctionator.Constants.SCAN_DAY_0) == "number", "day numbering")
  Need(type(Auctionator.Utilities.SuffixBonusIDs) == "table", "suffix list")
  Need(type(Auctionator.Utilities.SuffixLabels) == "table", "suffix list")
  Need(type(Auctionator.Config.Get) == "function" and Auctionator.Config.Options.NO_PRICE_DATABASE, "settings")
  local bus, scan = Auctionator.EventBus, Auctionator.IncrementalScan
  Need(type(bus) == "table" and type(bus.Fire) == "function" and type(bus.RegisterSource) == "function", "event system")
  Need(type(scan) == "table" and type(scan.Events) == "table" and scan.Events.PricesProcessed, "event system")
  Need(ns.CanDrawTooltips(), "tooltip code")
end

-- Runs one of Auctionator's functions on a different price table.
local function CallOn(prices, method, ...)
  local database = Auctionator.Database
  local live = database.db
  database.db = prices
  local ok, result = pcall(method, ...)
  database.db = live
  if not ok then
    error(result, 0)
  end
  return result
end

local function NewMarket(saved, times, house, now)
  ns.TidyTimes(times, house and house.snapshot, now)
  local merged = saved
  if house then
    local ok, result = pcall(ns.Merge, saved, house, Auctionator, now, times)
    if ok then
      merged = result
    else
      problem = result
    end
  end
  return { saved = saved, merged = merged, times = times }
end

local function Attach()
  markets = nil
  local region, ruleset, faction = ns.Place()
  if not region then
    return
  end
  CheckAuctionator()

  local now, place = time(), region .. " " .. ruleset .. " "
  if not houses then
    houses = {}
    local ok, home, blackwater = pcall(ns.PickHouses, IMPORTATOR_DATA, region, ruleset, faction, now)
    if ok then
      houses.faction, houses.blackwater = home, blackwater
    else
      problem = home
    end
  end
  if Auctionator.Config.Get(Auctionator.Config.Options.NO_PRICE_DATABASE) then
    -- The player has turned recording off, so Auctionator starts empty and saves
    -- nothing. The saved file stays as it is, because the setting can belong to
    -- this character alone.
    own = { faction = { times = {} }, blackwater = { prices = {}, times = {} } }
    isSaving = false
  elseif not isSaving then
    own = { faction = ns.LoadHouse(place .. faction), blackwater = ns.LoadHouse(place .. "Blackwater") }
    isSaving = true
  end
  own.faction.name, own.blackwater.name = place .. faction, place .. "Blackwater"

  local database = Auctionator.Database
  local found = {
    faction = NewMarket(database.db, own.faction.times, houses.faction, now),
    blackwater = NewMarket(own.blackwater.prices, own.blackwater.times, houses.blackwater, now),
  }

  -- Everything that can fail is done. From here on Auctionator changes. The
  -- database object has to stay the same one, because other addons keep it.
  local setPrice, getItemCount = database.SetPrice, database.GetItemCount
  markets = found
  database.db = markets[reading].merged
  Auctionator.EventBus:RegisterSource(ns, "Importator")

  function database:SetPrice(key, price, ...)
    local market = found[recording]
    if market == found.blackwater and type(price) ~= "number" then
      return -- Auctionator would remove the old price and then fail
    end
    CallOn(market.saved, setPrice, self, key, price, ...)
    if market.merged ~= market.saved then
      CallOn(market.merged, setPrice, self, key, price, ...)
    end
    market.times[key] = time()
  end

  -- PriceHistoryTrends warns when this drops, which removing Importator or
  -- visiting Blackwater would cause.
  function database:GetItemCount()
    return CallOn(found.faction.saved, getItemCount, self)
  end

  if not hasTooltips then
    hasTooltips = true
    ns.HookTooltips(function()
      return markets ~= nil
    end, function(name, ...)
      CallOn(markets[name].merged, ...)
    end)
  end
end

local function ReadFrom(name)
  if markets and reading ~= name then
    Auctionator.Database.db = markets[name].merged
    reading = name
    -- Some addons keep a copy of the prices and refresh it on this event only.
    Auctionator.EventBus:Fire(ns, Auctionator.IncrementalScan.Events.PricesProcessed)
  end
end

local events = CreateFrame("Frame")
events:RegisterEvent("AUCTION_HOUSE_SHOW")
events:RegisterEvent("PLAYER_INTERACTION_MANAGER_FRAME_SHOW")
events:RegisterEvent("AUCTION_HOUSE_CLOSED")
events:RegisterEvent("PLAYER_LOGOUT")
events:SetScript("OnEvent", function(_, event, window)
  if not markets then
    return
  elseif event == "AUCTION_HOUSE_CLOSED" then
    ReadFrom("faction")
  elseif event == "PLAYER_LOGOUT" then
    -- Auctionator saves its own table, not its database object's. This keeps our
    -- prices out of the saved file even if that changes.
    Auctionator.Database.db = markets.faction.saved
    if isSaving then
      ns.SaveHouse(own.faction.name, { prices = {}, times = own.faction.times })
      ns.SaveHouse(own.blackwater.name, own.blackwater)
    end
  elseif event == "AUCTION_HOUSE_SHOW" or window == Enum.PlayerInteractionType.Auctioneer then
    -- The game gives Blackwater's auctioneers no faction. Anything unexpected
    -- counts as Blackwater too, so that it can't reach the faction's prices.
    local isOwn = UnitFactionGroup("npc") == UnitFactionGroup("player")
    recording = isOwn and "faction" or "blackwater"
    ReadFrom(recording)
  end
end)

local variables = Auctionator.Variables
if type(variables) == "table" and type(variables.InitializeDatabase) == "function" then
  -- Runs at login, and again when a slash command makes Auctionator rebuild its
  -- database.
  hooksecurefunc(variables, "InitializeDatabase", function()
    started, problem = true, nil
    local ok, reason = pcall(Attach)
    if not ok then
      problem = reason
    end
    IMPORTATOR_DATA = nil -- frees the houses this character does not use
  end)
end

local report = CreateFrame("Frame")
report:RegisterEvent("PLAYER_ENTERING_WORLD")
report:SetScript("OnEvent", function(self, event)
  self:UnregisterEvent(event)
  if not started and ns.Place() then
    problem = "Auctionator's startup has changed"
  end
  if problem then
    print("Importator: " .. problem .. ". Auctionator is working without its prices.")
  end
end)
