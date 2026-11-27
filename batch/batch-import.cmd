@echo off
rem Batch import for the Inventor Import plugin of SolidCraft (Windows).
rem
rem Drag a folder with Inventor parts, or the parts themselves, onto this file.
rem
rem Each NAME.ipt becomes NAME.sc beside it, as File, Open gives it. When that is the exact solid
rem and not the feature history, NAME (history).sc is written too: the rebuilt history, which
rem does not match the part. A part that already has its NAME.sc is skipped; nothing is
rem overwritten. import-summary.html and import-reports go into the first folder given.
rem
rem Needs SolidCraft with the Inventor Import plugin installed (Preferences, Plugins).
rem   SOLIDCRAFT_CLI          solidcraft-cli.exe, when it is not found
rem   BATCH_IMPORT_TIMEOUT    seconds one import may take (default 600)
rem   BATCH_IMPORT_NO_PAUSE   set it to close the window at the end
setlocal DisableDelayedExpansion
set "BATCH_IMPORT_SELF=%~f0"
set BATCH_IMPORT_COUNT=0
:next
if "%~1"=="" goto run
set /a BATCH_IMPORT_COUNT+=1
set "BATCH_IMPORT_ARG_%BATCH_IMPORT_COUNT%=%~1"
shift
goto next
:run
powershell -NoProfile -ExecutionPolicy Bypass -Command "$t = [IO.File]::ReadAllText($env:BATCH_IMPORT_SELF); Invoke-Expression $t.Substring($t.LastIndexOf('#POWERSHELL'))"
set BATCH_IMPORT_CODE=%ERRORLEVEL%
if not defined BATCH_IMPORT_NO_PAUSE pause
exit /b %BATCH_IMPORT_CODE%

#POWERSHELL
$ErrorActionPreference = 'Stop'
$utf8 = New-Object System.Text.UTF8Encoding $false

function Stop-Batch([string]$text) {
    Write-Host $text
    exit 2
}

$given = @()
for ($i = 1; $i -le [int]$env:BATCH_IMPORT_COUNT; $i++) {
    $given += [Environment]::GetEnvironmentVariable("BATCH_IMPORT_ARG_$i")
}
if ($given.Count -eq 0) {
    Stop-Batch "Drag a folder with Inventor parts (.ipt), or the parts themselves, onto batch-import.cmd.`nEach part becomes a SolidCraft design (.sc) beside it."
}

$cli = $env:SOLIDCRAFT_CLI
if (-not $cli) {
    $found = Get-Command solidcraft-cli -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($found) {
        $cli = $found.Path
    } elseif ($env:ProgramFiles -and (Test-Path -LiteralPath (Join-Path $env:ProgramFiles 'SolidCraft\solidcraft-cli.exe'))) {
        $cli = Join-Path $env:ProgramFiles 'SolidCraft\solidcraft-cli.exe'
    }
}
if (-not $cli -or -not (Test-Path -LiteralPath $cli)) {
    Stop-Batch 'solidcraft-cli was not found. Install SolidCraft, or set SOLIDCRAFT_CLI to its solidcraft-cli.exe.'
}
$cli = (Resolve-Path -LiteralPath $cli).ProviderPath
$limit = 600
if ($env:BATCH_IMPORT_TIMEOUT) { $limit = [int]$env:BATCH_IMPORT_TIMEOUT }

# Where the summary and the reports go: the first folder given, or the first part's folder.
if (-not (Test-Path -LiteralPath $given[0])) { Stop-Batch "not found: $($given[0])" }
$root = (Resolve-Path -LiteralPath $given[0]).ProviderPath
if (-not (Test-Path -LiteralPath $root -PathType Container)) { $root = Split-Path -Parent $root }
$reports = Join-Path $root 'import-reports'
$prefix = $root
if (-not $prefix.EndsWith([string][IO.Path]::DirectorySeparatorChar)) { $prefix += [IO.Path]::DirectorySeparatorChar }

# The .ipt files below $folder go into $into, each with its path from the folder given. That
# path is built name by name: Windows spells one folder in two ways (PROGRA~1, Program Files),
# so two paths to one file need not start alike.
function Find-Parts([string]$folder, [string]$from, [hashtable]$into) {
    foreach ($item in @(Get-ChildItem -LiteralPath $folder)) {
        $below = $item.Name
        if ($from) { $below = Join-Path $from $item.Name }
        if ($item.PSIsContainer) {
            if ($item.Name -ine 'OldVersions') { Find-Parts $item.FullName $below $into }
        } elseif ($item.Extension -ieq '.ipt') {
            $into[$item.FullName] = $below
        }
    }
}

$parts = @()
$belowRoot = @{}
foreach ($arg in $given) {
    if (Test-Path -LiteralPath $arg -PathType Container) {
        $found = @{}
        if ($arg -eq $given[0]) { $found = $belowRoot }
        if ((Split-Path -Leaf $arg) -ine 'OldVersions') { Find-Parts $arg '' $found }
        $parts += @($found.Keys)
    } elseif (Test-Path -LiteralPath $arg -PathType Leaf) {
        if ([IO.Path]::GetExtension($arg) -ieq '.ipt') {
            $parts += (Resolve-Path -LiteralPath $arg).ProviderPath
        } else {
            Write-Host "left out, not an .ipt file: $arg"
        }
    } else {
        Write-Host "not found: $arg"
    }
}
$parts = @($parts | Sort-Object -Unique)
$total = $parts.Count
if ($total -eq 0) { Write-Host 'No .ipt files found.'; exit 1 }

$tmp = Join-Path ([IO.Path]::GetTempPath()) ('inventor-batch-' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($tmp) | Out-Null
$job = Join-Path $tmp 'job.json'
$out = Join-Path $tmp 'out.json'

# A path as one argument of a command line.
function Quoted([string]$path) {
    if ($path -match '\s') { return '"' + $path + '"' }
    return $path
}

function Html([string]$text) {
    return $text.Replace('&', '&amp;').Replace('<', '&lt;').Replace('>', '&gt;')
}

# Imports $file in folder $dir and saves it as $target. Returns the reply of the import, or
# the reason it failed as a string.
function Import-Part([string]$dir, [string]$file, [string]$target, [bool]$keepHistory) {
    $import = @{ path = $file }
    if ($keepHistory) { $import.options = @{ content = 'history' } }
    $steps = @(
        @{ command = 'file.import'; params = $import },
        @{ command = 'file.save'; params = @{ path = $target } }
    )
    [IO.File]::WriteAllText($job, (ConvertTo-Json -InputObject $steps -Depth 6 -Compress), $utf8)
    if (Test-Path -LiteralPath $out) { Remove-Item -LiteralPath $out }

    $start = New-Object System.Diagnostics.ProcessStartInfo
    $start.FileName = $cli
    # --keep-plugin-approvals: the approval given at Install (input_folder, to read the
    # mapping file beside the part); without it the plugin runs with nothing approved
    $start.Arguments = '--keep-plugin-approvals run ' + (Quoted $job) + ' --allow-errors --results --json-out ' + (Quoted $out)
    $start.WorkingDirectory = $dir
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $process = [System.Diagnostics.Process]::Start($start)
    $said = $process.StandardOutput.ReadToEndAsync()
    $errors = $process.StandardError.ReadToEndAsync()
    if (-not $process.WaitForExit($limit * 1000)) {
        try { $process.Kill() } catch { }
        return "stopped after $limit seconds"
    }
    $process.WaitForExit()
    if ((Test-Path -LiteralPath $out) -and (Test-Path -LiteralPath (Join-Path $dir $target))) {
        $reply = Get-Content -LiteralPath $out -Raw -Encoding UTF8 | ConvertFrom-Json
        return @($reply)[0]
    }
    $text = ($errors.Result -split "`r?`n")[0] -replace '^error: ', '' -replace '^step \d+ \([a-z_.]*\): ', ''
    if (-not $text) { $text = "solidcraft-cli stopped with code $($process.ExitCode)" }
    return [string]$text
}

$rows = New-Object System.Collections.Generic.List[string]
function Add-Row([string]$class, [string]$part, [string]$result, [string]$files, [string]$says) {
    $rows.Add('<tr class="' + $class + '"><td>' + (Html $part) + '</td><td>' + (Html $result) + '</td><td>' + (Html $files) + '</td><td>' + (Html $says) + '</td></tr>')
}

$history = 0; $exact = 0; $exactHistory = 0; $unchecked = 0; $failed = 0; $skipped = 0; $done = 0
$stopped = ''
$n = 0
foreach ($part in $parts) {
    $n++
    $dir = [IO.Path]::GetDirectoryName($part)
    $file = [IO.Path]::GetFileName($part)
    $name = [IO.Path]::GetFileNameWithoutExtension($file)
    $rel = $file
    if ($belowRoot.ContainsKey($part)) { $rel = $belowRoot[$part] }
    elseif ($part.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) { $rel = $part.Substring($prefix.Length) }
    $report = Join-Path $reports ($rel.Substring(0, $rel.Length - 4))
    Write-Host -NoNewline "[$n/$total] ${rel}: "
    $done = $n

    if (Test-Path -LiteralPath (Join-Path $dir "$name.sc")) {
        $skipped++
        Write-Host "skipped, $name.sc exists"
        $earlier = ''
        if (Test-Path -LiteralPath "$report.json") {
            try {
                $old = @(Get-Content -LiteralPath "$report.json" -Raw -Encoding UTF8 | ConvertFrom-Json)[0]
                $earlier = " Its import said: $($old.loss_report.summary)"
            } catch { }
        }
        Add-Row 'skipped' $rel 'skipped' '' "$name.sc exists already.$earlier"
        continue
    }
    $reply = Import-Part $dir $file "$name.sc" $false
    if ($reply -is [string]) {
        if ($reply -like '*no installed, enabled importer plugin*') {
            Write-Host 'stopped'
            $stopped = 'The Inventor Import plugin is not installed or is turned off. Install inventor-import.zip in SolidCraft under Preferences > Plugins > Install plugin, then run this again.'
            $done = $n - 1
            break
        }
        $failed++
        Write-Host "FAILED: $reply"
        Add-Row 'failed' $rel 'failed' '' $reply
        continue
    }
    [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($report)) | Out-Null
    [IO.File]::Copy($out, "$report.json", $true)
    $design = [string]$reply.loss_report.details.design
    $status = [string]$reply.loss_report.details.check.status
    $says = [string]$reply.loss_report.summary
    if ([int]$reply.errors -gt 0) { $says = "$says ($($reply.errors) feature(s) of the design have an error)" }
    $files = "$name.sc"
    $class = 'ok'
    if ($design -eq 'exact body') {
        $exact++
        $class = 'exact'
        $result = 'exact solid'
        $kept = "$name (history).sc"
        if (Test-Path -LiteralPath (Join-Path $dir $kept)) {
            $says = "$says [$kept exists already and was left as it is]"
        } else {
            $second = Import-Part $dir $file $kept $true
            if ($second -is [string]) {
                $says = "$says [the history could not be saved: $second]"
            } elseif ([string]$second.loss_report.details.design -eq 'feature history, kept on request') {
                [IO.File]::Copy($out, "$report (history).json", $true)
                $exactHistory++
                $files = "$files, $kept"
                $result = 'exact solid, and the history that does not match'
            } else {
                Remove-Item -LiteralPath (Join-Path $dir $kept)
                $says = "$says [no history could be given for this part]"
            }
        }
    } elseif ($design -like 'feature history*' -and ($status -eq 'no reference' -or $status -eq 'not checked')) {
        $unchecked++
        $class = 'unchecked'
        $result = 'history, not checked'
    } elseif ($design -like 'feature history*') {
        $history++
        $result = 'history'
    } else {
        $history++
        $result = 'imported'
    }
    Write-Host $result
    Add-Row $class $rel $result $files $says
}

$counts = "$done of $total parts: $history with history, $exact as exact solid ($exactHistory with a history file), $unchecked with history not checked, $failed failed, $skipped skipped"
$page = New-Object System.Collections.Generic.List[string]
$page.Add('<!doctype html><html><head><meta charset="utf-8"><link rel="icon" type="image/svg+xml" href="data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCA1MTIgNTEyIiB3aWR0aD0iNTEyIiBoZWlnaHQ9IjUxMiI+PHRpdGxlPkludmVudG9yIEltcG9ydCBmb3IgU29saWRDcmFmdDwvdGl0bGU+PGRlZnM+PGxpbmVhckdyYWRpZW50IGlkPSJnNGY5NWZmMmY2ZmU2IiB4MT0iMCIgeTE9IjAiIHgyPSIxIiB5Mj0iMSI+PHN0b3Agb2Zmc2V0PSIwIiBzdG9wLWNvbG9yPSIjNGY5NWZmIi8+PHN0b3Agb2Zmc2V0PSIxIiBzdG9wLWNvbG9yPSIjMmY2ZmU2Ii8+PC9saW5lYXJHcmFkaWVudD48bGluZWFyR3JhZGllbnQgaWQ9ImcxYzRjYWUxNDNhOGEiIHgxPSIwIiB5MT0iMCIgeDI9IjAiIHkyPSIxIj48c3RvcCBvZmZzZXQ9IjAiIHN0b3AtY29sb3I9IiMxYzRjYWUiLz48c3RvcCBvZmZzZXQ9IjEiIHN0b3AtY29sb3I9IiMxNDNhOGEiLz48L2xpbmVhckdyYWRpZW50PjxsaW5lYXJHcmFkaWVudCBpZD0iZzJhNjZkODFkNGZiNCIgeDE9IjAiIHkxPSIwIiB4Mj0iMCIgeTI9IjEiPjxzdG9wIG9mZnNldD0iMCIgc3RvcC1jb2xvcj0iIzJhNjZkOCIvPjxzdG9wIG9mZnNldD0iMSIgc3RvcC1jb2xvcj0iIzFkNGZiNCIvPjwvbGluZWFyR3JhZGllbnQ+PC9kZWZzPjxwYXRoIGQ9Ik0yNTkuNSwzMDYuNSBMMTk2LjYsMjcwLjEgTDEzMy42LDMwNi41IEwxOTYuNiwzNDIuOFoiIGZpbGw9InVybCgjZzRmOTVmZjJmNmZlNikiIGZpbGwtcnVsZT0iZXZlbm9kZCIgc3Ryb2tlPSIjMGIxZjRhIiBzdHJva2Utd2lkdGg9IjUuNyIgc3Ryb2tlLWxpbmVqb2luPSJyb3VuZCIgLz48cGF0aCBkPSJNMzc4LjQsMzc1LjEgTDMxNS40LDMzOC44IEwyNTIuNSwzNzUuMSBMMzE1LjQsNDExLjRaIiBmaWxsPSJ1cmwoI2c0Zjk1ZmYyZjZmZTYpIiBmaWxsLXJ1bGU9ImV2ZW5vZGQiIHN0cm9rZT0iIzBiMWY0YSIgc3Ryb2tlLXdpZHRoPSI1LjciIHN0cm9rZS1saW5lam9pbj0icm91bmQiIC8+PHBhdGggZD0iTTM3OC40LDQzNS43IEwzNzguNCwzNzUuMSBMMzE1LjQsNDExLjQgTDMxNS40LDQ3Mi4wWiIgZmlsbD0idXJsKCNnMWM0Y2FlMTQzYThhKSIgZmlsbC1ydWxlPSJldmVub2RkIiBzdHJva2U9IiMwYjFmNGEiIHN0cm9rZS13aWR0aD0iNS43IiBzdHJva2UtbGluZWpvaW49InJvdW5kIiAvPjxwYXRoIGQ9Ik0zMTUuNCwzMzguOCBMMzE1LjQsMTY5LjIgTDI1Mi41LDIwNS41IEwyNTIuNSwzNzUuMVoiIGZpbGw9InVybCgjZzFjNGNhZTE0M2E4YSkiIGZpbGwtcnVsZT0iZXZlbm9kZCIgc3Ryb2tlPSIjMGIxZjRhIiBzdHJva2Utd2lkdGg9IjUuNyIgc3Ryb2tlLWxpbmVqb2luPSJyb3VuZCIgLz48cGF0aCBkPSJNMzc4LjQsMTQ1LjAgTDE5Ni42LDQwLjAgTDEzMy42LDc2LjMgTDMxNS40LDE4MS4zWiIgZmlsbD0idXJsKCNnNGY5NWZmMmY2ZmU2KSIgZmlsbC1ydWxlPSJldmVub2RkIiBzdHJva2U9IiMwYjFmNGEiIHN0cm9rZS13aWR0aD0iNS43IiBzdHJva2UtbGluZWpvaW49InJvdW5kIiAvPjxwYXRoIGQ9Ik0zNzguNCwyMDUuNSBMMzc4LjQsMTQ1LjAgTDMxNS40LDE4MS4zIEwzMTUuNCwyNDEuOVoiIGZpbGw9InVybCgjZzFjNGNhZTE0M2E4YSkiIGZpbGwtcnVsZT0iZXZlbm9kZCIgc3Ryb2tlPSIjMGIxZjRhIiBzdHJva2Utd2lkdGg9IjUuNyIgc3Ryb2tlLWxpbmVqb2luPSJyb3VuZCIgLz48cGF0aCBkPSJNMTMzLjYsMzY3LjAgTDMxNS40LDQ3Mi4wIEwzMTUuNCw0MTEuNCBMMjUyLjUsMzc1LjEgTDI1Mi41LDIwNS41IEwzMTUuNCwyNDEuOSBMMzE1LjQsMTgxLjMgTDEzMy42LDc2LjMgTDEzMy42LDEzNi45IEwxOTYuNiwxNzMuMiBMMTk2LjYsMzQyLjggTDEzMy42LDMwNi41WiIgZmlsbD0idXJsKCNnMmE2NmQ4MWQ0ZmI0KSIgZmlsbC1ydWxlPSJldmVub2RkIiBzdHJva2U9IiMwYjFmNGEiIHN0cm9rZS13aWR0aD0iNS43IiBzdHJva2UtbGluZWpvaW49InJvdW5kIiAvPjwvc3ZnPg=="><title>Inventor batch import</title><style>')
$page.Add('body{font:14px sans-serif;margin:2em}table{border-collapse:collapse}td,th{border:1px solid #bbb;padding:4px 8px;text-align:left;vertical-align:top}')
$page.Add('.exact td{background:#fff6dd}.failed td{background:#ffe1e1}.skipped td{color:#777}</style></head><body>')
$page.Add('<h1>Inventor batch import</h1>')
$page.Add('<p>' + (Html $counts) + '</p>')
if ($stopped) { $page.Add('<p><b>' + (Html $stopped) + '</b></p>') }
$page.Add('<p>History: the design holds the features and equals the solid stored in the part. Exact solid: the design holds that solid as one body with the parameters and sketches; the file with (history) holds the rebuilt features, which do not give the same solid. History not checked: the stored solid could not be read, so the features were not compared with it. The full report of each part is in import-reports.</p>')
$page.Add('<table><tr><th>Part</th><th>Result</th><th>Files written</th><th>What the plugin says</th></tr>')
$page.AddRange($rows)
$page.Add('</table></body></html>')
$summary = Join-Path $root 'import-summary.html'
[IO.File]::WriteAllLines($summary, $page, $utf8)
Remove-Item -LiteralPath $tmp -Recurse -Force

Write-Host ''
Write-Host $counts
if ($stopped) { Write-Host $stopped }
Write-Host "Summary: $summary"
if ($stopped) { exit 2 }
if ($failed -gt 0) { exit 1 }
exit 0
