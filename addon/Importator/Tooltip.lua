-- SPDX-License-Identifier: GPL-3.0-or-later
local _, ns = ...

-- Auctionator's tooltips show one auction price. These show the faction's and
-- Blackwater's, the same wherever the player is.

local keys, count -- of the item that Auctionator is adding lines for

-- What Importator needs from Auctionator to draw its lines.
function ns.CanDrawTooltips()
  local tooltip, utilities = Auctionator.Tooltip, Auctionator.Utilities
  local database, options = Auctionator.Database, Auctionator.Config.Options
  return type(tooltip) == "table"
    and type(tooltip.ShowTipWithPricingDBKey) == "function"
    and type(tooltip.AddAuctionTip) == "function"
    and type(utilities.CreatePaddedMoneyString) == "function"
    and type(Auctionator.Locales.Apply) == "function"
    and type(database.GetPrice) == "function"
    and type(database.GetPriceAge) == "function"
    and options.AUCTION_TOOLTIPS ~= nil
end

local function AddLine(frame, market, countString, price)
  local label = ("%s (%s)%s"):format(Auctionator.Locales.Apply("AUCTION"), market, countString)
  local text = price and Auctionator.Utilities.CreatePaddedMoneyString(price)
    or Auctionator.Locales.Apply("UNKNOWN") .. "  " -- lines up with the coins
  frame:AddDoubleLine(label, WHITE_FONT_COLOR:WrapTextInColorCode(text))
end

-- Runs while Auctionator's database has Blackwater's prices.
local function AddBlackwaterLine(frame, countString)
  local database = Auctionator.Database
  for _, key in ipairs(keys) do
    local price = database:GetPrice(key)
    if price then
      local market, age = "Blackwater", database:GetPriceAge(key)
      if age and age > 0 then
        market = market .. (age == 1 and ", 1 day ago" or (", %d days ago"):format(age))
      end
      AddLine(frame, market, countString, countString ~= "" and price * count or price)
      return
    end
  end
end

-- Changes Auctionator's tooltips for good. While isAttached() is false they
-- work as if unchanged. readOn(market, func, ...) calls a function while
-- Auctionator's database has that market's prices.
function ns.HookTooltips(isAttached, readOn)
  local tooltip = Auctionator.Tooltip

  local function AlwaysFaction(name, before)
    local original = tooltip[name]
    if type(original) ~= "function" then
      return
    end
    tooltip[name] = function(...)
      if not isAttached() then
        return original(...)
      end
      if before then
        before(...)
      end
      readOn("faction", original, ...)
    end
  end
  AlwaysFaction("ShowTipWithPricingDBKey", function(_, dbKeys, _, itemCount)
    keys, count = dbKeys, itemCount
  end)
  AlwaysFaction("ShowTipWithMultiplePricing")
  AlwaysFaction("AddReagentsAuctionTip")

  -- The price and countString already allow for a whole stack.
  local addAuctionTip = tooltip.AddAuctionTip
  function tooltip.AddAuctionTip(frame, price, countString, cannotAuction, ...)
    if not isAttached() then
      return addAuctionTip(frame, price, countString, cannotAuction, ...)
    end
    if cannotAuction or not Auctionator.Config.Get(Auctionator.Config.Options.AUCTION_TOOLTIPS) then
      return
    end
    local faction, factionName = UnitFactionGroup("player")
    AddLine(frame, factionName or faction, countString, price)
    readOn("blackwater", AddBlackwaterLine, frame, countString)
  end
end
