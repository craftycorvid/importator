-- SPDX-License-Identifier: GPL-3.0-or-later
-- Made-up prices for testing Importator by hand, in the format importer-tray
-- will write. The real file contains plain numbers; this one works out its days
-- from the clock, so it never goes out of date.

local today = math.floor((time() - 1577836800) / 86400) -- days since 1 January 2020 UTC

local function Items()
  return {
    -- Linen Cloth: on every auction house, at a price nobody asks.
    [2589] = { 1234567, today, "1234567,1300000,340;1200000,1250000,310;;1100000,1150000,512" },
    -- Fiery Core, Lava Core and Bloodvine: tradable, but rarely if ever listed.
    [17010] = { 123456, today, "120000,130000,12;110000,118000,9;100000,109000,15;90000,99000,20" },
    [17011] = { 234567, today },
    [19726] = { 345678, today - 5, "345678,350000,3;340000,344000,4" }, -- last seen 5 days ago
    -- Gear with a suffix ("of Spirit"), and the lowest price of any version.
    ["15231:12730"] = { 654321, today },
    [15231] = { 543210, today },
  }
end

local function BlackwaterItems()
  return {
    [2589] = { 2234567, today, "2234567,2300000,34" },
    [17011] = { 334567, today - 3 }, -- last seen 3 days ago
    ["15231:12730"] = { 754321, today },
  }
end

IMPORTATOR_DATA = {
  format = 1,
  region = "US", -- change to "EU" when playing there
  written = time(),
  houses = {
    { id = 110, ruleset = "PvP", faction = "Alliance", snapshot = time() - 3600, items = Items },
    { id = 113, ruleset = "PvP", faction = "Horde", snapshot = time() - 3600, items = Items },
    { id = 116, ruleset = "PvP", faction = "Blackwater", snapshot = time() - 3600, items = BlackwaterItems },
  },
}
