#!/usr/bin/env lua
-- A made-up module.
--[[ A block
     comment. ]]
--[==[ ]] still ]==]
local M = { size = 10, ["key"] = 0x1F, name = 'it\'s' }

local function add(a, b)
  return a + b // 2
end

function M.sub.find(self, key)
  for index, value in ipairs(self.items) do
    if value.name == key and index ~= 1 then
      return value.price
    elseif not value then
      goto continue
    end
    ::continue::
  end
  return nil
end

function M:close(...)
  self:flush()
  local text = [[one
two]] .. "a\tb\065" .. #self.items
  repeat
    text = text:gsub("%s+", "")
  until text == "" or false
end

M.map = function(list, f)
  while true do break end
end

return M
