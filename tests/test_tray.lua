-- SPDX-License-Identifier: GPL-3.0-or-later
-- The file importer-tray must write for its reference prices, as Auctionator sees it.

return function(T)
  local Client, test, equal = T.Client, T.test, T.equal
  local NOON = Client.EPOCH + 2540 * 86400 + 12 * 3600

  local function login(opts)
    opts.region = opts.region or 1
    opts.now = opts.now or NOON
    opts.items = { [15210] = { name = "Axe", gear = true }, [15231] = { name = "Sword", gear = true } }
    local client = Client.new(T.auctionator, opts)
    client:load(T.repo .. "/crates/tray/tests/reference/Data.lua")
    client:loadAddon(T.repo .. "/addon/Importator", "Importator")
    client:login()
    equal(client.chat, {})
    return client.env.Auctionator.API.v1, client.env.Auctionator.Database
  end

  test("tray: prices and ages of every kind of item reach Auctionator", function()
    local API = login({ faction = "Horde" })
    local function byID(id) return { API.GetAuctionPriceByItemID("test", id), API.GetAuctionAgeByItemID("test", id) } end
    equal(byID(2589), { 98, 0 }, "seen today")
    equal(byID(19726), { 51000, 5 }, "not listed today")
    equal(byID(2592), { 700, 20 }, "last seen on the oldest day")
    equal(byID(7), { 99999999999, 0 }, "a price beyond 32 bits")
    equal(byID(8766), {}, "too old")
    local function byLink(link)
      return { API.GetAuctionPriceByItemLink("test", link), API.GetAuctionAgeByItemLink("test", link) }
    end
    equal(byLink("item:15231::::::::::::1:12721"), { 41000, 0 }, "suffixed")
  end)

  test("tray: the daily history reaches Auctionator", function()
    local _, database = login({ faction = "Horde" })
    local function history(key)
      local days = {}
      for i, entry in ipairs(database:GetPriceHistory(key)) do
        days[i] = { entry.minSeen, entry.maxSeen, entry.available }
      end
      return days
    end
    equal(history("2589"), { { 95, 110, 340 }, { 90, 104, 512 }, { 88, 101, 420 } })
    equal(history("19726"), { { 50000, 52000, 3 }, { 49000, 49500, 2 } })
    equal(#history("4306"), 21)
  end)

  test("tray: each faction gets its own house", function()
    equal(login({ faction = "Alliance" }).GetAuctionPriceByItemID("test", 2589), 120)
    equal(login({ faction = "Horde", rules = {} }).GetAuctionPriceByItemID("test", 2589), nil, "another ruleset")
    equal(login({ faction = "Horde", region = 3 }).GetAuctionPriceByItemID("test", 2589), nil, "another region")
  end)

  test("tray: an emptied file changes nothing", function()
    local client = Client.new(T.auctionator, { region = 1, now = NOON, saved = { ["2589"] = { m = 5, h = { ["2540"] = 5 } } } })
    client.env.IMPORTATOR_DATA = { format = 1, region = "US", written = NOON, houses = {} }
    client:loadAddon(T.repo .. "/addon/Importator", "Importator")
    client:login()
    equal(client.chat, {})
    equal(client.env.Auctionator.API.v1.GetAuctionPriceByItemID("test", 2589), 5)
  end)
end
