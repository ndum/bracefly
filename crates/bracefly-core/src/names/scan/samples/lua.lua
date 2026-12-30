local Harbor = {}
Harbor.__index = Harbor
LIMIT = 3

function Harbor.new(name, ...)
  local self = setmetatable({}, Harbor)
  self.name = name
  return self
end

function Harbor:tides(days)
  return {}
end

local function draw(rows) end
Harbor.show = function(own) end
