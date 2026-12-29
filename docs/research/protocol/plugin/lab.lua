-- Lua plugin block. Loaded by rex.plugin{ name = "lab", module = "lab" } from init.lua in the same directory.
-- The API is not documented by Rex; names below were found with the server's own load-time warnings.
local n, last = 0, "nothing yet"
local function str(t)
  if type(t) ~= "table" then return tostring(t) end
  local o = {}
  for k, v in pairs(t) do o[#o + 1] = tostring(k) .. "=" .. str(v) end
  table.sort(o)
  return "{" .. table.concat(o, " ") .. "}"
end
local T = rex.block_type{
  name = "com.dinorex.lab.hello", title = "Hello",
  draw = function(self, f)
    f:print(1, 1, "hello from lua, count " .. n)
    f:print(1, 2, "last: " .. last)
    f:hints{ { key = "+", label = "count" }, { key = "i", label = "ask" } }
  end,
}
T.keys["+"] = function(self) n = n + 1; self:redraw() end
T.keys["i"] = function(self) last = "answer " .. str({ self:input{ title = "Your name" } }); self:redraw() end
T.keys["c"] = function(self) self:copy("copied by lua") end
T.on.mouse = function(self, ev) last = "mouse " .. str(ev); self:redraw() end
T.on.paste = function(self, ev) last = "paste " .. str(ev); self:redraw() end
T.on.focus = function(self, ev) last = "focus " .. str(ev); self:redraw() end
