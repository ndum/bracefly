# Prints the list of PowerShell from the names in powershell.txt, as make.py asks for it.
param([string] $Names)
$common = [System.Management.Automation.PSCmdlet]::CommonParameters + [System.Management.Automation.PSCmdlet]::OptionalCommonParameters
foreach ($line in Get-Content -LiteralPath $Names -Encoding UTF8) {
    if ($line -match '^(#|$)') { continue }
    foreach ($name in $line -split ' ') {
        $command = Get-Command $name -ErrorAction SilentlyContinue
        if (-not $command) { [Console]::Error.WriteLine("PowerShell has no $name"); continue }
        # What stands without its name comes first, in its order, then the others.
        $set = $command.ParameterSets | Sort-Object { -not $_.IsDefault } | Select-Object -First 1
        $own = $set.Parameters | Where-Object { $common -notcontains $_.Name }
        $first = $own | Where-Object Position -ge 0 | Sort-Object Position
        $rest = $own | Where-Object Position -lt 0 | Sort-Object { -not $_.IsMandatory }
        $shown = @($first) + @($rest) | Where-Object { $_ } | Select-Object -First 6 | ForEach-Object { "-$($_.Name)" }
        "$name($($shown -join ' '))"
    }
}
