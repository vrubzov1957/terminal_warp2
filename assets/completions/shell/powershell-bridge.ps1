$line = $env:NEXUS_COMPLETION_LINE
if ([string]::IsNullOrEmpty($line)) { exit 0 }
$result = TabExpansion2 -inputScript $line -cursorColumn $line.Length
$result.CompletionMatches | ForEach-Object { $_.CompletionText } | Select-Object -First 300
