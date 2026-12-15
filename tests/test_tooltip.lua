-- SPDX-License-Identifier: GPL-3.0-or-later
-- The two price lines, drawn through the installed Auctionator's tooltip code.

return function(T)
  local Client, test, equal = T.Client, T.test, T.equal
  local DAY = 86400
  local NOW = Client.EPOCH + 2540 * DAY + 12 * 3600
  local STRANGE_DUST = 10940
  local ITEMS = {
    [2589] = { name = "Linen Cloth", vendor = 13 },
    [15231] = { name = "Tracker's Tunic", gear = true },
    [7000] = { name = "Soulbound Thing", bound = true },
    [2000] = { name = "Green Armor", gear = true, quality = "Good", level = 10 },
  }
  local TUNIC = "item:15231::::::::14:1485::1:1:12726:::::"

  local function house(faction, items)
    return { id = faction, ruleset = "PvP", faction = faction, snapshot = NOW - 3600, items = function() return items end }
  end
  local HORDE = { [2589] = { 19, 2538, "18,21,900;17,20,800" }, [2592] = { 300, 2540 }, [7000] = { 5, 2540 },
    ["15231:12726"] = { 41000, 2540 }, [15231] = { 21000, 2540 }, [STRANGE_DUST] = { 100, 2540 } }
  local BLACKWATER = { [2589] = { 25, 2540, "24,30,40" }, [4306] = { 210, 2537 }, [4307] = { 220, 2539 }, [7000] = { 6, 2540 },
    ["15231:12726"] = { 90000, 2540 }, [15231] = { 30000, 2535 }, [STRANGE_DUST] = { 900, 2540 } }

  local function start(opts)
    opts = opts or {}
    opts.items = ITEMS
    local client = Client.new(T.auctionator, opts)
    if opts.change then opts.change(client.env.Auctionator) end
    for option, value in pairs(opts.options or {}) do
      client.env.Auctionator.Config.Set(client.env.Auctionator.Config.Options[option], value)
    end
    if opts.data ~= false then
      client.env.IMPORTATOR_DATA = opts.data or { format = 1, region = "EU", written = NOW,
        houses = { house("Horde", HORDE), house("Blackwater", BLACKWATER) } }
      client:loadAddon(T.repo .. "/addon/Importator", "Importator")
    end
    client:login()
    return client, client.env.Auctionator.Utilities.CreatePaddedMoneyString
  end

  -- The lines for an item, which have to be the same wherever the player is.
  local function lines(client, link, count)
    local function now()
      return client:tooltip(function(tip) client.env.Auctionator.Tooltip.ShowTipWithPricing(tip, link, count) end)
    end
    local result = now()
    for _, auctioneer in ipairs({ "Horde", "Blackwater" }) do
      client:openAuctioneer(auctioneer == "Horde" and "Horde" or nil)
      equal(now(), result, "at " .. auctioneer)
      client:closeAuctioneer()
      equal(now(), result, "after " .. auctioneer)
    end
    return result
  end

  test("tooltip: both prices, the faction's first, the same everywhere", function()
    local client, money = start()
    equal(lines(client, "item:2592"), { { "Auction (Horde)", money(300) } })
    equal(lines(client, TUNIC), { { "Auction (Horde)", money(41000) }, { "Auction (Blackwater)", money(90000) } })
  end)

  test("tooltip: without Importator, Auctionator has its one line", function()
    local client = start({ data = false, saved = { ["2592"] = { m = 300, l = {}, h = { ["2540"] = 300 }, a = {} } } })
    equal(#lines(client, "item:2592"), 1)
    equal(lines(client, "item:2592")[1][1], "Auction")
  end)

  test("tooltip: an older Blackwater price shows its age", function()
    local client, money = start()
    equal(lines(client, "item:4306"), { { "Auction (Horde)", "unknown  " }, { "Auction (Blackwater, 3 days ago)", money(210) } })
    equal(lines(client, "item:4307")[2], { "Auction (Blackwater, 1 day ago)", money(220) })
  end)

  test("tooltip: the age belongs to the price that is shown", function()
    local client, money = start()
    -- Without a Blackwater price of its own, a suffix falls back to the item, as in Auctionator.
    local other = "item:15231::::::::14:1485::1:1:12722:::::"
    equal(lines(client, other), { { "Auction (Horde)", money(21000) }, { "Auction (Blackwater, 5 days ago)", money(30000) } })
  end)

  test("tooltip: an item nobody has seen has the faction's line only", function()
    equal(lines(start(), "item:4"), { { "Auction (Horde)", "unknown  " } })
  end)

  test("tooltip: the faction's name is in the player's language", function()
    local client = start({ factionName = "Horda" })
    equal(lines(client, "item:2592")[1][1], "Auction (Horda)")
  end)

  test("tooltip: stacks multiply both prices", function()
    local client, money = start({ options = { VENDOR_TOOLTIPS = false } })
    equal(lines(client, "item:2589", 20), { { "Auction (Horde)", money(19) }, { "Auction (Blackwater)", money(25) } })
    client.shift = true
    equal(lines(client, "item:2589", 20),
      { { "Auction (Horde) x20", money(380) }, { "Auction (Blackwater) x20", money(500) } })
    equal(lines(client, "item:2589"), { { "Auction (Horde)", money(19) }, { "Auction (Blackwater)", money(25) } })
    -- Auctionator's setting turns the meaning of the key around.
    client = start({ options = { VENDOR_TOOLTIPS = false, SHIFT_STACK_TOOLTIPS = false } })
    equal(lines(client, "item:2589", 20)[2], { "Auction (Blackwater) x20", money(500) })
  end)

  test("tooltip: no lines for items that can't be auctioned, or with auction prices turned off", function()
    equal(lines(start(), "item:7000"), {})
    equal(lines(start({ options = { AUCTION_TOOLTIPS = false } }), "item:2592"), {})
  end)

  test("tooltip: Auctionator's other lines use the faction's prices", function()
    local client, money = start({ options = { AUCTION_MEAN_TOOLTIPS = true, AUCTION_AGE_TOOLTIPS = true } })
    equal(lines(client, "item:2589"), {
      { "Vendor", money(13) },
      { "Auction (Horde)", money(19) },
      { "Auction (Blackwater)", money(25) },
      { "Auction Mean", money(17) },
      { "Auction Age", "2 days" },
    })
  end)

  test("tooltip: the disenchant value uses the faction's prices", function()
    local client = start({ options = { ENCHANT_TOOLTIPS = true } })
    local without = start({ data = false, options = { ENCHANT_TOOLTIPS = true },
      saved = { [tostring(STRANGE_DUST)] = { m = 100, l = {}, h = { ["2540"] = 100 }, a = {} } } })
    local function value(list)
      for _, line in ipairs(list) do if line[1]:find("^Disenchant") then return line[2] end end
    end
    local expected = value(lines(without, "item:2000"))
    assert(expected and not expected:find("unknown") and expected ~= "0", "no disenchant value to compare: " .. tostring(expected))
    equal(value(lines(client, "item:2000")), expected)
  end)

  test("tooltip: a letter with several items adds up the faction's prices", function()
    local client, money = start({ options = { VENDOR_TOOLTIPS = false } })
    local entries = { { link = "item:2589", count = 20 }, { link = "item:2592", count = 2 } }
    local function letter()
      return client:tooltip(function(tip) client.env.Auctionator.Tooltip.ShowTipWithMultiplePricing(tip, entries) end)
    end
    local result = letter()
    equal(result, {
      { "item:2589" }, { "Auction (Horde)", money(19) }, { "Auction (Blackwater)", money(25) },
      { "item:2592" }, { "Auction (Horde)", money(300) },
      { "  " }, { "Total |cFFAAAAFF 22 items|r", money(19 * 20 + 300 * 2) },
    })
    client:openAuctioneer(nil)
    equal(letter(), result)
  end)

  test("tooltip: reagents use the faction's prices", function()
    local client, money = start()
    local function reagent()
      return client:tooltip(function(tip)
        client.env.Auctionator.Tooltip.AddReagentsAuctionTip(tip, { { itemID = 2589, itemCount = 1 } })
      end)
    end
    equal(reagent(), { { "Auction", money(19) } })
    client:openAuctioneer(nil)
    equal(reagent(), { { "Auction", money(19) } })
  end)

  test("tooltip: own scans show up at once", function()
    local client, money = start({ data = { format = 1, region = "EU", written = NOW, houses = {} } })
    client:openAuctioneer(nil)
    client:scan({ ["4"] = { 70, 1 } })
    client:openAuctioneer("Horde")
    client:scan({ ["4"] = { 50, 1 } })
    client:closeAuctioneer()
    equal(client:tooltip(function(tip) client.env.Auctionator.Tooltip.ShowTipWithPricing(tip, "item:4") end),
      { { "Auction (Horde)", money(50) }, { "Auction (Blackwater)", money(70) } })
  end)

  test("tooltip: Auctionator rebuilding its database doesn't double the lines", function()
    local client = start()
    local tooltip = client.env.Auctionator.Tooltip
    local before = Client.copy(tooltip)
    client.env.Auctionator.Variables.InitializeDatabase()
    client.env.Auctionator.Variables.InitializeDatabase()
    equal(#lines(client, TUNIC), 2)
    equal(tooltip, before) -- the same functions, not wrapped once more
  end)

  test("tooltip: when Importator can't attach, the tooltip is Auctionator's own", function()
    local saved = { ["2592"] = { m = 300, l = {}, h = { ["2540"] = 300 }, a = {} } }
    local client, money = start({ saved = saved })
    equal(lines(client, "item:2592")[1][1], "Auction (Horde)")
    client.env.AUCTIONATOR_PRICE_DATABASE[client.realm]["1"] = { "new layout" }
    client.env.Auctionator.Variables.InitializeDatabase()
    equal(lines(client, "item:2592"), { { "Auction", money(300) } })

    for name, change in pairs({
      ShowTipWithPricingDBKey = function(auctionator)
        local tooltip = auctionator.Tooltip
        local show = tooltip.ShowTipWithPricingDBKey
        tooltip.ShowTipWithPricingDBKey = nil
        tooltip.ShowTipWithPricing = function(frame, link, count) show(frame, { link:match("%d+") }, link, count) end
      end,
      CreatePaddedMoneyString = function(auctionator)
        local original = auctionator.Utilities.CreatePaddedMoneyString
        auctionator.Utilities.CreatePaddedMoneyString = nil
        auctionator.Tooltip.AddAuctionTip = function(frame, price) frame:AddDoubleLine("Auction", original(price)) end
      end,
    }) do
      client = start({ saved = saved, change = change })
      equal(#client.chat, 1, name)
      assert(client.chat[1]:find("^Importator: Auctionator's tooltip code has changed%."), client.chat[1])
      equal(client.env.Auctionator.Database.db == client:savedTable(), true, name)
      equal(lines(client, "item:2592"), { { "Auction", money(300) } }, name)
    end
  end)

  test("tooltip: an error while it is drawn leaves the open house's prices in place", function()
    local client = start()
    client:openAuctioneer(nil)
    local ok = pcall(client.env.Auctionator.Tooltip.ShowTipWithPricing, {}, "item:2589")
    equal(ok, false)
    equal(client.env.Auctionator.API.v1.GetAuctionPriceByItemID("test", 2589), 25)
  end)
end
