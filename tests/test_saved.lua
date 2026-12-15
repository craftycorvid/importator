-- SPDX-License-Identifier: GPL-3.0-or-later
-- Importator's own saved file: what it keeps, and what it makes of a bad one.

return function(T)
  local Client, test, equal = T.Client, T.test, T.equal
  local DAY = 86400
  local NOW = Client.EPOCH + 2540 * DAY + 12 * 3600

  local function row(price) return { m = price, l = {}, h = { ["2540"] = price }, a = { ["2540"] = 3 } } end

  -- A namespace with the file's functions, in a client with this saved variable.
  local function open(saved)
    local client, ns = Client.new(T.auctionator), {}
    client:load(T.repo .. "/addon/Importator/Merge.lua", "Importator", ns)
    client:load(T.repo .. "/addon/Importator/Saved.lua", "Importator", ns)
    client.env.IMPORTATOR_SAVED = saved
    return ns, client
  end
  local EMPTY = { prices = {}, times = {} }

  test("saved: prices and times come back, and nothing is stored as a plain table", function()
    local ns, client = open(nil)
    equal(ns.LoadHouse("US PvP Blackwater"), EMPTY)
    local entry = { prices = { ["2589"] = row(55), ["gr:15231:11"] = row(7) }, times = { ["2589"] = NOW } }
    ns.SaveHouse("US PvP Blackwater", entry)
    equal(ns.LoadHouse("US PvP Blackwater"), entry)
    local saved = client.env.IMPORTATOR_SAVED
    equal(saved.format, 1)
    for _, parts in pairs(saved.houses["US PvP Blackwater"]) do
      for _, part in ipairs(parts) do equal(type(part), "string") end
    end
  end)

  test("saved: more than one part", function()
    local ns, client = open(nil)
    local entry = { prices = {}, times = {} }
    for i = 1, 25000 do entry.times[tostring(i)] = NOW + i end
    ns.SaveHouse("US PvP Horde", entry)
    equal(#client.env.IMPORTATOR_SAVED.houses["US PvP Horde"].times, 3)
    equal(ns.LoadHouse("US PvP Horde"), entry)
  end)

  test("saved: other houses stay as they are", function()
    local ns, client = open(nil)
    ns.SaveHouse("US PvP Blackwater", { prices = { ["2589"] = row(55) }, times = {} })
    local before = Client.copy(client.env.IMPORTATOR_SAVED.houses["US PvP Blackwater"])
    ns.SaveHouse("EU PvP Blackwater", { prices = { ["2589"] = row(99) }, times = {} })
    equal(client.env.IMPORTATOR_SAVED.houses["US PvP Blackwater"], before)
    equal(ns.LoadHouse("EU PvP Blackwater").prices["2589"].m, 99)
    equal(ns.LoadHouse("US RP Blackwater"), EMPTY)
  end)

  test("saved: a file that isn't in the expected form is replaced", function()
    for name, saved in pairs({
      text = "broken", number = 5, empty = {}, ["no format"] = { houses = {} }, ["no houses"] = { format = 1 },
      ["another format"] = { format = 2, houses = { ["US PvP Blackwater"] = {} } },
      ["houses is text"] = { format = 1, houses = "broken" },
    }) do
      local ns, client = open(saved)
      equal(ns.LoadHouse("US PvP Blackwater"), EMPTY, name)
      ns.SaveHouse("US PvP Blackwater", { prices = { ["2589"] = row(55) }, times = {} })
      equal(ns.LoadHouse("US PvP Blackwater").prices["2589"].m, 55, name)
      equal(client.env.IMPORTATOR_SAVED.format, 1, name)
    end
  end)

  test("saved: a damaged entry starts over without touching the others", function()
    local good = { prices = { ["2589"] = row(55) }, times = { ["2589"] = NOW } }
    local ns, client = open(nil)
    local pack = function(value) return { client.env.C_EncodingUtil.SerializeCBOR(value) } end
    for name, entry in pairs({
      ["text"] = "broken", ["nothing in it"] = {}, ["no parts"] = { prices = "broken", times = {} },
      ["a part that isn't text"] = { prices = { {} }, times = {} },
      ["a part that can't be read"] = { prices = { "garbage" }, times = {} },
      ["a part that holds text"] = { prices = pack("text"), times = {} },
      ["a row without a price"] = { prices = pack({ ["1"] = { l = {}, h = {}, a = {} } }), times = {} },
      ["a row without lows"] = { prices = pack({ ["1"] = { m = 1, h = {}, a = {} } }), times = {} },
      ["a day that isn't a number"] = { prices = pack({ ["1"] = { m = 1, l = {}, h = { monday = 1 }, a = {} } }), times = {} },
      ["a day's price that isn't a number"] = { prices = pack({ ["1"] = { m = 1, l = {}, h = { ["2540"] = "x" }, a = {} } }), times = {} },
      ["a time that isn't a number"] = { prices = {}, times = pack({ ["1"] = "noon" }) },
      ["a key that isn't text"] = { prices = {}, times = pack({ [1] = 5 }) },
    }) do
      ns.SaveHouse("US PvP Horde", good)
      client.env.IMPORTATOR_SAVED.houses["US PvP Blackwater"] = entry
      equal(ns.LoadHouse("US PvP Blackwater"), EMPTY, name)
      equal(ns.LoadHouse("US PvP Horde"), good, name)
    end
    -- Reading can also fail with an error.
    client.env.C_EncodingUtil.DeserializeCBOR = function() error("broken") end
    equal(ns.LoadHouse("US PvP Horde"), EMPTY)
  end)

  test("saved: one bad row or time costs only itself", function()
    local ns, client = open(nil)
    local pack = function(value) return client.env.C_EncodingUtil.SerializeCBOR(value) end
    client.env.IMPORTATOR_SAVED = { format = 1, houses = { ["US PvP Blackwater"] = {
      prices = { pack({ ["1"] = row(5), ["2"] = { l = {}, h = {}, a = {} } }), "garbage", pack({ ["3"] = row(6) }) },
      times = { pack({ ["1"] = NOW, ["2"] = "noon" }) },
    } } }
    equal(ns.LoadHouse("US PvP Blackwater"), { prices = { ["1"] = row(5), ["3"] = row(6) }, times = { ["1"] = NOW } })
  end)

  test("saved: times that no longer matter are dropped", function()
    local ns = open(nil)
    local function tidy(times, snapshot)
      ns.TidyTimes(times, snapshot, NOW)
      return times
    end
    equal(tidy({ old = NOW - 7200, same = NOW - 3600, new = NOW - 60, now = NOW, future = NOW + 60 }, NOW - 3600),
      { new = NOW - 60, now = NOW })
    equal(tidy({ month = NOW - 31 * DAY, week = NOW - 7 * DAY, future = NOW + 60 }, nil), { week = NOW - 7 * DAY })
  end)
end
