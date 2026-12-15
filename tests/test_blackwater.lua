-- SPDX-License-Identifier: GPL-3.0-or-later
-- Working beside the installed BlackwaterForever, which keeps prices recorded
-- at a Blackwater auctioneer out of Auctionator's database.

return function(T)
  local Client, test, equal = T.Client, T.test, T.equal
  local NOW = Client.EPOCH + 2540 * 86400 + 12 * 3600
  local PRICES = T.addons .. "/BlackwaterForever/Core/Prices.lua"

  local function start(withImportator)
    local client = Client.new(T.auctionator, {
      saved = { ["2589"] = { m = 120, l = {}, h = { ["2537"] = 120 }, a = { ["2537"] = 5 } } },
    })
    client:load(PRICES, "BlackwaterForever", {})
    if withImportator then
      client.env.IMPORTATOR_DATA = { format = 1, region = "EU", written = NOW, houses = {
        { id = 113, ruleset = "PvP", faction = "Horde", snapshot = NOW - 3600,
          items = function() return { [2589] = { 98, 2540 }, [2592] = { 300, 2540 } } end },
      } }
      client:loadAddon(T.repo .. "/addon/Importator", "Importator")
    end
    client:login()
    return client, client.env.Auctionator.API.v1
  end

  test("BlackwaterForever: Blackwater prices reach neither the faction price nor the saved table", function()
    local file = io.open(PRICES, "rb")
    if not file then T.skip("BlackwaterForever is not installed beside Auctionator") end
    file:close()

    local with, API = start(true)
    local without = start(false)
    assert(with.env.Auctionator.Database.db ~= with:savedTable(), "Importator did not attach")
    for _, client in ipairs({ with, without }) do
      client:openAuctioneer(nil)
      client:scan({ ["2589"] = { 55, 1 }, ["4"] = { 7, 1 } })
    end
    equal(API.GetAuctionPriceByItemID("test", 2589), 98)
    equal(API.GetAuctionPriceByItemID("test", 2592), 300)
    equal(API.GetAuctionPriceByItemID("test", 4), nil)
    equal(with.env.BlackwaterForever.GetPrice(2589), 55)
    equal(with.env.BlackwaterForeverDB, without.env.BlackwaterForeverDB)
    equal(with:savedTable(), without:savedTable())

    -- Back at the faction's own auctioneer, scans count again.
    for _, client in ipairs({ with, without }) do
      client:openAuctioneer("Horde")
      client:scan({ ["2589"] = { 130, 2 } })
    end
    equal(API.GetAuctionPriceByItemID("test", 2589), 130)
    equal(with.env.BlackwaterForever.GetPrice(2589), 55)
    equal(with:logout(), without:logout())
  end)
end
