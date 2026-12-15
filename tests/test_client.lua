-- SPDX-License-Identifier: GPL-3.0-or-later
-- Auctionator on its own. If these fail, the stand-ins or the installed
-- Auctionator changed, and the other results mean little.

return function(T)
  local Client, test, equal = T.Client, T.test, T.equal
  local API = function(client) return client.env.Auctionator.API.v1 end

  test("Auctionator alone: a saved price is reported with its age", function()
    local client = Client.new(T.auctionator, {
      saved = { ["2589"] = { m = 120, l = {}, h = { ["2537"] = 120 }, a = { ["2537"] = 5 } } },
    })
    client:login()
    equal(API(client).GetAuctionPriceByItemID("test", 2589), 120)
    equal(API(client).GetAuctionAgeByItemID("test", 2589), 3)
    equal(API(client).GetAuctionPriceByItemID("test", 2592), nil)
    equal(client.chat, {})
  end)

  test("Auctionator alone: a scan is reported and saved", function()
    local client = Client.new(T.auctionator)
    client:login()
    client:scan({ ["2589"] = { 95, 340 } })
    equal(API(client).GetAuctionPriceByItemID("test", 2589), 95)
    equal(client:logout()["2589"], { m = 95, l = {}, h = { ["2540"] = 95 }, a = { ["2540"] = 340 } })
  end)

  test("Auctionator alone: a suffixed link finds its own row", function()
    local client = Client.new(T.auctionator, {
      items = { [15231] = { name = "Tracker's Tunic", gear = true } },
      saved = { ["gr:15231:11"] = { m = 41000, l = {}, h = { ["2540"] = 41000 }, a = {} } },
    })
    client:login()
    equal(API(client).GetAuctionPriceByItemLink("test", "item:15231::::::::14:1485::1:1:12726:::::"), 41000)
  end)

  test("Auctionator alone: the day follows local time", function()
    local evening = Client.EPOCH + 2540 * 86400 + 2 * 3600 -- 02:00 UTC is still the day before in California
    local client = Client.new(T.auctionator, { now = evening, utcOffset = -8 * 3600 })
    client:login()
    client:scan({ ["2589"] = { 95 } })
    equal(client:logout()["2589"].h, { ["2539"] = 95 })
  end)
end
