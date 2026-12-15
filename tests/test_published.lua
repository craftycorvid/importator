-- SPDX-License-Identifier: GPL-3.0-or-later
-- The script that compares published prices with an in-game scan.

return function(T)
  local compare = require("compare_published")

  T.test("published: prices seen on the file's own day are read", function()
    local day, prices = compare.prices('{"format":1,"region":"US","id":113,"snapshot":1797344986,"day":2540,"items":{'
      .. '"2589":[98,2540,95,110,340],"15231:12721":[41000,2540],"19726":[51000,2535],"7":[99999999999,2540,1,1,1]}}')
    T.equal(day, 2540)
    T.equal(prices, { ["2589"] = 98, ["7"] = 99999999999 })
  end)

  T.test("published: only plain items from the last scan day are compared", function()
    local rows = {
      ["1"] = { m = 5, h = { ["2540"] = 5 } },
      ["2"] = { m = 6, h = { ["2539"] = 9, ["2540"] = 6 } },
      ["3"] = { m = 7, h = { ["2539"] = 7 } },
      ["4"] = { m = 8, h = { ["2540"] = 8 } },
      ["gr:5:1"] = { m = 9, h = { ["2540"] = 9 } },
      __dbversion = 8,
    }
    local day, scanned = compare.scanned(rows)
    T.equal(day, 2540)
    T.equal(scanned, { ["1"] = 5, ["2"] = 6, ["4"] = 8 })
    local same, both = compare.match(scanned, { ["1"] = 5, ["2"] = 7, ["9"] = 1 })
    T.equal({ same, both }, { 1, 2 })
  end)
end
