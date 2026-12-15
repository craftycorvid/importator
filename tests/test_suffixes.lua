-- SPDX-License-Identifier: GPL-3.0-or-later
-- The server publishes each suffix under one bonus ID. Auctionator has to know all of them,
-- or the addon would skip those prices.

return function(T)
  T.test("suffixes: the installed Auctionator knows every published suffix ID", function()
    local utilities = T.Client.new(T.auctionator).env.Auctionator.Utilities
    local file = assert(io.open(T.repo .. "/crates/server/suffixes.csv"))
    local count, unknown = 0, {}
    for line in file:lines() do
      local published, name = line:match("^%d+,(%d+),(.+)$")
      if published then
        count = count + 1
        if not utilities.SuffixBonusIDs[tonumber(published)] then unknown[name] = tonumber(published) end
      end
    end
    file:close()
    assert(count > 0, "no suffixes in the table")
    T.equal(unknown, {})
  end)
end
