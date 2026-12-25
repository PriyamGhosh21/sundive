#requires -Version 7
<#
Builds the download for a GitHub release: dist\Sundive-<version>-win-x64.zip, which runs on a PC
with nothing else installed, with the licences of the code inside it, and a .sha256 beside it.

    .\packaging\package.ps1
#>
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

# The C runtime is built in, and this PC's folder names are kept out of the program.
$flags = @('-Ctarget-feature=+crt-static', "--remap-path-prefix=$env:USERPROFILE=~", "--remap-path-prefix=$root=.")
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
# Its own target folder, so a running copy from target\release does not block the build.
cargo build --release --locked --target-dir target/package
if ($LASTEXITCODE) { throw 'The build failed.' }

$meta = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json -AsHashtable
if ($LASTEXITCODE) { throw 'cargo metadata failed.' }
$version = ($meta.packages | Where-Object { $_.name -eq 'sundive' }).version

$out = Join-Path $root 'dist/Sundive'
$null = New-Item -ItemType Directory -Force $out
# Emptied rather than deleted, so a window or shell left open in it does not stop the build.
Get-ChildItem $out -Force | Remove-Item -Recurse -Force
$licences = New-Item -ItemType Directory -Force (Join-Path $out 'LICENSES')

$exe = Join-Path $out 'sundive.exe'
Copy-Item 'target/package/release/sundive.exe' $exe
$text = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($exe))
if ($text.Contains($env:USERPROFILE)) { throw 'The program still holds your user folder path.' }

Copy-Item 'packaging/READ ME.txt' $out
Copy-Item 'LICENSE' (Join-Path $licences 'sundive-LICENSE.txt')
Copy-Item 'vendor/freefall/LICENSE' (Join-Path $licences 'freefall-LICENSE.txt')
Copy-Item 'vendor/NOTICE.md' $licences

# Every library from crates.io, with the licence files it ships.
$libraries = $meta.packages | Where-Object { $_.source } | Sort-Object { $_.name }, { $_.version }
$all = foreach ($p in $libraries) {
    "==== $($p.name) $($p.version) ($($p.license)) ===="
    $files = Get-ChildItem (Split-Path $p.manifest_path) -File |
        Where-Object { $_.Name -match '^(LICEN[CS]E|COPYING|NOTICE|UNLICENSE)' } | Sort-Object Name
    if ($files) { $files | ForEach-Object { Get-Content $_.FullName -Raw } }
    else { "The package carries no licence file. Its declared licence is $($p.license); source: $($p.repository)" }
    ''
}
Set-Content (Join-Path $licences 'libraries.txt') $all

$zip = Join-Path $root "dist/Sundive-$version-win-x64.zip"
Compress-Archive -Path $out -DestinationPath $zip -Force
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
Set-Content "$zip.sha256" "$hash  $(Split-Path $zip -Leaf)"

"Made $zip"
"SHA-256 $hash"
