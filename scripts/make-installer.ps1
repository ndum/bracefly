<#
.SYNOPSIS
Builds Bracefly and makes its installer for Windows.

.DESCRIPTION
Needs what a build needs and the compiler of Inno Setup 7
(https://jrsoftware.org/isdl.php). The installer goes to target\installer, and its
checksum is shown at the end. Nothing is installed.

.EXAMPLE
powershell -ExecutionPolicy Bypass -File scripts\make-installer.ps1
#>
param(
    # The compiler of Inno Setup, where it is not found by itself.
    [string] $Compiler = ''
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$target = Join-Path $root 'target'

# Ends with a sentence and without the red lines of an error.
function Exit-With([string] $Reason) {
    Write-Host $Reason
    exit 1
}

# Copies the program and marks the copy as one with a window. Windows before 11 24H2 opens a
# black console for a moment when Explorer starts a console program, whatever its manifest
# says, so the installer puts this copy in place there. The mark is one number in the head
# of the file: 3 is a program for a console, 2 one with a window.
function Copy-AsWindowProgram([string] $From, [string] $To) {
    $bytes = [IO.File]::ReadAllBytes($From)
    $head = [BitConverter]::ToInt32($bytes, 0x3C)
    $mark = $head + 0x5C
    if ([BitConverter]::ToInt32($bytes, $head) -ne 0x4550 -or [BitConverter]::ToInt16($bytes, $mark) -ne 3) {
        Exit-With "$From is not a program for a console. No installer was made."
    }
    $bytes[$mark] = 2
    [IO.File]::WriteAllBytes($To, $bytes)
}

if (-not $Compiler) {
    $places = @(
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 7\ISCC.exe'),
        (Join-Path $env:ProgramFiles 'Inno Setup 7\ISCC.exe'),
        (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 7\ISCC.exe')
    )
    $Compiler = $places | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
}
if (-not $Compiler -or -not (Test-Path -LiteralPath $Compiler)) {
    Exit-With 'Inno Setup 7 was not found. It is available at https://jrsoftware.org/isdl.php.'
}
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Exit-With 'cargo was not found. The README lists what is needed to build Bracefly.'
}

# In the folder of the repository rustup takes the version of Rust that
# rust-toolchain.toml names, and cargo the options of .cargo\config.toml.
Push-Location $root
# cargo tells its progress on the stream for errors, which would stop the script
# when somebody redirects that stream.
$ErrorActionPreference = 'Continue'
try {
    cargo build --release --locked -p bracefly --target-dir $target
    if ($LASTEXITCODE -ne 0) { Exit-With 'The build failed. No installer was made.' }
}
finally {
    $ErrorActionPreference = 'Stop'
    Pop-Location
}

$program = Join-Path $target 'release\bracefly.exe'
$version = (Get-Item -LiteralPath $program).VersionInfo.ProductVersion
$output = Join-Path $target 'installer'
$window = Join-Path $target 'release\bracefly-window.exe'
Copy-AsWindowProgram $program $window
& $Compiler --quiet-progress "/DVersion=$version" "/DProgram=$program" `
    "/DWindowProgram=$window" "/DOutput=$output" (Join-Path $PSScriptRoot 'windows-installer.iss')
if ($LASTEXITCODE -ne 0) { Exit-With 'Inno Setup reported an error. No installer was made.' }
$setup = Join-Path $output "Bracefly-$version-x64-Setup.exe"
$hash = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash.ToLowerInvariant()
Write-Host "Made $setup"
Write-Host "SHA-256: $hash"
