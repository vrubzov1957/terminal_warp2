local api = host or nexus
local jobs = {}

local function extension(name)
    return string.lower(string.match(name, "%.([^%.]+)$") or "")
end

local function stem(name)
    return string.gsub(name, "%.[^%.]+$", "")
end

local function basename(path)
    return string.match(path, "([^/\\]+)$") or path
end

local function add_file(path)
    local ext = extension(path)
    if ext == "mp4" or ext == "mov" or ext == "avi" then
        table.insert(jobs, {kind = "video", path = path, name = basename(path)})
    elseif ext == "png" or ext == "jpg" or ext == "jpeg" or ext == "webp" then
        table.insert(jobs, {kind = "image", path = path, name = basename(path)})
    end
end

local inputs = arg or {}
if #inputs == 0 then
    for _, entry in ipairs(api.files.list(".")) do
        if not entry.is_directory then
            add_file(entry.name)
        end
    end
else
    for _, input in ipairs(inputs) do
        local ok, entries = pcall(api.files.list, input)
        if ok then
            for _, entry in ipairs(entries) do
                if not entry.is_directory then
                    add_file(input .. "/" .. entry.name)
                end
            end
        else
            add_file(input)
        end
    end
end

api.ui.heading("Media Batch Converter")
api.ui.markdown("Inputs come from `/skill media-batch-converter …` or the host GUI. Binary declarations and compatibility checks remain in `skill.toml`.")
api.files.create_directory("_processed")

for index, job in ipairs(jobs) do
    api.ui.progress(index - 1, math.max(#jobs, 1), "Processing " .. job.name)
    local output
    local result

    if job.kind == "video" then
        output = "_processed/" .. stem(job.name) .. ".mp4"
        result = api.process.run("ffmpeg", {
            "-nostdin", "-hide_banner", "-loglevel", "error", "-n",
            "-i", job.path,
            "-c:v", "libx264", "-crf", "22",
            "-c:a", "aac",
            output
        })
    else
        output = "_processed/" .. stem(job.name) .. ".jpg"
        result = api.process.run("magick", {
            job.path, "-quality", "90", output
        })
    end

    if result.success then
        local metadata = api.process.run("exiftool", {
            "-overwrite_original",
            "-TagsFromFile", job.path,
            "-all:all",
            output
        })
        print(metadata.success and "converted + metadata" or "converted; metadata copy failed", job.path, output)
    else
        print("failed", job.path, output, result.stderr)
    end
end

api.ui.progress(math.max(#jobs, 1), math.max(#jobs, 1), "Complete")
if #jobs == 0 then
    print("No supported media files were found in the supplied paths or active directory.")
end
