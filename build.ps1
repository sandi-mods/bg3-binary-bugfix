# Tests and builds BinaryBugfix.dll and BinaryBugfixReporter.exe as users get them, into dist\.
#
#   .\build.ps1                    both
#   .\build.ps1 -Only dll          only the DLL
#   .\build.ps1 -Only reporter     only the reporter, which does not need the game
#
# release.ps1 runs this and then files the results under their version.
# For a development build of the DLL with hotkeys, run this in dll\: cargo build --release --target x86_64-pc-windows-msvc --features dev-tools
param(
    # The game's bin folder, with the two exes the fixes are checked against.
    # If left out, it comes from the BG3_BIN environment variable, or else from game-folder.txt.
    [string]$GameFolder = $env:BG3_BIN,
    [ValidateSet('dll', 'reporter')]
    [string]$Only
)
$ErrorActionPreference = 'Stop'

$target = 'x86_64-pc-windows-msvc'
$dllFolder = Join-Path $PSScriptRoot 'dll'
$reporterFolder = Join-Path $PSScriptRoot 'reporter'
$dist = Join-Path $PSScriptRoot 'dist'

function Assert-Success([string]$step) {
    if ($LASTEXITCODE -ne 0) { throw "$step failed, dist not changed." }
}

function Read-Characters([string]$path) {
    [Text.Encoding]::GetEncoding('iso-8859-1').GetString([IO.File]::ReadAllBytes($path))
}

function Find-GameExes {
    if (-not $GameFolder) {
        $gameFolderFile = Join-Path $PSScriptRoot 'game-folder.txt'
        if (-not (Test-Path $gameFolderFile)) {
            throw 'Where is the game? Copy game-folder.txt.sample to game-folder.txt and put the path of its bin folder in it.'
        }
        $GameFolder = (Get-Content $gameFolderFile -Raw).Trim()
    }
    $supportedVersion = (Get-Content (Join-Path $dllFolder 'supported-game-version.txt') -Raw).Trim()
    foreach ($name in 'bg3_dx11.exe', 'bg3.exe') {
        $gameExe = Join-Path $GameFolder $name
        if (-not (Test-Path $gameExe)) { throw "Game exe not found: $gameExe" }
        $gameVersion = (Get-Item $gameExe).VersionInfo.ProductVersion
        if ($gameVersion -ne $supportedVersion) {
            Write-Warning "$gameExe is version $gameVersion, but the fixes were written for $supportedVersion. Expect failed tests."
        }
        $gameExe
    }
}

# Returns the path of the built file.
function Build-Release([string]$folder, [string]$fileName) {
    # The compiler puts the paths of source files in the result, so shorten the ones on this computer.
    $shorterPaths = "$(rustc --print sysroot)=rust", "$folder=$(Split-Path $folder -Leaf)" |
        ForEach-Object { "'--remap-path-prefix=$_'" }
    $sameOutputEachTime = "'-Clink-arg=/Brepro'" # no build time or random ID
    $addFlags = "target.$target.rustflags=[$(($shorterPaths + $sameOutputEachTime) -join ', ')]"
    cargo build --release --target $target --target-dir target --config $addFlags | Out-Host
    Assert-Success "Building $fileName"

    $built = Join-Path $folder "target\$target\release\$fileName"
    if ((Read-Characters $built).Contains($HOME)) { throw "$fileName contains the path $HOME. dist not changed." }
    Assert-VersionDetails $built
    $built
}

# Both files carry the DLL's version, shown by Windows under Properties > Details.
function Assert-VersionDetails([string]$built) {
    $cargoToml = Get-Content (Join-Path $dllFolder 'Cargo.toml') -Raw
    $version = [regex]::Match($cargoToml, '(?m)^version = "([^"]+)"').Groups[1].Value
    $details = (Get-Item $built).VersionInfo
    $isComplete = $details.ProductName -eq 'Binary Bugfix' -and $details.ProductVersion -eq $version -and
        $details.FileVersion -eq $version -and $details.FileDescription -and $details.LegalCopyright
    if (-not $isComplete) { throw "$built has missing or wrong version details. dist not changed." }
}

function Build-Dll {
    $gameExes = Find-GameExes
    Push-Location $dllFolder
    try {
        foreach ($gameExe in $gameExes) {
            Write-Host "Checking the DLL against $gameExe"
            $env:BG3_EXE = $gameExe
            cargo test --target $target --target-dir target -- --include-ignored | Out-Host
            Assert-Success "Tests against $gameExe"
        }
        $built = Build-Release $dllFolder 'BinaryBugfix.dll'
    }
    finally {
        Remove-Item Env:BG3_EXE -ErrorAction SilentlyContinue
        Pop-Location
    }
    if ((Read-Characters $built).Contains('GetAsyncKeyState')) {
        throw 'The DLL can read the keyboard, so it has hotkeys. dist not changed.'
    }
    $built
}

function Build-Reporter {
    Push-Location $reporterFolder
    try {
        Write-Host 'Checking the reporter'
        cargo test --target $target --target-dir target | Out-Host
        Assert-Success 'Tests of the reporter'
        Build-Release $reporterFolder 'BinaryBugfixReporter.exe'
    }
    finally { Pop-Location }
}

$builtFiles = @(
    if ($Only -ne 'reporter') { Build-Dll }
    if ($Only -ne 'dll') { Build-Reporter }
)
New-Item -ItemType Directory -Force $dist | Out-Null
Copy-Item $builtFiles $dist
$builtFiles | ForEach-Object { Get-Item (Join-Path $dist (Split-Path $_ -Leaf)) } | Select-Object FullName, Length, LastWriteTime
