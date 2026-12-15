-- SPDX-License-Identifier: GPL-3.0-or-later
-- Choosing the two houses that match the character.

return function(T)
  local Client, test, equal = T.Client, T.test, T.equal
  local NOW = Client.EPOCH + 2540 * 86400 + 12 * 3600
  local DAY = 86400

  local function house(ruleset, faction, snapshot)
    return { id = ruleset .. " " .. faction, ruleset = ruleset, faction = faction, snapshot = snapshot or NOW - 3600,
      items = function() return {} end }
  end
  local function data(houses, region) return { format = 1, region = region or "EU", written = NOW, houses = houses } end

  local function pick(contents, opts)
    local client = Client.new(T.auctionator, opts)
    local ns = {}
    client:load(T.repo .. "/addon/Importator/House.lua", "Importator", ns)
    local region, ruleset, faction = ns.Place()
    if not region then return "nowhere" end
    local home, blackwater = ns.PickHouses(contents, region, ruleset, faction, NOW)
    return home and home.id, blackwater and blackwater.id
  end

  local ALL = {}
  for _, ruleset in ipairs({ "PvP", "Normal", "Hardcore", "RP", "RP-PvP" }) do
    for _, faction in ipairs({ "Alliance", "Horde", "Blackwater" }) do ALL[#ALL + 1] = house(ruleset, faction) end
  end

  test("house: every ruleset and faction gets its own house", function()
    local rules = {
      ["PvP"] = { PvPRuleset = true },
      ["Normal"] = {},
      ["Hardcore"] = { HardcoreRuleset = true },
      ["RP"] = { RPRuleset = true },
      ["RP-PvP"] = { PvPRuleset = true, RPRuleset = true },
    }
    for ruleset, active in pairs(rules) do
      for _, faction in ipairs({ "Alliance", "Horde" }) do
        local home, blackwater = pick(data(ALL), { rules = active, faction = faction })
        equal({ home, blackwater }, { ruleset .. " " .. faction, ruleset .. " Blackwater" })
      end
    end
  end)

  test("house: data for the other region is not used", function()
    equal(pick(data(ALL, "EU"), { region = 1 }), nil)
    equal(pick(data(ALL, "US"), { region = 3 }), nil)
    equal(pick(data(ALL, "US"), { region = 1 }), "PvP Horde")
  end)

  test("house: regions without data get none", function()
    equal(pick(data(ALL, "EU"), { region = 2 }), "nowhere")
  end)

  test("house: no data, or none for this character", function()
    equal(pick(nil), nil)
    equal(pick(data({})), nil)
    equal({ pick(data({ house("PvP", "Alliance"), house("PvP", "Blackwater") })) }, { nil, "PvP Blackwater" })
    equal({ pick(data({ house("PvP", "Horde"), house("RP", "Blackwater") })) }, { "PvP Horde" })
  end)

  test("house: a snapshot more than 30 days old is not used", function()
    equal(pick(data({ house("PvP", "Horde", NOW - 30 * DAY) })), "PvP Horde")
    equal(pick(data({ house("PvP", "Horde", NOW - 30 * DAY - 1) })), nil)
    local old = NOW - 31 * DAY
    equal({ pick(data({ house("PvP", "Horde", old), house("PvP", "Blackwater") })) }, { nil, "PvP Blackwater" })
    equal({ pick(data({ house("PvP", "Horde"), house("PvP", "Blackwater", old) })) }, { "PvP Horde" })
  end)

  test("house: an unsupported format is an error", function()
    for _, contents in ipairs({ { format = 2, region = "EU", houses = ALL }, { houses = ALL }, "text" }) do
      local ok, problem = pcall(pick, contents)
      equal(ok, false)
      assert(problem:find("format"), problem)
    end
  end)
end
