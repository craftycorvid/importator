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
    return ns.Merge(saved, items, client.env.Auctionator, opts.now)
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

  test("merge: a snapshot day ahead of local time counts as today", function()
    local evening = Client.EPOCH + 2540 * DAY + 2 * 3600
    local merged = merge({}, { [2589] = { 98, 2540, "95,110,340;90,104,512" } },
      { now = evening, utcOffset = -8 * 3600 })
    equal(merged["2589"], { m = 98, l = { ["2539"] = 90 }, h = { ["2539"] = 110 }, a = { ["2539"] = 512 } })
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

  test("merge: a saved row in an unknown layout is an error", function()
    for _, row in ipairs({ "packed text", { 98, 2540 }, { m = 5, l = {} } }) do
      local ok, problem = pcall(merge, { ["2592"] = row }, { [2589] = { 98, 2540 } })
      equal(ok, false)
      assert(problem:find("layout"), problem)
    end
  end)
end
