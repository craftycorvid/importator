-- SPDX-License-Identifier: GPL-3.0-or-later
-- The script that compares two copies of Auctionator's saved file.

return function(T)
  local test, equal = T.test, T.equal
  local compare = require("compare_saved")

  -- Enough CBOR to write test files: whole numbers, text as byte strings, tables and true.
  local function head(major, n)
    local base = major * 32
    if n < 24 then return string.char(base + n) end
    if n < 256 then return string.char(base + 24, n) end
    if n < 65536 then return string.char(base + 25, math.floor(n / 256), n % 256) end
    return string.char(base + 26, math.floor(n / 16777216), math.floor(n / 65536) % 256, math.floor(n / 256) % 256, n % 256)
  end
  local function encode(value)
    if value == true then return "\245" end
    if type(value) == "number" then return head(0, value) end
    if type(value) == "string" then return head(2, #value) .. value end
    local count, parts = 0, {}
    for k, v in pairs(value) do count = count + 1; parts[count] = encode(k) .. encode(v) end
    if count == 0 then return head(4, 0) end -- the game writes empty tables as arrays
    return head(5, count) .. table.concat(parts)
  end

  local function write(...)
    local path = os.tmpname()
    local file = assert(io.open(path, "wb"))
    file:write("AUCTIONATOR_CONFIG = { }\nAUCTIONATOR_PRICE_DATABASE = {\n[\"PvP Horde\"] = {\n")
    for _, part in ipairs({ ... }) do file:write(("%q"):format(encode(part)), ",\n") end
    file:write("[\"serialized\"] = true,\n},\n[\"__dbversion\"] = 8,\n}\n")
    file:close()
    return path
  end
  local function differences(a, b)
    local result = compare.differences(compare.read(a), compare.read(b))
    os.remove(a)
    os.remove(b)
    return result
  end
  local function row(price) return { m = price, l = {}, h = { ["2540"] = price }, a = { ["2540"] = 300 } } end

  test("compare: reads what the game writes", function()
    local path = write({ ["2589"] = row(100000), suffixes = true, version = 2 })
    local db = compare.read(path)
    os.remove(path)
    equal(db["PvP Horde"], { ["2589"] = row(100000), suffixes = true, version = 2 })
  end)

  test("compare: numbers of every size and sign", function()
    equal(compare.decode("\0"), 0)
    equal(compare.decode("\24\200"), 200)
    equal(compare.decode("\25\1\0"), 256)
    equal(compare.decode("\26\0\1\0\0"), 65536)
    equal(compare.decode("\27\0\0\0\1\0\0\0\0"), 4294967296)
    equal(compare.decode("\32"), -1)
    equal(compare.decode("\250\63\192\0\0"), 1.5)
    equal(compare.decode("\251\63\248\0\0\0\0\0\0"), 1.5)
    equal(compare.decode("\130\1\2"), { 1, 2 })
  end)

  test("compare: the same prices split differently are the same", function()
    equal(differences(write({ ["1"] = row(5), ["2"] = row(6) }), write({ ["2"] = row(6) }, { ["1"] = row(5) })), {})
  end)

  test("compare: changed, added and removed prices are reported", function()
    local result = differences(
      write({ ["1"] = row(5), ["2"] = row(6) }),
      write({ ["1"] = row(7), ["3"] = row(8) }))
    equal(result, { "PvP Horde 1: changed", "PvP Horde 2: removed", "PvP Horde 3: added" })
  end)

  test("compare: damaged data is an error, not a match", function()
    local ok = pcall(compare.decode, "\24")
    equal(ok, false)
  end)
end
