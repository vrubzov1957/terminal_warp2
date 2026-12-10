# Nexus Terminal shell integration for Windows PowerShell 5.1 and PowerShell 7+.
#
# The session bootstrap dot-sources this file from a generated temporary directory:
#
#   powershell.exe -NoLogo -NoExit -EncodedCommand ". '<bootstrap>\nexus-powershell-integration.ps1'"
#
# Nothing here is installed into the user's profile: the prompt and the line reader are wrapped
# in memory and the integration disappears with the process. The script is idempotent, so a user
# profile that sources it again is harmless.
#
# The engine's contract is a *paired* marker protocol. Every public `133;X` must be preceded
# immediately by the private `633;Nexus;session=…;version=2;…;event=X` that authorises it, in the
# same OSC stream. Only the pair grants native-prompt trust (blocks, composer, cwd); a bare
# `133;X` stays advisory and leaves the pane in the classic fallback. The marker letters follow
# OSC 133 semantics: `A` prompt start, `B` prompt finished, `C` command started, `D;<code>`
# command finished.
#
# `caps` deliberately omits `line-clear`: the composer is the input surface in a native prompt,
# so PowerShell's own line editor never holds a half-typed command that the terminal would have
# to erase with a private escape sequence.

# Never touch a shell that is not ours, a restricted language mode, or an already-integrated one.
if (-not $env:NEXUS_SESSION_ID) { return }
if ($env:TERM_PROGRAM -ne 'NexusTerminal') { return }
if ($ExecutionContext.SessionState.LanguageMode -ne 'FullLanguage') { return }
if (Test-Path variable:global:__NexusState) { return }

$global:__NexusState = @{
    OriginalPrompt   = $function:prompt
    OriginalReadLine = $function:PSConsoleHostReadLine
    SessionId        = $env:NEXUS_SESSION_ID
    CommandActive    = $false
    CatalogSent      = $false
    PromptCount      = 0
    Esc              = [char]27
    Bel              = [char]7
}
$global:NEXUS_SHELL_INTEGRATION_VERSION = 2

# One OSC sequence terminated with BEL. BEL (not ST) is what both Windows console hosts accept
# without the trailing backslash leaking into the rendered prompt.
function global:__NexusOsc([string]$payload) {
    "$($global:__NexusState.Esc)]$payload$($global:__NexusState.Bel)"
}

# The authorising private marker followed by the public marker it authorises.
function global:__NexusMarker([string]$marker, [string]$suffix) {
    $private = "633;Nexus;session=$($global:__NexusState.SessionId);version=2;shell=powershell;event=$marker;caps=osc133,osc7,catalog"
    $public = if ($suffix) { "133;$marker;$suffix" } else { "133;$marker" }
    (__NexusOsc $private) + (__NexusOsc $public)
}

# Percent-escape only what a file URL cannot carry literally. `localHost` is the authority
# because a machine name would make the projection treat the pane's own cwd as a remote path.
function global:__NexusEscapePath([string]$value) {
    $escaped = $value -replace '\\', '/'
    $escaped = $escaped -replace '%', '%25'
    $escaped = $escaped -replace ' ', '%20'
    $escaped = $escaped -replace '#', '%23'
    $escaped = $escaped -replace '\?', '%3F'
    $escaped = $escaped -replace '\[', '%5B'
    $escaped = $escaped -replace '\]', '%5D'
    $escaped
}

function global:__NexusCwd {
    $location = Get-Location
    if ($location.Provider.Name -ne 'FileSystem') { return '' }
    $path = $location.ProviderPath
    if (-not $path) { return '' }
    __NexusOsc "7;file://localhost/$(__NexusEscapePath $path)"
}

# PowerShell exposes aliases and cmdlets only at runtime. Publishing them through the same
# catalog protocol as bash/zsh keeps `sleep`, `gci`, `ni`, `where` and every other alias from
# being classified as a missing executable. Aliases commit immediately (one small batch); the
# larger function/cmdlet/environment batch commits on its final env frame.
function global:__NexusCatalogChunk([string]$kind, [string[]]$values, [bool]$batchFinal) {
    $items = @($values | Where-Object {
        $_ -and $_.Length -le 128 -and $_ -notmatch '[\x00-\x1f;,=]'
    })
    $batch = if ($batchFinal) { 1 } else { 0 }
    if ($items.Count -eq 0) {
        [Console]::Write((__NexusOsc "633;Nexus;session=$($global:__NexusState.SessionId);version=2;shell=powershell;catalog=$kind;mode=replace;final=1;batch=1;batch_final=$batch;values="))
        return
    }
    $mode = 'replace'
    for ($i = 0; $i -lt $items.Count; $i += 128) {
        $end = [Math]::Min($i + 127, $items.Count - 1)
        $chunk = $items[$i..$end]
        $payload = $chunk -join ','
        $final = if ($end -ge $items.Count - 1) { 1 } else { 0 }
        [Console]::Write((__NexusOsc "633;Nexus;session=$($global:__NexusState.SessionId);version=2;shell=powershell;catalog=$kind;mode=$mode;final=$final;batch=1;batch_final=$batch;values=$payload"))
        $mode = 'append'
    }
}

function global:__NexusEmitCatalog {
    try {
        $aliases = @(Get-Alias | ForEach-Object { $_.Name })
        __NexusCatalogChunk 'aliases' $aliases $true
        $functions = @(Get-ChildItem Function: | ForEach-Object { $_.Name } |
            Where-Object { $_ -notlike '__Nexus*' })
        __NexusCatalogChunk 'functions' $functions $false
        $builtins = @(Get-Command -CommandType Cmdlet -ErrorAction SilentlyContinue |
            ForEach-Object { $_.Name })
        __NexusCatalogChunk 'builtins' $builtins $false
        $envNames = @(Get-ChildItem Env: | ForEach-Object { $_.Name })
        __NexusCatalogChunk 'env' $envNames $true
    } catch {
        # Catalog discovery is advisory: a failing module must never break the prompt.
    }
}

# `D` must be emitted before the next `A`, and only after a command actually ran: an empty
# Enter must not close a block that was never opened.
function global:prompt {
    $exitCode = 0
    if (-not $global:?) {
        $exitCode = 1
        if ($global:LASTEXITCODE -is [int] -and $global:LASTEXITCODE -ne 0) {
            $exitCode = $global:LASTEXITCODE
        }
    }
    $markers = ''
    if ($global:__NexusState.CommandActive) {
        $global:__NexusState.CommandActive = $false
        $markers += __NexusMarker 'D' "$exitCode"
    }
    $markers += __NexusMarker 'A' ''
    $markers += __NexusCwd
    $global:__NexusState.PromptCount = [int]$global:__NexusState.PromptCount + 1
    if ($global:__NexusState.PromptCount -ge 2 -and -not $global:__NexusState.CatalogSent) {
        $global:__NexusState.CatalogSent = $true
        __NexusEmitCatalog
    }
    $original = ''
    if ($global:__NexusState.OriginalPrompt) {
        $original = [string](& $global:__NexusState.OriginalPrompt)
    }
    # `B` closes the prompt region, so the prompt text stays outside the submitted command's
    # block while still being retained as the row the user typed on.
    $markers + $original + (__NexusMarker 'B' '')
}

# `C` has to be emitted after the line has been accepted and before the command runs. PowerShell
# exposes exactly that seam through `PSConsoleHostReadLine`, which PSReadLine installs; without
# PSReadLine there is no line reader to hook and the pane simply stays on `A`/`B`/`D`.
if ($global:__NexusState.OriginalReadLine) {
    function global:PSConsoleHostReadLine {
        if (-not $global:__NexusState.CatalogSent) {
            $global:__NexusState.CatalogSent = $true
            __NexusEmitCatalog
        }
        $line = $global:__NexusState.OriginalReadLine.Invoke()
        if ($line -and $line.Trim().Length -gt 0) {
            $global:__NexusState.CommandActive = $true
            [Console]::Write((__NexusMarker 'C' ''))
        }
        $line
    }
}
