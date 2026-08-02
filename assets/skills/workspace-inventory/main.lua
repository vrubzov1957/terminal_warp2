local api = host or nexus
local context = api.context.current()
local target = (arg and arg[1]) or "."
local entries = api.files.list(target)

api.ui.heading("Workspace Inventory")
api.ui.markdown("Target: `" .. target .. "` · active directory: `" .. context.cwd .. "`")

local shown = math.min(#entries, 100)
for index = 1, shown do
    local entry = entries[index]
    local kind = entry.is_directory and "dir " or "file"
    print(string.format("%-4s  %10d  %s", kind, entry.size, entry.name))
end

if #entries > shown then
    print(string.format("… %d additional entries were omitted", #entries - shown))
end
