#requires -Version 7
<#
Tries the download in Windows Sandbox, a clean throwaway Windows, and prints what happened.
Uses the sandbox that is open, or starts one. Run package.ps1 first.

    .\packaging\sandbox-test.ps1
#>
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
if (-not (Get-Command wsb -ErrorAction SilentlyContinue)) {
    throw 'Windows Sandbox is not available. Turn it on in "Turn Windows features on or off", then restart.'
}
$zip = Get-ChildItem (Join-Path $root 'dist') -Filter 'Sundive-*-win-x64.zip' -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime | Select-Object -Last 1
if (-not $zip) { throw 'There is no download yet. Run .\packaging\package.ps1 first.' }

# The sandbox can read the first folder and write only to the second.
$stage, $results = 'dist/sandbox-test', 'dist/sandbox-results' | ForEach-Object {
    $folder = (New-Item -ItemType Directory -Force (Join-Path $root $_)).FullName
    Get-ChildItem $folder -Force | Remove-Item -Recurse -Force
    $folder
}
Copy-Item $zip.FullName, (Join-Path $PSScriptRoot 'sandbox-check.ps1') $stage

$guid = '[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}'
$id = if ((wsb list | Out-String) -match $guid) { $Matches[0] }
if (-not $id) {
    if ((wsb start | Out-String) -notmatch $guid) { throw 'The sandbox did not start.' }
    $id = $Matches[0]
    Start-Process wsb -ArgumentList 'connect', '--id', $id -WindowStyle Hidden
    Start-Sleep -Seconds 20
}

# Sharing the same folder twice is refused; the earlier share still works.
wsb share --id $id --host-path $stage --sandbox-path 'C:\SundiveTest'
wsb share --id $id --host-path $results --sandbox-path 'C:\SundiveResults' --allow-write
wsb exec --id $id --run-as ExistingLogin --command 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\SundiveTest\sandbox-check.ps1 C:\SundiveTest C:\SundiveResults'

$report = Join-Path $results 'report.txt'
$until = (Get-Date).AddMinutes(2)
while ((Get-Date) -lt $until -and -not ((Test-Path $report) -and (Get-Content $report -Tail 1) -eq 'done')) {
    Start-Sleep -Seconds 3
}
if (-not (Test-Path $report)) { throw 'No report came back. Is the Windows Sandbox window open and signed in?' }
Get-Content $report
