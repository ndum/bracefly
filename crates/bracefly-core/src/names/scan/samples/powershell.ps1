$Limit = 3
function Get-Tide {
    [CmdletBinding()]
    param([Parameter(Mandatory)] [string] $Name, [int] $Days = 3)
    $local = 3
}
class Harbor : Place {
    [string] $Name
    hidden [int] $Depth = 3
    Harbor([string] $name) { $this.Name = $name }
    [string[]] Tides([int] $days) { return @() }
}
enum Water { High; Low }
