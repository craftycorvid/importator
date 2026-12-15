-- SPDX-License-Identifier: GPL-3.0-or-later
-- The merge rules from the Phase 1 spec, checked on the merged table itself.

return function(T)
  local Client, test, equal, same = T.Client, T.test, T.equal, T.same
  local DAY = 86400
  local NOW = Client.EPOCH + 2540 * DAY + 12 * 3600

  local function merge(saved, items, opts)
    opts = opts or {}
    opts.now = opts.now or NOW
    local client = Client.new(T.auctionator, opts)
    local ns = {}
    client:load(T.repo .. "/addon/Importator/Merge.lua", "Importator", ns)
    local house = { snapshot = opts.snapshot or opts.now - 3600, items = function() return items end }
    return ns.Merge(saved, house, client.env.Auctionator, opts.now, opts.times or {})
  end

  test("merge: an item only the snapshot knows", function()
    local merged = merge({}, { [2589] = { 98, 2540, "95,110,340;;90,104,512" } })
    equal(merged["2589"], {
      m = 98,
      l = { ["2540"] = 95, ["2538"] = 90 },
      h = { ["2540"] = 110, ["2538"] = 104 },
      a = { ["2540"] = 340, ["2538"] = 512 },
    })
  end)

  test("merge: without history, the price counts as one day", function()
    local merged = merge({}, { [2589] = { 98, 2533 } })
    equal(merged["2589"], { m = 98, l = { ["2533"] = 98 }, h = { ["2533"] = 98 }, a = {} })
  end)

  test("merge: what only Auctionator knows is kept as it is", function()
    local saved = { suffixes = true, version = 2, ["2592"] = { m = 5, l = {}, h = { ["2500"] = 5 }, a = {} } }
    equal(merge(saved, {}), saved)
  end)

  test("merge: a newer snapshot beats an older scan, and history is combined", function()
    local merged = merge(
      { ["2589"] = { m = 500, l = { ["2537"] = 450 }, h = { ["2537"] = 500, ["2536"] = 480 }, a = { ["2537"] = 3 } } },
      { [2589] = { 98, 2540, "95,110,340;;;460,470,9" } })
    equal(merged["2589"], {
      m = 98,
      l = { ["2540"] = 95, ["2537"] = 450, ["2536"] = 480 },
      h = { ["2540"] = 110, ["2537"] = 500, ["2536"] = 480 },
      a = { ["2540"] = 340, ["2537"] = 9 },
    })
  end)

  test("merge: a newer scan keeps its price", function()
    local merged = merge(
      { ["2589"] = { m = 500, l = {}, h = { ["2540"] = 500 }, a = {} } },
      { [2589] = { 98, 2539 } })
    equal(merged["2589"].m, 500)
    equal(merged["2589"].h, { ["2540"] = 500, ["2539"] = 98 })
  end)

  test("merge: on the same day the snapshot wins, with the widest range", function()
    local merged = merge(
      { ["2589"] = { m = 120, l = { ["2540"] = 80 }, h = { ["2540"] = 120 }, a = { ["2540"] = 400 } } },
      { [2589] = { 98, 2540, "95,110,340" } })
    equal(merged["2589"], { m = 98, l = { ["2540"] = 80 }, h = { ["2540"] = 120 }, a = { ["2540"] = 400 } })
  end)

  -- A scan and a snapshot of the same day, with the snapshot taken an hour ago.
  local function price(times, opts)
    opts = opts or {}
    opts.times = times
    local day = tostring(opts.day or 2540)
    return merge({ ["2589"] = { m = 120, l = {}, h = { [day] = 120 }, a = {} } }, { [2589] = { 98, 2540 } }, opts)["2589"].m
  end

  test("merge: on the same day, a scan made after the snapshot wins", function()
    equal(price({ ["2589"] = NOW - 60 }), 120)
    equal(price({ ["2589"] = NOW }), 120)
  end)

  test("merge: on the same day, a scan that isn't known to be newer loses", function()
    equal(price({}), 98, "no time")
    equal(price({ ["2592"] = NOW - 60 }), 98, "only another item's time")
    equal(price({ ["2589"] = NOW - 7200 }), 98, "before the snapshot")
    equal(price({ ["2589"] = NOW - 3600 }), 98, "at the same moment")
    equal(price({ ["2589"] = NOW + 60 }), 98, "in the future")
  end)

  test("merge: a scan after midnight wins, although Auctionator files it under the day before", function()
    local opts = { day = 2539, now = Client.EPOCH + 2540 * DAY + 1800, snapshot = Client.EPOCH + 2540 * DAY + 600 }
    equal(price({ ["2589"] = opts.now - 60 }, opts), 120)
    equal(price({}, opts), 98)
  end)

  test("merge: the time of a scan also counts for suffixed gear", function()
    local saved = { ["gr:15231:11"] = { m = 40000, l = {}, h = { ["2540"] = 40000 }, a = {} } }
    local items = { ["15231:12726"] = { 41000, 2540 } }
    equal(merge(saved, items, { times = { ["gr:15231:11"] = NOW - 60 } })["gr:15231:11"].m, 40000)
    equal(merge(saved, items)["gr:15231:11"].m, 41000)
  end)

  test("merge: a saved row without a price gets the snapshot's, however old that is", function()
    local merged = merge({ ["2589"] = { l = {}, h = { ["2540"] = 120 }, a = {} } }, { [2589] = { 98, 2535 } })
    equal(merged["2589"].m, 98)
    equal(merged["2589"].h, { ["2540"] = 120, ["2535"] = 98 })
  end)

  test("merge: a time without a saved price changes nothing", function()
    equal(merge({}, { [2589] = { 98, 2540 } }, { times = { ["2589"] = NOW, ["4"] = NOW } }), merge({}, { [2589] = { 98, 2540 } }))
  end)

  test("merge: a newer scan still gets the snapshot's history", function()
    local merged = merge({ ["2589"] = { m = 120, l = {}, h = { ["2540"] = 120 }, a = { ["2540"] = 4 } } },
      { [2589] = { 98, 2540, "95,110,340;90,104,512" } }, { times = { ["2589"] = NOW } })
    equal(merged["2589"], {
      m = 120,
      l = { ["2540"] = 95, ["2539"] = 90 },
      h = { ["2540"] = 120, ["2539"] = 104 },
      a = { ["2540"] = 340, ["2539"] = 512 },
    })
  end)

  -- The file counts days in UTC and Auctionator in local time.
  local function at(day, hour) return Client.EPOCH + day * DAY + hour * 3600 end
  local CALIFORNIA, SYDNEY = -8 * 3600, 10 * 3600

  test("merge: in the west, an evening snapshot belongs to the local day", function()
    local merged = merge({}, { [2589] = { 98, 2540, "95,110,340;90,104,512" } },
      { now = at(2540, 2), snapshot = at(2540, 1), utcOffset = CALIFORNIA })
    equal(merged["2589"], {
      m = 98,
      l = { ["2539"] = 95, ["2538"] = 90 },
      h = { ["2539"] = 110, ["2538"] = 104 },
      a = { ["2539"] = 340, ["2538"] = 512 },
    })
  end)

  test("merge: in the west, a scan after midnight beats the evening's snapshot", function()
    local merged = merge( -- scanned at 01:00 local on day 2540; the snapshot is from 16:30 the day before
      { ["2589"] = { m = 500, l = {}, h = { ["2540"] = 500 }, a = {} } },
      { [2589] = { 98, 2540 } },
      { now = at(2540, 20), snapshot = at(2540, 0.5), utcOffset = CALIFORNIA })
    equal(merged["2589"].m, 500)
    equal(merged["2589"].h, { ["2540"] = 500, ["2539"] = 98 })
  end)

  test("merge: in the east, a morning snapshot belongs to the local day", function()
    local merged = merge( -- scanned at 08:00 local on day 2541; the snapshot is from 09:30
      { ["2589"] = { m = 500, l = {}, h = { ["2541"] = 500 }, a = {} } },
      { [2589] = { 98, 2540 } },
      { now = at(2540, 23.8), snapshot = at(2540, 23.5), utcOffset = SYDNEY })
    equal(merged["2589"].m, 98)
    equal(merged["2589"].h, { ["2541"] = 500 })
    equal(merged["2589"].l, { ["2541"] = 98 })
  end)

  test("merge: with a clock that runs behind, the snapshot counts as today", function()
    local merged = merge({}, { [2589] = { 98, 2540 } }, { now = at(2539, 23), snapshot = at(2540, 1) })
    equal(merged["2589"].h, { ["2539"] = 98 })
  end)

  test("merge: snapshot days more than 30 days old are left out", function()
    local merged = merge(
      { ["20"] = { m = 7, l = {}, h = { ["2400"] = 7 }, a = {} } },
      { [10] = { 98, 2511, "98,98,1;97,97,1;96,96,1" }, [20] = { 55, 2509 }, [30] = { 55, 2509 } })
    equal(merged["10"].h, { ["2511"] = 98, ["2510"] = 97 })
    equal(merged["20"], { m = 7, l = {}, h = { ["2400"] = 7 }, a = {} })
    equal(merged["30"], nil)
  end)

  test("merge: suffixed gear uses Auctionator's number", function()
    local merged = merge({}, { ["15231:12726"] = { 41000, 2540 }, [15231] = { 21000, 2540 } })
    equal(merged["gr:15231:11"].m, 41000)
    equal(merged["15231"].m, 21000)
  end)

  test("merge: a suffix name with two numbers is found under both", function()
    for _, bonusID in ipairs({ 12688, 12729 }) do -- both "of Intellect"
      local merged = merge({}, { ["15231:" .. bonusID] = { 41000, 2540 } })
      equal(merged["gr:15231:1"].m, 41000)
      equal(merged["gr:15231:14"].m, 41000)
    end
  end)

  test("merge: rows sharing a suffix name use the later day, then the lower price", function()
    local later = merge({}, { ["15231:12688"] = { 10, 2530 }, ["15231:12729"] = { 41000, 2540 } })
    equal(later["gr:15231:1"].m, 41000)
    equal(later["gr:15231:14"].m, 41000)
    local lower = merge({}, { ["15231:12688"] = { 39000, 2540 }, ["15231:12729"] = { 41000, 2540 } })
    equal(lower["gr:15231:1"].m, 39000)
    equal(lower["gr:15231:14"].m, 39000)
  end)

  test("merge: unknown bonus IDs are skipped", function()
    equal(merge({}, { ["15231:99"] = { 41000, 2540 } }), {})
  end)

  test("merge: the saved table is never changed, not even through the result", function()
    local saved = { version = 2,
      ["2589"] = { m = 500, l = {}, h = { ["2537"] = 500 }, a = { ["2537"] = 3 } },
      ["2592"] = { m = 5, l = {}, h = { ["2500"] = 5 }, a = {} } }
    local before = Client.copy(saved)
    local merged = merge(saved, { [2589] = { 98, 2540, "95,110,340;;;460,470,9" } })
    assert(same(saved, before), "the merge changed the saved table")
    merged["2589"].m, merged["2589"].l["1"], merged["2589"].h["1"], merged["2589"].a["1"] = 1, 1, 1, 1
    assert(same(saved, before), "a merged row is shared with the saved table")
  end)

  test("merge: a saved row in an unknown layout is recognised", function()
    local ns = {}
    Client.new(T.auctionator):load(T.repo .. "/addon/Importator/Merge.lua", "Importator", ns)
    equal(ns.IsKnownLayout({ version = 2, suffixes = true, ["2592"] = { m = 5, l = {}, h = {} } }), true)
    equal(ns.IsKnownLayout({ ["2592"] = { l = {}, h = {} } }), true) -- Auctionator can lose a price
    for _, row in ipairs({ "packed text", { 98, 2540 }, { m = 5, l = {} }, { m = "5", l = {}, h = {} } }) do
      equal(ns.IsKnownLayout({ ["2592"] = row }), false)
    end
  end)
end
