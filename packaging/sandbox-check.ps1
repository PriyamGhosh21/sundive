# Runs inside Windows Sandbox: unzips the download as a new user would, starts it and writes
# down what happened. Written for Windows PowerShell 5.1, which is all the sandbox has.
param([string]$Share, [string]$Results)

$report = Join-Path $Results 'report.txt'
Set-Content $report "Sundive in Windows Sandbox"
function Add-Line([string]$what, $value) { Add-Content $report "${what}: $value" }

try {
    $os = Get-CimInstance Win32_OperatingSystem
    Add-Line 'Windows' "$($os.Caption) build $($os.BuildNumber)"
    Add-Line 'Visual C++ runtime present' (Test-Path "$env:WINDIR\System32\vcruntime140.dll")
    $guid = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
    $webview = "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$guid", "HKCU:\Software\Microsoft\EdgeUpdate\Clients\$guid" |
        ForEach-Object { (Get-ItemProperty $_ -ErrorAction SilentlyContinue).pv } | Select-Object -First 1
    if (-not $webview) { $webview = 'not installed' }
    Add-Line 'WebView2 runtime' $webview

    $zip = Get-ChildItem $Share -Filter '*.zip' | Select-Object -First 1
    $desktop = [Environment]::GetFolderPath('Desktop')
    Get-Process sundive -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Seconds 1
    Expand-Archive $zip.FullName $desktop -Force
    Add-Line 'unzipped' $zip.Name

    $exe = Join-Path $desktop 'Sundive\sundive.exe'
    $app = Start-Process $exe -PassThru
    Start-Sleep -Seconds 10
    Add-Line 'process still alive' (-not $app.HasExited)
    $status = & $exe status | Out-String | ConvertFrom-Json
    Add-Line 'answers as running' ([bool]$status.running)

    & $exe open | Out-Null
    Start-Sleep -Seconds 10
    $browser = Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe' AND ParentProcessId=$($app.Id)"
    Add-Line 'dashboard web view started' ([bool]$browser)
    Add-Line 'alive after opening the dashboard' (-not $app.HasExited)
    Add-Line 'data folder' ((Get-ChildItem "$env:APPDATA\Sundive" -ErrorAction SilentlyContinue).Name -join ', ')
} catch {
    Add-Line 'error' $_
}
Add-Content $report 'done'
