# Builds everything and packs it into dist\plushling.zip, ready for a release.
# It needs Rust with the stable-x86_64-pc-windows-gnu toolchain. People who only
# use the pet need none of this.
param(
  # A folder with finished programs, to skip building them.
  [string]$Built
)
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
Add-Type -AssemblyName System.Drawing, System.IO.Compression, System.IO.Compression.FileSystem

# One version everywhere.
$version = [regex]::Match([IO.File]::ReadAllText("$root\Cargo.toml"), '(?m)^version = "([\d.]+)"').Groups[1].Value
$plugin = Get-Content "$root\plugin\.claude-plugin\plugin.json" -Raw | ConvertFrom-Json
if ($plugin.version -ne $version) { throw "Cargo.toml says $version, but plugin.json says $($plugin.version)" }
$shop = Get-Content "$root\.claude-plugin\marketplace.json" -Raw | ConvertFrom-Json
if ($shop.plugins[0].version -ne $version) { throw "Cargo.toml says $version, but marketplace.json says $($shop.plugins[0].version)" }

if (-not $Built) {
  & cargo build --release --manifest-path "$root\Cargo.toml"
  if ($LASTEXITCODE) { throw 'The build failed' }
  $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$root\target" }
  $Built = "$target\release"
}

$dist = "$root\dist"; $stage = "$dist\plushling"
if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
$null = New-Item -ItemType Directory "$stage\windows\pets" -Force
Copy-Item "$root\plugin\*" $stage -Recurse -Force
Copy-Item "$root\LICENSE" $stage
# The README's pictures stay on GitHub.
$readme = [IO.File]::ReadAllText("$root\README.md").Replace('src="docs/', "src=`"$($plugin.homepage)/raw/main/docs/")
[IO.File]::WriteAllText("$stage\README.md", $readme)

# The pets that come along, made and saved with the same program everyone uses.
$keep = $env:PLUSHLING_HOME; $env:PLUSHLING_HOME = "$dist\home"
foreach ($drawing in Get-ChildItem "$root\pets\*.html") {
  & "$Built\plushling-maker.exe" make $drawing.FullName --name $drawing.BaseName --keep-current | Out-Null
  & "$Built\plushling-maker.exe" export $drawing.BaseName "$stage\windows\pets" | Out-Null
  if ($LASTEXITCODE) { throw "$($drawing.BaseName) could not be made" }
}
$env:PLUSHLING_HOME = $keep
$face = "$dist\home\pets\pip\spritesheet.png"

# The programs, with their icon, name and version.
Add-Type -TypeDefinition ([IO.File]::ReadAllText("$root\stamp.cs")) -ReferencedAssemblies System.Drawing
foreach ($p in @(@('plushling', 'Plushling'), @('plushling-maker', 'Plushling pet maker'))) {
  Copy-Item "$Built\$($p[0]).exe" "$stage\windows"
  [Stamp]::Write("$stage\windows\$($p[0]).exe", $face, 'Plushling', $p[1], $version)
}

# The same picture for lists of plugins.
[Stamp]::Picture($face, "$stage\.claude-plugin\icon.png", 512)
Remove-Item "$dist\home" -Recurse -Force

# The licences of everything that is built in.
$meta = & cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-gnu --manifest-path "$root\Cargo.toml" | ConvertFrom-Json
$text = New-Object Text.StringBuilder
$null = $text.AppendLine("Plushling is built with the software below. Thank you to everyone who made it.`r`n")
$null = $text.AppendLine("The Rust standard library (MIT or Apache-2.0, https://github.com/rust-lang/rust), the mingw-w64`r`nruntime (https://www.mingw-w64.org) and the GCC runtime library (GPL-3.0 with the GCC Runtime`r`nLibrary Exception) are part of every program made with this toolchain.")
foreach ($c in $meta.packages | Where-Object { $_.source } | Sort-Object name, version) {
  $file = Get-ChildItem (Split-Path $c.manifest_path) -File | Where-Object { $_.Name -match '^(licen[sc]e|copying|unlicense)' } |
    Sort-Object { if ($_.Name -match 'mit') { 0 } elseif ($_.Name -match 'bsd') { 1 } elseif ($_.Name -match 'apache') { 3 } else { 2 } } | Select-Object -First 1
  $null = $text.AppendLine("`r`n" + ('=' * 78) + "`r`n$($c.name) $($c.version)   $($c.license)`r`n$($c.repository)`r`n" + ('=' * 78))
  $null = $text.AppendLine($(if ($file) { [IO.File]::ReadAllText($file.FullName).Trim() } else { "By $($c.authors -join ', ')" }))
}
[IO.File]::WriteAllText("$stage\THIRD-PARTY.txt", $text.ToString())

# Makes this build installable as it is: claude plugin install plushling --marketplace ./dist
$shop = Get-Content "$root\.claude-plugin\marketplace.json" -Raw | ConvertFrom-Json
$shop.plugins[0].source = './plushling'
$null = New-Item -ItemType Directory "$dist\.claude-plugin"
[IO.File]::WriteAllText("$dist\.claude-plugin\marketplace.json", ($shop | ConvertTo-Json -Depth 5))

# Zipped by hand, because Compress-Archive writes paths that only Windows understands.
$zip = [IO.Compression.ZipFile]::Open("$dist\plushling.zip", 'Create')
foreach ($f in Get-ChildItem $stage -Recurse -File -Force) {
  $name = $f.FullName.Substring($stage.Length + 1).Replace('\', '/')
  $null = [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $f.FullName, $name, 'Optimal')
}
$zip.Dispose()
'packed {0}: dist\plushling.zip, {1:N1} MB' -f $version, ((Get-Item "$dist\plushling.zip").Length / 1MB)
