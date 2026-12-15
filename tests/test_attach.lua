-- SPDX-License-Identifier: GPL-3.0-or-later
-- The whole addon, loaded from its TOC, working with the installed Auctionator.

return function(T)
  local Client, test, equal, same = T.Client, T.test, T.equal, T.same
  local DAY = 86400
  local NOW = Client.EPOCH + 2540 * DAY + 12 * 3600
  local TUNIC = "item:15231::::::::14:1485::1:1:%d:::::"

  local function items()
    return {
      [2589] = { 98, 2540, "95,110,340;;90,104,512" },
      [2592] = { 300, 2540 },
      [2996] = { 60, 2535 },
      [15231] = { 21000, 2540 },
      ["15231:12726"] = { 41000, 2538 },
      ["15231:12729"] = { 52000, 2540 },
    }
  end
  local function priceData(changes)
    local data = { format = 1, region = "EU", written = NOW, houses = {
      { id = 113, ruleset = "PvP", faction = "Horde", snapshot = NOW - 3600, items = items },
    } }
    for k, v in pairs(changes or {}) do data[k] = v end
    return data
  end
  local SAVED = {
    ["2592"] = { m = 280, l = { ["2536"] = 250 }, h = { ["2536"] = 280 }, a = { ["2536"] = 4 } },
    ["2997"] = { m = 900, l = {}, h = { ["2539"] = 900 }, a = { ["2539"] = 2 } },
  }
  local ITEMS = { [15231] = { name = "Tracker's Tunic", gear = true } }

  -- Starts a client up to the end of login. data = false leaves Importator out.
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

  test("attach: every price function in the API, by item ID", function()
    local client, API = start(priceData())
    equal(API.GetAuctionPriceByItemID("test", 2589), 98)
    equal(API.GetAuctionAgeByItemID("test", 2589), 0)
    equal(API.IsAuctionDataExactByItemID("test", 2589), true)
    equal(API.GetAuctionPriceByItemID("test", 2996), 60)
    equal(API.GetAuctionAgeByItemID("test", 2996), 5)
    equal(API.GetAuctionPriceByItemID("test", 4), nil)
    equal(client.chat, {})
  end)

  test("attach: every price function in the API, by link", function()
    local _, API = start(priceData())
    equal(API.GetAuctionPriceByItemLink("test", "item:2589"), 98)
    equal(API.GetAuctionAgeByItemLink("test", "item:2996"), 5)
    equal(API.IsAuctionDataExactByItemLink("test", "item:2589"), true)
    equal(API.GetAuctionPriceByItemLink("test", TUNIC:format(12726)), 41000)
    equal(API.GetAuctionAgeByItemLink("test", TUNIC:format(12726)), 2)
    equal(API.IsAuctionDataExactByItemLink("test", TUNIC:format(12726)), true)
    for _, bonusID in ipairs({ 12688, 12729 }) do -- both "of Intellect"
      equal(API.GetAuctionPriceByItemLink("test", TUNIC:format(bonusID)), 52000)
    end
    -- A suffix without its own price falls back to the item, and says so.
    equal(API.GetAuctionPriceByItemLink("test", TUNIC:format(12722)), 21000)
    equal(API.IsAuctionDataExactByItemLink("test", TUNIC:format(12722)), false)
  end)

  test("attach: an addon that kept its own reference to the API sees the prices", function()
    local kept
    start(priceData(), { change = function(auctionator) kept = auctionator.API.v1.GetAuctionPriceByItemID end })
    equal(kept("test", 2589), 98)
  end)

  test("attach: Auctionator's own database methods", function()
    local _, _, database = start(priceData())
    equal(database:GetPrice("2589"), 98)
    equal(database:GetFirstPrice({ "gr:2589:1", "2589" }), 98)
    equal(database:GetPriceAge("2996"), 5)
    equal(database:GetMeanPrice("2589", 21), math.floor((95 + 90) / 2))
    equal(database:GetMeanPrice("2996", 21), 60) -- one day, low equal to high
    local history = database:GetPriceHistory("2589")
    equal(#history, 2)
    equal({ history[1].rawDay, history[1].minSeen, history[1].maxSeen, history[1].available }, { 2540, 95, 110, 340 })
    equal({ history[2].rawDay, history[2].minSeen, history[2].maxSeen, history[2].available }, { 2538, 90, 104, 512 })
  end)

  test("attach: addons that read the live table directly see the merged rows", function()
    local client = start(priceData())
    local live = client.env.Auctionator.Database.db
    equal(live["2589"].h, { ["2540"] = 110, ["2538"] = 104 })
    equal(live["2592"].h, { ["2540"] = 300, ["2536"] = 280 })
    equal(live["2997"].m, 900)
  end)

  test("attach: login leaves the saved table exactly as Auctionator alone does", function()
    local with, without = start(priceData()), start(false)
    assert(with.env.Auctionator.Database.db ~= with:savedTable(), "Importator did not attach")
    equal(with:savedTable(), without:savedTable())
    equal(with:logout(), without:logout())
  end)

  test("attach: scans are reported at once and saved exactly as Auctionator alone does", function()
    local function play(client)
      client:scan({ ["2589"] = { 200, 10 }, ["2592"] = { 290, 5 }, ["2997"] = { 850, 1 }, ["4"] = { 7, 1 } })
      client:scan({ ["2589"] = { 150, 30 }, ["2592"] = { 310, 2 } })
      client.env.Auctionator.Database:SetPrice("gr:15231:11", 40000)
    end
    local with, API = start(priceData())
    local without = start(false)
    play(with)
    play(without)
    equal(API.GetAuctionPriceByItemID("test", 2589), 150)
    equal(API.GetAuctionPriceByItemID("test", 2592), 310)
    equal(API.GetAuctionPriceByItemID("test", 2997), 850)
    equal(API.GetAuctionPriceByItemID("test", 4), 7)
    equal(API.GetAuctionPriceByItemLink("test", TUNIC:format(12726)), 40000)
    equal(with:savedTable(), without:savedTable())
    equal(with:logout(), without:logout())
  end)

  test("attach: the item count stays that of the saved table", function()
    local with, without = start(priceData()), start(false)
    equal(with.env.Auctionator.Database:GetItemCount(), without.env.Auctionator.Database:GetItemCount())
    with:scan({ ["4"] = { 7 } })
    without:scan({ ["4"] = { 7 } })
    equal(with.env.Auctionator.Database:GetItemCount(), without.env.Auctionator.Database:GetItemCount())
  end)

  test("attach: an error while Auctionator records a price leaves the merged table in place", function()
    local client, API, database = start(priceData(), { change = function(auctionator)
      local original = auctionator.DatabaseMixin.SetPrice
      auctionator.DatabaseMixin.SetPrice = function(self, key, ...)
        if key == "bad" then error("broken") end
        return original(self, key, ...)
      end
    end })
    local merged = database.db
    local ok, problem = pcall(database.SetPrice, database, "bad", 1)
    equal(ok, false)
    assert(problem:find("broken"), problem)
    equal(database.db == merged, true)
    equal(API.GetAuctionPriceByItemID("test", 2589), 98)
    equal(client:savedTable().bad, nil)
  end)

  test("attach: at logout the live database is the saved table again", function()
    local client, _, database = start(priceData())
    local saved = client:savedTable()
    assert(database.db ~= saved, "Importator did not attach")
    client:logout()
    equal(database.db == saved, true)
  end)

  test("attach: the data is released, and unused houses are never built", function()
    local data = priceData()
    table.insert(data.houses, 1, { id = 110, ruleset = "PvP", faction = "Alliance", snapshot = NOW,
      items = function() error("built a house this character does not use") end })
    local client, API = start(data)
    equal(API.GetAuctionPriceByItemID("test", 2589), 98)
    equal(client.env.IMPORTATOR_DATA, nil)
  end)

  test("attach: prices survive Auctionator rebuilding its database", function()
    local client, API = start(priceData())
    local auctionator, env = client.env.Auctionator, client.env
    local function works()
      equal(API.GetAuctionPriceByItemID("test", 2589), 98)
      client:scan({ ["4"] = { 7, 1 } })
      equal(API.GetAuctionPriceByItemID("test", 4), 7)
      equal(client:savedTable()["2589"], nil)
      equal(client:savedTable()["4"].m, 7)
    end
    auctionator.Variables.InitializeDatabase() -- what /auctionator nopricedb ends with
    works()
    env.AUCTIONATOR_PRICE_DATABASE = nil -- and resetdatabase
    auctionator.Variables.InitializeDatabase()
    works()
    equal(client.chat, {})
  end)

  -- What Auctionator would look like if an update changed something Importator needs.
  local CHANGES = {
    ["InitializeDatabase renamed"] = function(auctionator)
      local variables = auctionator.Variables
      local original = variables.InitializeDatabase
      variables.InitializeDatabase = nil
      variables.InitializeLate = function() original() end
    end,
    ["InitializeDatabase no longer called"] = function(auctionator)
      local original = auctionator.Variables.InitializeDatabase
      auctionator.Variables.InitializeLate = function() original() end
    end,
    ["Variables renamed"] = function(auctionator, client)
      local variables = auctionator.Variables
      auctionator.Variables = nil
      client.frames[1].scripts.OnEvent = function() -- Auctionator's own startup, which knows the new name
        auctionator.Variables = variables
        variables.InitializeLate()
        auctionator.Variables = nil
      end
    end,
    ["Database gone"] = function(auctionator)
      local original = auctionator.Variables.InitializeDatabase
      auctionator.Variables.InitializeDatabase = function()
        original()
        auctionator.Prices, auctionator.Database = auctionator.Database, nil
      end
    end,
    ["Database.db gone"] = function(auctionator)
      auctionator.DatabaseMixin.Init = function(self, prices) self.prices = prices end
    end,
    ["SetPrice gone"] = function(auctionator) auctionator.DatabaseMixin.SetPrice = nil end,
    ["GetItemCount gone"] = function(auctionator) auctionator.DatabaseMixin.GetItemCount = nil end,
    ["SuffixBonusIDs gone"] = function(auctionator) auctionator.Utilities.SuffixBonusIDs = nil end,
    ["SuffixLabels gone"] = function(auctionator)
      local original = auctionator.Variables.InitializeDatabase
      auctionator.Variables.InitializeDatabase = function()
        original()
        auctionator.Utilities.SuffixLabels = nil
      end
    end,
    ["SCAN_DAY_0 gone"] = function(auctionator)
      local original = auctionator.Variables.InitializeDatabase
      auctionator.Variables.InitializeDatabase = function()
        original()
        auctionator.Constants.SCAN_DAY_0 = nil
      end
    end,
  }
  CHANGES["Config.Get gone"] = function(auctionator)
    local original = auctionator.Variables.InitializeDatabase
    auctionator.Variables.InitializeDatabase = function()
      original()
      auctionator.Config.Get = nil
    end
  end
  CHANGES["option for recording gone"] = function(auctionator)
    local original = auctionator.Variables.InitializeDatabase
    auctionator.Variables.InitializeDatabase = function()
      original()
      auctionator.Config.Options.NO_PRICE_DATABASE = nil
    end
  end
  CHANGES["EventBus.Fire gone"] = function(auctionator) auctionator.EventBus.Fire = nil end
  CHANGES["EventBus.RegisterSource gone"] = function(auctionator) auctionator.EventBus.RegisterSource = nil end
  CHANGES["EventBus gone"] = function(auctionator) auctionator.EventBus = nil end
  CHANGES["IncrementalScan gone"] = function(auctionator) auctionator.IncrementalScan = nil end
  CHANGES["PricesProcessed gone"] = function(auctionator) auctionator.IncrementalScan.Events.PricesProcessed = nil end

  for name, change in pairs(CHANGES) do
    test("attach: one chat line and no changes with " .. name, function()
      local with = start(priceData(), { change = change })
      local without = start(false, { change = change })
      equal(#with.chat, 1)
      assert(with.chat[1]:find("^Importator: Auctionator's [%a ]+ has changed%."), with.chat[1])
      equal(with:savedTable(), without:savedTable())
      for _, client in ipairs({ with, without }) do
        client:openAuctioneer(nil)
        local database = client.env.Auctionator.Database
        if database and database.SetPrice and database.db then database:SetPrice("2997", 1, 1) end
      end
      equal(with:savedTable(), without:savedTable())
      local database = with.env.Auctionator.Database
      if database then
        equal(database.db, without.env.Auctionator.Database.db)
        equal(database.SetPrice == with.env.Auctionator.DatabaseMixin.SetPrice, true)
        equal(database.GetItemCount == with.env.Auctionator.DatabaseMixin.GetItemCount, true)
      end
    end)
  end

  test("attach: one chat line and no changes with data it cannot use", function()
    local broken = priceData()
    broken.houses[1].items = function() return { [2589] = { 98, 2540, "not a history" } } end
    for _, data in ipairs({ priceData({ format = 2 }), broken }) do
      local client, API, database = start(data)
      equal(#client.chat, 1)
      assert(client.chat[1]:find("Importator"), client.chat[1])
      equal(database.db == client:savedTable(), true)
      equal(API.GetAuctionPriceByItemID("test", 2589), nil)
      equal(API.GetAuctionPriceByItemID("test", 2997), 900)
    end
  end)

  test("attach: silent and no changes without usable data", function()
    local old = priceData()
    old.houses[1].snapshot = NOW - 31 * DAY
    local cases = { missing = "none", region = priceData({ region = "US" }), house = priceData({ houses = {} }), old = old }
    for name, data in pairs(cases) do
      if data == "none" then data = nil end
      local client, API, database = start(data)
      equal(client.chat, {}, name)
      equal(database.db == client:savedTable(), true, name)
      equal(API.GetAuctionPriceByItemID("test", 2997), 900, name)
    end
  end)

  test("attach: a changed startup is reported even without data, but not outside the EU and US", function()
    local change = CHANGES["InitializeDatabase renamed"]
    equal(#start(nil, { change = change }).chat, 1) -- Blackwater scans can't be kept apart then
    equal(start(priceData(), { change = change, region = 2 }).chat, {})
  end)

  test("attach: entering the world again prints nothing more", function()
    local client = start(priceData({ format = 2 }))
    client:fire("PLAYER_ENTERING_WORLD")
    equal(#client.chat, 1)
  end)
end
