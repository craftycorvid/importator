-- SPDX-License-Identifier: GPL-3.0-or-later
-- Stand-ins for the parts of the WoW: Forever client that Auctionator's price
-- code uses. Every client gets its own globals, so tests cannot affect each
-- other. Auctionator itself is loaded from the installed copy.

local Client = {}
Client.__index = Client

local DAY = 86400
Client.EPOCH = 1577836800 -- 1 January 2020 00:00 UTC, day 0 in the data file

-- Loaded in the order Auctionator's own manifests use.
local AUCTIONATOR_FILES = {
  "Locales/Main.lua",
  "Locales/enUS.lua",
  "Source/Objects.lua",
  "Source/Locales/Main.lua",
  "Source/Constants/Main.lua",
  "Source/Utilities/Debug.lua",
  "Source/Utilities/TableKeys.lua",
  "Source/Utilities/PrettyDate.lua",
  "Source/Utilities/DBKeyFromLink.lua",
  "Source/Variables/Main.lua",
  "Source/Database/Mixin.lua",
  "Source/Config/Main.lua",
  "Source/API/Internal.lua",
  "Source/API/v1/GetAuctionPrice.lua",
  "Source/API/v1/GetAuctionAge.lua",
  "Source/API/v1/IsAuctionDataExact.lua",
  "Source/Initialize/Main.lua",
  "Source_ModernAH/Utilities/IsEquipment.lua",
  "Source_ModernAH/Variables/Main.lua",
  "Source_Forever/Constants.lua",
  "Data_Forever/Suffixes.lua",
}

local function readable(path)
  local file = io.open(path, "rb")
  if file then file:close() end
  return file ~= nil
end

function Client.checkAuctionator(path)
  for _, file in ipairs(AUCTIONATOR_FILES) do
    if not readable(path .. "/" .. file) then
      return false, file
    end
  end
  return true
end

local function copy(value)
  if type(value) ~= "table" then return value end
  local result = {}
  for k, v in pairs(value) do result[k] = copy(v) end
  return result
end
Client.copy = copy

-- Whole days from 1 January 1970 to a calendar date (Gregorian).
local function daysFromDate(year, month, day)
  if month <= 2 then year, month = year - 1, month + 12 end
  return 365 * year + math.floor(year / 4) - math.floor(year / 100) + math.floor(year / 400)
    + math.floor((153 * (month - 3) + 2) / 5) + day - 1 - 719468
end

local function autoEnum()
  return setmetatable({}, { __index = function(enum, name)
    local values = setmetatable({}, { __index = function(t, k)
      t[k] = name .. "." .. k
      return t[k]
    end })
    enum[name] = values
    return values
  end })
end

local LUA = { "assert", "error", "getmetatable", "ipairs", "next", "pairs", "pcall", "rawequal", "rawget", "rawset",
  "select", "setmetatable", "tonumber", "tostring", "type", "unpack", "xpcall", "math", "table", "coroutine" }

local function gameGlobals(client, opts)
  local env = {}
  env._G = env
  for _, name in ipairs(LUA) do env[name] = _G[name] end
  env.string = copy(string)
  env.wipe = function(t) for k in pairs(t) do t[k] = nil end return t end

  env.time = function(t)
    if not t then return client.now end
    return daysFromDate(t.year, t.month, t.day) * DAY + (t.hour or 12) * 3600 + (t.min or 0) * 60 + (t.sec or 0)
      - client.utcOffset
  end
  env.date = function(format, when) return os.date("!" .. format, (when or client.now) + client.utcOffset) end
  env.debugprofilestop = function() return 0 end
  env.print = function(...)
    local parts = {}
    for i = 1, select("#", ...) do parts[i] = tostring((select(i, ...))) end
    client.chat[#client.chat + 1] = table.concat(parts, " ")
  end

  env.strsplit = function(separator, text)
    local parts = {}
    for part in (text .. separator):gmatch("(.-)" .. separator) do parts[#parts + 1] = part end
    return unpack(parts)
  end
  env.tIndexOf = function(t, value) for i, v in ipairs(t) do if v == value then return i end end end
  env.GetKeysArray = function(t) local keys = {} for k in pairs(t) do keys[#keys + 1] = k end return keys end
  env.Mixin = function(object, ...)
    for i = 1, select("#", ...) do for k, v in pairs((select(i, ...))) do object[k] = v end end
    return object
  end
  env.CreateAndInitFromMixin = function(mixin, ...)
    local object = env.Mixin({}, mixin)
    object:Init(...)
    return object
  end
  env.hooksecurefunc = function(t, name, hook)
    if type(t) ~= "table" then t, name, hook = env, t, name end
    local original = t[name]
    assert(type(original) == "function", "hooksecurefunc(): " .. tostring(name) .. " is not a function")
    t[name] = function(...)
      local results = { n = select("#", ...), original(...) }
      hook(...)
      return unpack(results)
    end
  end

  env.CreateFrame = function()
    local frame = { events = {}, scripts = {} }
    function frame:RegisterEvent(event) self.events[event] = true end
    function frame:UnregisterEvent(event) self.events[event] = nil end
    function frame:SetScript(script, handler) self.scripts[script] = handler end
    client.frames[#client.frames + 1] = frame
    return frame
  end
  env.FrameUtil = { RegisterFrameForEvents = function(frame, events)
    for _, event in ipairs(events) do frame:RegisterEvent(event) end
  end }
  env.C_Timer = {
    After = function(_, callback) client.timers[#client.timers + 1] = callback end,
    NewTicker = function(_, callback)
      local ticker = { Cancel = function(self) self.cancelled = true end }
      local function tick()
        callback()
        if not ticker.cancelled then client.timers[#client.timers + 1] = tick end
      end
      client.timers[#client.timers + 1] = tick
      return ticker
    end,
  }
  -- The real client returns CBOR text. Only "is a string that decodes back to a copy" matters here.
  env.C_EncodingUtil = {
    SerializeCBOR = function(value)
      client.encoded[#client.encoded + 1] = copy(value)
      return "encoded:" .. #client.encoded
    end,
    DeserializeCBOR = function(text) return copy(client.encoded[tonumber(text:match("^encoded:(%d+)$"))]) end,
  }
  env.LibStub = function() return {} end
  env.C_ChatInfo = { RegisterAddonMessagePrefix = function() end }
  env.C_AddOns = { GetAddOnMetadata = function() return "test" end }

  env.GetLocale = function() return "enUS" end
  env.GetBuildInfo = function() return "1.60.1", "70399", "", 16001 end
  env.WOW_PROJECT_MAINLINE, env.WOW_PROJECT_CLASSIC, env.WOW_PROJECT_CAMELOT = 1, 2, 17
  env.WOW_PROJECT_ID = 17
  env.Enum = autoEnum()
  env.GetRealmName = function() return "" end
  env.GetNormalizedRealmName = function() return nil end
  env.GetAutoCompleteRealms = function() return {} end
  env.RegionalUniqueNamesEnabled = function() return true end
  env.GetCurrentRegion = function() return opts.region or 3 end
  env.C_GameRules = { IsGameRuleActive = function(rule)
    return (opts.rules or { PvPRuleset = true })[tostring(rule):match("%.(.+)$")] == true
  end }
  env.UnitFactionGroup = function(unit)
    if unit == "npc" then return client.auctioneer end
    return opts.faction or "Horde"
  end

  -- Items: { [itemID] = { name = , gear = true } }. A link names a suffix through one of Auctionator's bonus IDs.
  local function describe(item)
    local id, suffix = tonumber(item), nil
    if not id then
      id = tonumber(item:match("item:(%d+)"))
      local bonusIDs = env.Auctionator.Utilities.SuffixBonusIDs
      for number in item:gsub("^.-item:%d+", ""):gmatch("%d+") do
        local index = bonusIDs[tonumber(number)]
        if index then suffix = env.Auctionator.Utilities.SuffixLabels[index] end
      end
    end
    local known = client.items[id] or { name = "Item " .. id }
    return id, known.name, suffix, known.gear
  end
  env.C_Item = {
    GetItemNameByID = function(item)
      local _, name, suffix = describe(item)
      return suffix and (name .. " " .. suffix) or name
    end,
    GetItemInfoInstant = function(item)
      local id, _, _, gear = describe(item)
      return id, "", "", "", 0, gear and env.Enum.ItemClass.Armor or env.Enum.ItemClass.Tradegoods
    end,
  }
  local loaded = { IsItemEmpty = function() return false end, ContinueOnItemLoad = function(_, callback) callback() end }
  env.Item = { CreateFromItemID = function() return loaded end, CreateFromItemLink = function() return loaded end }
  return env
end

function Client:load(path, ...)
  local chunk = assert(loadfile(path))
  setfenv(chunk, self.env)
  return chunk(...)
end

-- Loads an addon's Lua files in the order its TOC lists them.
function Client:loadAddon(folder, name)
  local namespace = {}
  for line in io.lines(folder .. "/" .. name .. ".toc") do
    local file = line:gsub("%s+$", "")
    if file ~= "" and not file:find("^#") then
      self:load(folder .. "/" .. file:gsub("\\", "/"), name, namespace)
    end
  end
  return namespace
end

-- opts: now, utcOffset, region, rules, faction, items, saved (Auctionator's price table for this character),
-- beforeAddons (called with the client once Auctionator's files are loaded)
function Client.new(auctionatorPath, opts)
  opts = opts or {}
  local self = setmetatable({
    now = opts.now or Client.EPOCH + 2540 * DAY + 12 * 3600,
    utcOffset = opts.utcOffset or 0,
    items = opts.items or {},
    chat = {}, frames = {}, timers = {}, encoded = {},
    auctioneer = opts.faction or "Horde",
  }, Client)
  self.env = gameGlobals(self, opts)
  for _, file in ipairs(AUCTIONATOR_FILES) do self:load(auctionatorPath .. "/" .. file) end

  local env = self.env
  env.Auctionator.Config.InitializeData()
  env.AUCTIONATOR_PRICE_DATABASE = { __dbversion = 8 }
  self.realm = env.Auctionator.Variables.GetConnectedRealmRoot()
  local saved = copy(opts.saved or {})
  saved.suffixes, saved.version = true, 2
  env.AUCTIONATOR_PRICE_DATABASE[self.realm] = saved

  -- Auctionator creates this frame from XML.
  local frame = env.Mixin(env.CreateFrame(), env.AuctionatorInitializeMixin)
  frame:SetScript("OnEvent", frame.OnEvent)
  frame:OnLoad()
  return self
end

function Client:fire(event, ...)
  for _, frame in ipairs(self.frames) do
    if frame.events[event] then frame.scripts.OnEvent(frame, event, ...) end
  end
  self:runTimers()
end

function Client:runTimers()
  while #self.timers > 0 do
    local due = self.timers
    self.timers = {}
    for _, callback in ipairs(due) do callback() end
  end
end

function Client:login()
  self:fire("PLAYER_LOGIN")
  self:fire("PLAYER_ENTERING_WORLD")
end

-- Opens an auctioneer: "Alliance", "Horde", or nil for Blackwater.
function Client:openAuctioneer(faction)
  self.auctioneer = faction
  self:fire("AUCTION_HOUSE_SHOW")
end

-- Records prices the way an Auctionator scan does. prices: { [dbKey] = { price, available } }
function Client:scan(prices)
  local found = {}
  for key, entry in pairs(prices) do found[key] = { { price = entry[1], available = entry[2] or 1 } } end
  self.env.Auctionator.Database:ProcessScan(found)
  self:runTimers()
end

-- The table Auctionator will save for this character, as it stands now.
function Client:savedTable()
  return self.env.AUCTIONATOR_PRICE_DATABASE[self.realm]
end

-- Logs out and returns the prices Auctionator wrote, decoded.
function Client:logout()
  self:fire("PLAYER_LOGOUT")
  local result = {}
  for _, part in ipairs(self:savedTable()) do
    for k, v in pairs(self.env.C_EncodingUtil.DeserializeCBOR(part)) do result[k] = v end
  end
  return result
end

return Client
