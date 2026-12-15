-- SPDX-License-Identifier: GPL-3.0-or-later
-- The hand-written sample and the full-size file both load and reach Auctionator.

return function(T)
  local Client, test, equal = T.Client, T.test, T.equal

  local function login(client)
    client:loadAddon(T.repo .. "/addon/Importator", "Importator")
    client:login()
    equal(client.chat, {})
    return client.env.Auctionator.API.v1
  end

  for _, faction in ipairs({ "Alliance", "Horde" }) do
    test("samples: the hand-written file works for " .. faction .. ", whatever the date", function()
      for _, day in ipairs({ 2540, 2900 }) do
        local client = Client.new(T.auctionator, { region = 1, faction = faction, now = Client.EPOCH + day * 86400 + 12 * 3600,
          items = { [15231] = { name = "Sample", gear = true } } })
        client:loadAddon(T.repo .. "/addon/dev/Importator_Data", "Importator_Data")
        local API = login(client)
        equal(API.GetAuctionPriceByItemID("test", 2589), 1234567)
        equal(API.GetAuctionAgeByItemID("test", 2589), 0)
        equal(API.GetAuctionPriceByItemID("test", 17010), 123456)
        equal(API.GetAuctionAgeByItemID("test", 19726), 5)
        equal(API.GetAuctionPriceByItemLink("test", "item:15231::::::::::::1:12730"), 654321)
        assert(#client.env.Auctionator.Database:GetPriceHistory("17010") >= 3, "no history to show a trend")
        client:openAuctioneer(nil)
        equal(API.GetAuctionPriceByItemID("test", 2589), 2234567)
        equal(API.GetAuctionAgeByItemID("test", 17011), 3)
      end
    end)
  end

  test("samples: the full-size file loads with six houses of about 33,300 rows", function()
    local generate = require("generate_full_size")
    local client = Client.new(T.auctionator)
    local parts = {}
    generate.write(function(text) parts[#parts + 1] = text end, "EU", client.now)
    setfenv(assert(loadstring(table.concat(parts), "=full size")), client.env)()

    local houses = client.env.IMPORTATOR_DATA.houses
    equal(#houses, 6)
    for _, house in ipairs(houses) do
      local rows = 0
      for _ in pairs(house.items()) do rows = rows + 1 end
      equal(rows > 33000 and rows < 34000, true, house.ruleset .. " " .. house.faction .. " rows " .. rows)
    end
    local API = login(client)
    assert(API.GetAuctionPriceByItemID("test", 2589), "no price for Linen Cloth")
    assert(API.GetAuctionPriceByItemID("test", 17010), "no price for Fiery Core")
    equal(#client.env.Auctionator.Database:GetPriceHistory("2589"), 21)
  end)
end
