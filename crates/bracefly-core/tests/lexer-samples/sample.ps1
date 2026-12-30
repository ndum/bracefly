<#
.SYNOPSIS
A made-up script.
#>
[CmdletBinding(SupportsShouldProcess = $true)]
param(
    [Parameter(Mandatory, Position = 0)]
    [string]$Name = "shop",
    [ValidateSet('a', "b")][int[]]$Sizes = @(1, 2.5)
)

$ErrorActionPreference = 'Stop'
$script:Count = 0x1F
$options = @{
    Path = "C:\new\$Name\${env:TEMP}`n"
    'Key' = $null; Size = 10MB
}

# Finds an item.
function Get-Item2 {
    Param($Key, [switch]$Force)
    Begin { $total = 0 }
    Process {
        foreach ($item in $items) {
            if ($item.Name -eq $Key -and -not $Force) {
                Write-Host "Hi $($item.Name.ToUpper()), it''s ""x"""
                return $item.Price
            } elseif ($_ -cmatch '^a''b$') { continue }
        }
    }
}

Get-ChildItem -Path $PSHOME -Recurse -Filter *.ps1 |
    Where-Object { $_.Length -gt 1KB } |
    ForEach-Object { [System.IO.Path]::GetFileName($_.FullName) } > out.txt

& .\build.ps1 @options -Verbose
$text = @"
one $Name "two"
"@
$raw = @'
no $code here
'@
try { throw 'no' } catch [Exception] { $PSItem } finally { }
switch ($x) { 1 { 'one' } default { $true } }
class Point { [int]$X = 0; hidden [string] Name() { return $this.X } }
