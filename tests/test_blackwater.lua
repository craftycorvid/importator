-- SPDX-License-Identifier: GPL-3.0-or-later
-- Blackwater as a market of its own, with the installed Auctionator.

return function(T)
  local Client, test, equal, same = T.Client, T.test, T.equal, T.same
  local DAY = 86400
  local NOW = Client.EPOCH + 2540 * DAY + 12 * 3600
  local TUNIC = "item:15231::::::::14:1485::1:1:%d:::::"
  local ITEMS = { [15231] = { name = "Tracker's Tunic", gear = true } }

  local function house(faction, items, snapshot)
    return { id = faction, ruleset = "PvP", faction = faction, snapshot = snapshot or NOW - 3600,
      items = function() return items end }
  end
  local HORDE = { [2589] = { 19, 2540, "18,21,900;17,20,800" }, [2592] = { 300, 2540 }, ["15231:12726"] = { 41000, 2540 } }
  local BLACKWATER = { [2589] = { 25, 2537, "24,30,40;;23,29,35" }, [4306] = { 210, 2540 }, ["15231:12726"] = { 90000, 2539 } }
  local ALLIANCE = { [2589] = { 22, 2540 } }
  local function priceData(houses, changes)
    local data = { format = 1, region = "EU", written = NOW, houses = houses
      or { house("Alliance", ALLIANCE), house("Horde", HORDE), house("Blackwater", BLACKWATER) } }
    for k, v in pairs(changes or {}) do data[k] = v end
    return data
  end
  local SAVED = {
    ["2589"] = { m = 120, l = {}, h = { ["2537"] = 120 }, a = { ["2537"] = 5 } },
    ["2997"] = { m = 900, l = {}, h = { ["2539"] = 900 }, a = { ["2539"] = 2 } },
  }

  -- data = false leaves Importator out.
  local function start(data, opts)
    opts = opts or {}
    opts.saved, opts.items = opts.saved or SAVED, ITEMS
    local client = Client.new(T.auctionator, opts)
    if opts.change then opts.change(client.env.Auctionator, client) end
    if data ~= false then
      client.env.IMPORTATOR_DATA = data
      client:loadAddon(T.repo .. "/addon/Importator", "Importator")
    end
    client:login()
    return client, client.env.Auctionator.API.v1, client.env.Auctionator.Database
  end
  local function relog(client, data, opts)
    client:logout()
    opts = opts or {}
    opts.after = client
    return start(data, opts)
  end
  local function price(API, id) return API.GetAuctionPriceByItemID("test", id) end

  test("Blackwater: every way to read a price follows the open auction house", function()
    local client, API, database = start(priceData())
    local function faction()
      equal(price(API, 2589), 19)
      equal(price(API, 2997), 900)
      equal(price(API, 4306), nil)
      equal(API.GetAuctionAgeByItemID("test", 2589), 0)
      equal(API.GetAuctionPriceByItemLink("test", TUNIC:format(12726)), 41000)
      equal(database:GetMeanPrice("2589", 21), math.floor((18 + 17 + 120) / 3))
      equal(#database:GetPriceHistory("2589"), 3)
      equal(database.db["2589"].m, 19)
    end
    faction()
    client:openAuctioneer(nil)
    equal(price(API, 2589), 25)
    equal(price(API, 4306), 210)
    equal(price(API, 2997), nil)
    equal(price(API, 2592), nil)
    equal(API.IsAuctionDataExactByItemID("test", 2592), false)
    equal(API.GetAuctionAgeByItemID("test", 2589), 3)
    equal(API.GetAuctionPriceByItemLink("test", TUNIC:format(12726)), 90000)
    equal(database:GetMeanPrice("2589", 21), math.floor((24 + 23) / 2))
    equal(#database:GetPriceHistory("2589"), 2)
    equal(database.db["2589"].m, 25)
    client:closeAuctioneer()
    faction()
    client:openAuctioneer("Horde")
    faction()
    client:closeAuctioneer()
    faction()
    equal(client.chat, {})
  end)

  test("Blackwater: either event that announces the window is enough", function()
    for _, open in ipairs({
      function(client) client:fire("AUCTION_HOUSE_SHOW") end,
      function(client)
        client:fire("PLAYER_INTERACTION_MANAGER_FRAME_SHOW", client.env.Enum.PlayerInteractionType.Auctioneer)
      end,
    }) do
      local client, API = start(priceData())
      open(client)
      equal(price(API, 2589), 25)
    end
  end)

  test("Blackwater: other windows change nothing", function()
    local client, API = start(priceData())
    client:fire("PLAYER_INTERACTION_MANAGER_FRAME_SHOW", client.env.Enum.PlayerInteractionType.Merchant)
    equal(price(API, 2589), 19)
    client:scan({ ["2589"] = { 15, 1 } })
    equal(client:savedTable()["2589"].m, 15)
  end)

  test("Blackwater: the selling tab suggests the open house's price", function()
    local client = start(priceData())
    client:openAuctioneer("Horde")
    equal(client:sellingPrice("item:2589"), 19)
    equal(client:sellingPrice("item:2592"), 300)
    equal(client:sellingPrice(TUNIC:format(12726)), 41000)
    client:closeAuctioneer()
    client:openAuctioneer(nil)
    equal(client:sellingPrice("item:2589"), 25)
    equal(client:sellingPrice(TUNIC:format(12726)), 90000)
    -- Without a Blackwater price: nothing for a plain item, the vendor price for gear.
    equal(client:sellingPrice("item:2592"), 0)
    equal(client:sellingPrice("item:15231"), nil)
  end)

  local SCAN = { ["2589"] = { 27, 60 }, ["2592"] = { 500, 2 }, ["4"] = { 7, 1 }, ["gr:15231:11"] = { 80000, 1 } }

  test("Blackwater: a scan never reaches Auctionator's saved table, whenever the window closes", function()
    local long = Client.copy(SCAN)
    for i = 100001, 101000 do long[tostring(i)] = { i, 1 } end -- enough for several steps
    local without = start(false)
    local ways = {
      ["before the processing"] = function(client)
        client:openAuctioneer(nil)
        client:closeAuctioneer()
        client:scan(long)
      end,
      ["right after it started"] = function(client)
        client:openAuctioneer(nil)
        client:startScan(long)
        client:closeAuctioneer()
      end,
      ["during it"] = function(client)
        client:openAuctioneer(nil)
        client:startScan(long)
        client:runTimers(1)
        assert(#client.timers > 0, "the scan is already over")
        client:closeAuctioneer()
        client:runTimers()
      end,
      ["after it"] = function(client)
        client:openAuctioneer(nil)
        client:scan(long)
        client:closeAuctioneer()
      end,
    }
    for name, play in pairs(ways) do
      local client, API = start(priceData())
      play(client)
      equal(client:savedTable(), without:savedTable(), name)
      equal(price(API, 2589), 19, name)
      equal(price(API, 4), nil, name)
      client:openAuctioneer(nil)
      for key, entry in pairs(long) do
        equal(client.env.Auctionator.Database:GetPrice(key), entry[1], name)
      end
      equal(price(API, 4306), 210, name)
      equal(client:logout(), Client.copy(start(false):logout()), name)
    end
  end)

  test("Blackwater: a faction scan is saved as Auctionator alone does, and Blackwater doesn't notice", function()
    local function play(client)
      client:openAuctioneer("Horde")
      client:startScan(SCAN)
      client:closeAuctioneer()
      client:runTimers()
    end
    local with, API = start(priceData())
    local without = start(false)
    play(with)
    play(without)
    equal(price(API, 2589), 27)
    equal(with:savedTable(), without:savedTable())
    with:openAuctioneer(nil)
    equal(price(API, 2589), 25)
    equal(price(API, 4), nil)
    equal(with:logout(), without:logout())
  end)

  test("Blackwater: after its auctioneer, a faction auctioneer counts for the faction again", function()
    local client, API = start(priceData())
    client:openAuctioneer(nil)
    client:closeAuctioneer()
    client:openAuctioneer("Horde")
    client:scan({ ["4"] = { 7, 1 } })
    equal(client:savedTable()["4"].m, 7)
    equal(price(API, 4), 7)
  end)

  test("Blackwater: before any auctioneer, prices count for the faction", function()
    local client = start(priceData())
    client:scan({ ["4"] = { 7, 1 } })
    equal(client:savedTable()["4"].m, 7)
  end)

  test("Blackwater: an auctioneer who is not of the own faction is never the faction's", function()
    local client, API = start(priceData())
    client:openAuctioneer("Alliance")
    equal(price(API, 2589), 25)
    client:scan({ ["2589"] = { 1, 1 } })
    equal(client:savedTable()["2589"].m, 120)
  end)

  test("Blackwater: the item count stays that of the faction's saved table", function()
    local client, _, database = start(priceData())
    local count = database:GetItemCount()
    client:openAuctioneer(nil)
    equal(database:GetItemCount(), count)
    client:scan(SCAN)
    client:scan({ ["5"] = { 8, 1 }, ["6"] = { 9, 1 } })
    equal(database:GetItemCount(), count)
  end)

  test("Blackwater: logging out with its window open leaves Auctionator with its own saved table", function()
    local client, _, database = start(priceData())
    client:openAuctioneer(nil)
    client:scan(SCAN)
    local saved = client:savedTable()
    client:logout()
    equal(database.db == saved, true)
  end)

  test("Blackwater: own scans outlast a relog, for both factions, but not in another ruleset or region", function()
    local first = start(priceData())
    first:openAuctioneer(nil)
    first:scan(SCAN)
    local function blackwater(client, API)
      client:openAuctioneer(nil)
      return { price(API, 2589), price(API, 2592), price(API, 4), price(API, 4306) }
    end
    first.now = NOW + DAY
    local later = { now = NOW + DAY }
    equal(blackwater(relog(first, priceData(), later)), { 27, 500, 7, 210 })
    equal(blackwater(relog(first, priceData(), { now = NOW, faction = "Alliance" })), { 27, 500, 7, 210 })
    equal(blackwater(relog(first, priceData(), { now = NOW, rules = { RPRuleset = true } })), {})
    equal(blackwater(relog(first, priceData(nil, { region = "US" }), { now = NOW, region = 1 })), { 25, nil, nil, 210 })
  end)

  test("Blackwater: own scans survive a character that has nothing to do with them", function()
    local first = start(priceData())
    first:openAuctioneer(nil)
    first:scan(SCAN)
    local other = relog(first, priceData(), { rules = {} })
    local client, API = relog(other, priceData())
    client:openAuctioneer(nil)
    equal(price(API, 2589), 27)
  end)

  test("Blackwater: in each house, the newer of scan and snapshot wins after a relog", function()
    for _, auctioneer in ipairs({ "Horde", "Blackwater" }) do
      local function afterRelog(snapshot, change)
        local client = start(priceData())
        client:openAuctioneer(auctioneer == "Horde" and "Horde" or nil)
        client:scan({ ["2592"] = { 777, 1 } })
        client:logout()
        if change then change(client.env) end
        local items = { [2592] = { 300, 2540 } }
        local API
        client, API = start(priceData({ house("Horde", items, snapshot), house("Blackwater", items, snapshot) }),
          { after = client, now = NOW + 600 })
        client:openAuctioneer(auctioneer == "Horde" and "Horde" or nil)
        return price(API, 2592)
      end
      equal(afterRelog(NOW - 3600), 777, auctioneer .. ", older snapshot")
      equal(afterRelog(NOW + 300), 300, auctioneer .. ", newer snapshot")
      equal(afterRelog(NOW - 3600, function(env)
        for _, entry in pairs(env.IMPORTATOR_SAVED.houses) do entry.times = {} end
      end), 300, auctioneer .. ", no time")
    end
  end)

  -- Everything in Importator's saved file, unpacked.
  local function ownFile(client)
    local result = {}
    for name, entry in pairs(client.env.IMPORTATOR_SAVED.houses) do
      result[name] = {}
      for field, parts in pairs(entry) do
        result[name][field] = {}
        for _, part in ipairs(parts) do
          for k, v in pairs(client.env.C_EncodingUtil.DeserializeCBOR(part)) do result[name][field][k] = v end
        end
      end
    end
    return result
  end

  test("Blackwater: the saved file holds scans only, and old times are dropped at login", function()
    local client = start(priceData())
    client:openAuctioneer("Horde")
    client:scan({ ["2592"] = { 290, 1 } })
    client:openAuctioneer(nil)
    client:scan({ ["2589"] = { 27, 60 } })
    client:logout()
    equal(ownFile(client), {
      ["EU PvP Horde"] = { prices = {}, times = { ["2592"] = NOW } },
      ["EU PvP Blackwater"] = {
        prices = { ["2589"] = { m = 27, l = {}, h = { ["2540"] = 27 }, a = { ["2540"] = 60 } } },
        times = { ["2589"] = NOW },
      },
    })
    -- An hour later there are newer snapshots.
    local newer = { house("Horde", HORDE, NOW + 1800), house("Blackwater", BLACKWATER, NOW + 1800) }
    local next = relog(client, priceData(newer), { now = NOW + 3600 })
    next:logout()
    local file = ownFile(next)
    equal(file["EU PvP Horde"].times, {})
    equal(file["EU PvP Blackwater"].times, {})
    equal(file["EU PvP Blackwater"].prices["2589"].m, 27)
  end)

  test("Blackwater: an addon with its own copy of the prices is told when the market changes", function()
    local client, API = start(priceData())
    local copy, told = price(API, 2589), 0
    API.RegisterForDBUpdate("test", function()
      copy, told = price(API, 2589), told + 1
    end)
    client:openAuctioneer("Horde")
    client:closeAuctioneer()
    equal({ copy, told }, { 19, 0 })
    client:openAuctioneer(nil)
    equal({ copy, told }, { 25, 1 })
    client:closeAuctioneer()
    equal({ copy, told }, { 19, 2 })
  end)

  test("Blackwater: scans stay apart without usable snapshot prices", function()
    local old = NOW - 31 * DAY
    local without = start(false)
    for name, data in pairs({
      missing = "none",
      ["no houses"] = priceData({}),
      ["another region"] = priceData(nil, { region = "US" }),
      outdated = priceData({ house("Horde", HORDE, old), house("Blackwater", BLACKWATER, old) }),
      ["faction only"] = priceData({ house("Horde", HORDE) }),
    }) do
      if data == "none" then data = nil end
      local client, API = start(data)
      client:openAuctioneer(nil)
      equal(price(API, 2589), nil, name)
      client:scan(SCAN)
      equal(price(API, 2589), 27, name)
      client:closeAuctioneer()
      equal(price(API, 2589), name == "faction only" and 19 or 120, name)
      equal(client:savedTable(), without:savedTable(), name)
      equal(client.chat, {}, name)
      client, API = relog(client, data)
      client:openAuctioneer(nil)
      equal(price(API, 2589), 27, name)
    end
  end)

  test("Blackwater: its prices are used even if the faction has none", function()
    local client, API = start(priceData({ house("Blackwater", BLACKWATER) }))
    equal(price(API, 2589), 120)
    client:openAuctioneer(nil)
    equal(price(API, 2589), 25)
  end)

  test("Blackwater: unusable data costs the prices and one chat line, but scans stay apart", function()
    local function broken() return { [2589] = { 98, 2540, "not a history" } } end
    local badHorde, badBlackwater = house("Horde", HORDE), house("Blackwater", BLACKWATER)
    badHorde.items, badBlackwater.items = broken, broken
    for name, case in pairs({
      ["another format"] = { priceData(nil, { format = 2 }), 120, nil },
      ["bad faction house"] = { priceData({ badHorde, house("Blackwater", BLACKWATER) }), 120, 25 },
      ["bad Blackwater house"] = { priceData({ house("Horde", HORDE), badBlackwater }), 19, nil },
      ["both bad"] = { priceData({ badHorde, badBlackwater }), 120, nil },
    }) do
      local client, API = start(case[1])
      equal(#client.chat, 1, name)
      assert(client.chat[1]:find("Importator"), client.chat[1])
      equal(price(API, 2589), case[2], name)
      client:openAuctioneer(nil)
      equal(price(API, 2589), case[3], name)
      client:scan({ ["2589"] = { 27, 60 } })
      equal(price(API, 2589), 27, name)
      equal(client:savedTable()["2589"].m, 120, name)
    end
  end)

  test("Blackwater: outside the EU and US, nothing happens", function()
    local client = start(priceData(), { region = 2 })
    equal(client.env.Auctionator.Database.db == client:savedTable(), true)
    client:openAuctioneer(nil)
    client:scan({ ["4"] = { 7, 1 } })
    equal(client:savedTable()["4"].m, 7)
    client:logout()
    equal(client.env.IMPORTATOR_SAVED, nil)
    equal(client.chat, {})
  end)

  test("Blackwater: a damaged saved file is replaced without an error", function()
    local client = start(priceData())
    client:logout()
    for _, damage in ipairs({ "broken", { format = 1, houses = { ["EU PvP Blackwater"] = "broken" } } }) do
      client.env.IMPORTATOR_SAVED = damage
      local next, API = start(priceData(), { after = client })
      equal(next.chat, {})
      next:openAuctioneer(nil)
      equal(price(API, 2589), 25)
      next:scan({ ["2589"] = { 27, 60 } })
      next, API = relog(next, priceData())
      next:openAuctioneer(nil)
      equal(price(API, 2589), 27)
    end
  end)

  test("Blackwater: with Auctionator's price recording off, nothing is saved", function()
    local client = start(priceData())
    client:openAuctioneer(nil)
    client:scan(SCAN)
    client:logout()
    local before = Client.copy(client.env.IMPORTATOR_SAVED)
    local function set(auctionator, value) auctionator.Config.Set(auctionator.Config.Options.NO_PRICE_DATABASE, value) end
    local off = { change = function(auctionator) set(auctionator, true) end }
    off.after = client
    local API
    client, API = start(priceData(), off)
    equal(price(API, 2589), 19)
    client:openAuctioneer(nil)
    equal(price(API, 2589), 25)
    client:scan({ ["4"] = { 7, 1 } })
    equal(price(API, 4), 7)
    set(client.env.Auctionator, false) -- Auctionator only looks at this when it starts
    client:logout()
    equal(client.env.IMPORTATOR_SAVED, before, "another character may still record")
    equal(client.chat, {})
  end)

  test("Blackwater: turning price recording off while playing leaves the saved file alone", function()
    local client = start(priceData())
    client:openAuctioneer(nil)
    client:scan(SCAN)
    client = relog(client, priceData())
    local before = Client.copy(client.env.IMPORTATOR_SAVED)
    client:openAuctioneer(nil)
    client:scan({ ["4"] = { 99, 1 } })
    local auctionator = client.env.Auctionator -- what /auctionator nopricedb does
    auctionator.Config.Set(auctionator.Config.Options.NO_PRICE_DATABASE, true)
    client.env.AUCTIONATOR_PRICE_DATABASE = nil
    auctionator.Variables.InitializeDatabase()
    equal(price(auctionator.API.v1, 4), nil)
    client:logout()
    equal(client.env.IMPORTATOR_SAVED, before)
  end)

  -- Auctionator does this in its selling tab when the first auction has no buyout and no bids.
  test("Blackwater: a price that isn't there doesn't damage what was scanned before", function()
    local client, API, database = start(priceData())
    client:openAuctioneer(nil)
    client:scan(SCAN)
    database:SetPrice("4", nil)
    database:SetPrice("5", nil)
    equal(price(API, 4), 7)
    client, API = relog(client, priceData())
    client:openAuctioneer(nil)
    equal({ price(API, 4), price(API, 5), price(API, 2589) }, { 7, nil, 27 })
  end)

  test("Blackwater: a row without a price in Auctionator's table doesn't stop Importator", function()
    local function play(client)
      client:openAuctioneer("Horde")
      client:scan({ ["2997"] = { 850, 1 } })
      for _, key in ipairs({ "2589", "2997", "5" }) do
        equal(pcall(client.env.Auctionator.Database.SetPrice, client.env.Auctionator.Database, key, nil), false)
      end
    end
    local with, without = start(priceData()), start(false)
    play(with)
    play(without)
    equal(with:savedTable(), without:savedTable())
    equal(with:savedTable()["2997"].m, nil)
    local client, API = relog(with, priceData())
    equal(client.chat, {})
    equal(price(API, 2589), 19)
    equal({ price(API, 2997), price(API, 5) }, {})
  end)

  test("Blackwater: own scans survive Auctionator rebuilding its database, also with the window open", function()
    local client, API = start(priceData())
    client:openAuctioneer(nil)
    client:scan(SCAN)
    client.env.Auctionator.Variables.InitializeDatabase()
    equal(price(API, 2589), 27)
    client:scan({ ["2589"] = { 28, 1 } })
    equal(price(API, 2589), 28)
    client:closeAuctioneer()
    equal(price(API, 2589), 19)
    equal(client:savedTable()["2589"].m, 120)
    equal(client.chat, {})
  end)

  test("Blackwater: an update installed while the game runs waits for a restart", function()
    -- The game keeps the old list of files until then, so the new ones are missing after a /reload.
    local client = Client.new(T.auctionator, { saved = SAVED, items = ITEMS })
    client.env.IMPORTATOR_DATA = priceData()
    local ns = {}
    for _, file in ipairs({ "House.lua", "Merge.lua", "Attach.lua" }) do
      client:load(T.repo .. "/addon/Importator/" .. file, "Importator", ns)
    end
    client:login()
    equal(#client.chat, 1)
    assert(client.chat[1]:find("[Rr]estart the game"), client.chat[1])
    equal(client.env.Auctionator.Database.db == client:savedTable(), true)
    client:openAuctioneer(nil)
    equal(price(client.env.Auctionator.API.v1, 2589), 120)
    equal(client:logout(), start(false):logout())
  end)
end
