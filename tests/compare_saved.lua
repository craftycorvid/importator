-- SPDX-License-Identifier: GPL-3.0-or-later
-- Compares the prices in two copies of Auctionator's saved file:
--   luajit tests/compare_saved.lua before/Auctionator.lua after/Auctionator.lua
-- It only reads the two files. Exits with 1 if the prices differ.

local M = {}

-- Reads one CBOR value (RFC 8949), limited to the kinds the game writes.
function M.decode(text)
  local position = 1

  local function bytes(count)
    local first = position
    position = position + count
    if position - 1 > #text then error("the saved prices are cut short", 0) end
    return text:byte(first, position - 1)
  end
  local function number(size)
    local value = 0
    for _ = 1, size do value = value * 256 + bytes(1) end
    return value
  end
  local function float(exponentBits, fractionBits)
    local raw = { bytes((1 + exponentBits + fractionBits) / 8) }
    local bits = {}
    for _, byte in ipairs(raw) do
      for i = 7, 0, -1 do bits[#bits + 1] = math.floor(byte / 2 ^ i) % 2 end
    end
    local exponent, fraction = 0, 0
    for i = 2, 1 + exponentBits do exponent = exponent * 2 + bits[i] end
    for i = 2 + exponentBits, #bits do fraction = fraction * 2 + bits[i] end
    local bias = 2 ^ (exponentBits - 1) - 1
    local value = exponent == 0 and fraction * 2 ^ (1 - bias - fractionBits)
      or (1 + fraction / 2 ^ fractionBits) * 2 ^ (exponent - bias)
    return bits[1] == 1 and -value or value
  end

  local function item()
    local first = bytes(1)
    local major, info = math.floor(first / 32), first % 32
    if major == 7 then
      if info == 20 then return false end
      if info == 21 then return true end
      if info == 22 then return nil end
      if info == 26 then return float(8, 23) end
      if info == 27 then return float(11, 52) end
      error("unknown value in the saved prices", 0)
    end
    local n = info
    if info >= 24 then
      if info > 27 then error("unknown value in the saved prices", 0) end
      n = number(2 ^ (info - 24))
    end
    if major == 0 then return n end
    if major == 1 then return -1 - n end
    if major == 2 or major == 3 then
      local start = position
      position = position + n
      if position - 1 > #text then error("the saved prices are cut short", 0) end
      return text:sub(start, position - 1)
    end
    local result = {}
    if major == 4 then
      for i = 1, n do result[i] = item() end
    elseif major == 5 then
      for _ = 1, n do
        local key = item()
        result[key] = item()
      end
    else
      error("unknown value in the saved prices", 0)
    end
    return result
  end

  return item()
end

-- Returns { [realm] = { [key] = row } } with every part decoded.
function M.read(path)
  local chunk, problem = loadfile(path, "t")
  if not chunk then error(problem, 0) end
  local globals = {}
  setfenv(chunk, globals)()
  local database = globals.AUCTIONATOR_PRICE_DATABASE
  if type(database) ~= "table" then error(path .. " has no Auctionator prices in it", 0) end

  local result = {}
  for realm, prices in pairs(database) do
    if type(prices) == "string" then
      prices = M.decode(prices)
    elseif type(prices) == "table" and prices.serialized then
      local joined = {}
      for _, part in ipairs(prices) do
        for key, row in pairs(M.decode(part)) do joined[key] = row end
      end
      prices = joined
    end
    result[realm] = prices
  end
  return result
end

local function same(a, b)
  if type(a) ~= "table" or type(b) ~= "table" then return a == b end
  for k, v in pairs(a) do if not same(v, b[k]) then return false end end
  for k in pairs(b) do if a[k] == nil then return false end end
  return true
end

-- A sorted list of readable differences, empty when the prices are the same.
function M.differences(before, after)
  local result = {}
  local function compare(old, new, name)
    if type(old) ~= "table" or type(new) ~= "table" then
      if old ~= new then result[#result + 1] = name .. ": changed" end
      return
    end
    for key, value in pairs(old) do
      if new[key] == nil then
        result[#result + 1] = name .. " " .. tostring(key) .. ": removed"
      elseif not same(value, new[key]) then
        result[#result + 1] = name .. " " .. tostring(key) .. ": changed"
      end
    end
    for key in pairs(new) do
      if old[key] == nil then result[#result + 1] = name .. " " .. tostring(key) .. ": added" end
    end
  end
  for realm, prices in pairs(before) do compare(prices, after[realm], realm) end
  for realm, prices in pairs(after) do if before[realm] == nil then compare(nil, prices, realm) end end
  table.sort(result)
  return result
end

if arg and arg[0] and arg[0]:match("compare_saved%.lua$") then
  if #arg ~= 2 then
    io.stderr:write("Usage: luajit tests/compare_saved.lua <before> <after>\n")
    os.exit(2)
  end
  local ok, result, rows = pcall(function()
    local before, after = M.read(arg[1]), M.read(arg[2])
    local count = 0
    for _, prices in pairs(before) do
      if type(prices) == "table" then for _ in pairs(prices) do count = count + 1 end end
    end
    return M.differences(before, after), count
  end)
  if not ok then
    io.stderr:write(tostring(result), "\n")
    os.exit(2)
  end
  if #result == 0 then
    print(("No difference in %d saved prices."):format(rows))
    os.exit(0)
  end
  print(("%d differences:"):format(#result))
  for i = 1, math.min(#result, 20) do print("  " .. result[i]) end
  if #result > 20 then print("  ...") end
  os.exit(1)
end

return M
