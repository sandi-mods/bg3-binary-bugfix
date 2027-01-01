# Releases a new version. Commit your changes first, then:
#
#   .\release.ps1 patch     1.2.3 -> 1.2.4 (or minor -> 1.3.0, or major -> 2.0.0)
#   .\release.ps1 1.5.0     that exact version
#
# It raises the version in dll\Cargo.toml, runs build.ps1, commits the new version and tags it
# v<version>. The DLL and the reporter go to dist\BinaryBugfix-<version>\bin\NativeMods\, and are
# zipped beside the version's folder, ready to upload. Keep the .pdb file beside the zip: it gives the function names for the
# addresses in crash reports. If the build fails, the old version is put back. It does not push.
#Requires -Version 7
# Older versions write zips that do not unpack properly on Linux.
[CmdletBinding(PositionalBinding = $false)] # so a mistyped argument stops the script
param(
    [Parameter(Mandatory, Position = 0)]
    [ValidatePattern('^(major|minor|patch|\d+\.\d+\.\d+)$')]
    [string]$NewVersion,
    # The game's bin folder, passed on to build.ps1.
    [string]$GameFolder = $env:BG3_BIN
)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

function Assert-Success([string]$step) {
    if ($LASTEXITCODE -ne 0) { throw "$step failed." }
}

$changes = git status --porcelain
Assert-Success 'git status'
if ($changes) { throw "Commit or stash your changes first:`n$($changes -join "`n")" }

$cargoToml = Join-Path $PSScriptRoot 'dll\Cargo.toml'
$versionLine = '(?m)^version = "(\d+)\.(\d+)\.(\d+)"'
$contents = [IO.File]::ReadAllText($cargoToml)
if ($contents -notmatch $versionLine) { throw "No version found in $cargoToml." }
$major, $minor, $patch = [int]$Matches[1], [int]$Matches[2], [int]$Matches[3]
$version = switch ($NewVersion) {
    'major' { "$($major + 1).0.0" }
    'minor' { "$major.$($minor + 1).0" }
    'patch' { "$major.$minor.$($patch + 1)" }
    default { $NewVersion }
}

$tag = "v$version"
$versionFolder = "dist\BinaryBugfix-$version"
$zip = "$versionFolder.zip"
if ([version]$version -le [version]"$major.$minor.$patch") { throw "$version is not above the current $major.$minor.$patch." }
if (git tag --list $tag) { throw "Tag $tag already exists." }
foreach ($output in $versionFolder, $zip) {
    if (Test-Path $output) { throw "$output already exists." }
}

$versionFiles = 'dll/Cargo.toml', 'dll/Cargo.lock'
try {
    [IO.File]::WriteAllText($cargoToml, ($contents -replace $versionLine, "version = `"$version`""))
    & .\build.ps1 -GameFolder $GameFolder
    git commit --quiet -m "release $version" -- $versionFiles
    Assert-Success 'git commit'
}
catch {
    git restore --staged --worktree -- $versionFiles
    throw "$_ Nothing released, the version is still $major.$minor.$patch."
}
git tag -a $tag -m "Binary Bugfix $version"
Assert-Success "The release is committed, but tagging it $tag"

# Laid out as in the game's folder, so that the zip can be extracted straight into it.
$nativeMods = "$versionFolder\bin\NativeMods"
New-Item -ItemType Directory $nativeMods | Out-Null
Copy-Item 'dist\BinaryBugfix.dll', 'dist\BinaryBugfixReporter.exe' $nativeMods
Compress-Archive "$versionFolder\*" $zip
Copy-Item 'dll\target\x86_64-pc-windows-msvc\release\BinaryBugfix.pdb' "$versionFolder.pdb"
Write-Host "Released $tag, ready to upload: $zip"
