local api = host or nexus
local entries = api.files.list(".")
local jobs = {}

local function extension(name)
    return string.lower(string.match(name, "%.([^%.]+)$") or "")
end

local function stem(name)
    return string.gsub(name, "%.[^%.]+$", "")
end

for _, entry in ipairs(entries) do
    if not entry.is_directory then
        local ext = extension(entry.name)
        if ext == "mp4" or ext == "mov" or ext == "avi" then
            table.insert(jobs, {kind = "video", name = entry.name})
        elseif ext == "png" or ext == "jpg" or ext == "jpeg" or ext == "webp" then
            table.insert(jobs, {kind = "image", name = entry.name})
        end
    end
end

api.ui.heading("Media Batch Converter")
api.ui.markdown("Binary names, version checks, and installation help come from `skill.toml`. Command arguments live in this Lua package; the Rust runtime has no FFmpeg/ImageMagick-specific profile.")
api.files.create_directory("_processed")

for index, job in ipairs(jobs) do
    api.ui.progress(index - 1, math.max(#jobs, 1), "Processing " .. job.name)
    local output
    local result

    if job.kind == "video" then
        output = "_processed/" .. stem(job.name) .. ".mp4"
        result = api.process.run("ffmpeg", {
            "-nostdin", "-hide_banner", "-loglevel", "error", "-n",
            "-i", job.name,
            "-c:v", "libx264", "-crf", "22",
            "-c:a", "aac",
            output
        })
    else
        output = "_processed/" .. stem(job.name) .. ".jpg"
        result = api.process.run("magick", {
            job.name, "-quality", "90", output
        })
    end

    if result.success then
        local metadata = api.process.run("exiftool", {
            "-overwrite_original",
            "-TagsFromFile", job.name,
            "-all:all",
            output
        })
        print(metadata.success and "converted + metadata" or "converted; metadata copy failed", job.name, output)
    else
        print("failed", job.name, output, result.stderr)
    end
end

api.ui.progress(math.max(#jobs, 1), math.max(#jobs, 1), "Complete")
if #jobs == 0 then
    print("No supported media files were found in the active directory.")
end
