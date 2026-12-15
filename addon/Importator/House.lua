-- SPDX-License-Identifier: GPL-3.0-or-later
local _, ns = ...

local FORMAT = 1
local MAX_AGE = 30 * 86400 -- Blizzard's API terms allow keeping its data for 30 days
local REGIONS = { [1] = "US", [3] = "EU" }

-- Realm names are no help here: most Forever clients report none.
local function Ruleset()
  local active, rule = C_GameRules.IsGameRuleActive, Enum.GameRule
  local pvp, rp = active(rule.PvPRuleset), active(rule.RPRuleset)
  if pvp and rp then
    return "RP-PvP"
  elseif pvp then
    return "PvP"
  elseif rp then
    return "RP"
  elseif active(rule.HardcoreRuleset) then
    return "Hardcore"
  end
  return "Normal"
end

-- The faction house this character uses, or nil when the data has nothing
-- usable for it. Raises an error for data this version cannot read.
function ns.PickHouse(data, now)
  if data == nil then
    return nil
  end
  if type(data) ~= "table" or data.format ~= FORMAT then
    error("the price data is in a format this version cannot read", 0)
  end
  local region = REGIONS[GetCurrentRegion()]
  if not region or data.region ~= region then
    return nil
  end
  local ruleset, faction = Ruleset(), UnitFactionGroup("player")
  for _, house in ipairs(data.houses) do
    if house.ruleset == ruleset and house.faction == faction and now - house.snapshot <= MAX_AGE then
      return house
    end
  end
end
