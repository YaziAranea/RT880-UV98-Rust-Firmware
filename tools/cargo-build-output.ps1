# Use the executable and build-script directory reported by this Cargo run.
function Get-CargoBuildOutput {
    param([string]$Binary, [string[]]$BuildArgs)

    $messages = @(Invoke-Checked 'cargo' (@('build', '--message-format=json-render-diagnostics') + $BuildArgs) |
        ForEach-Object { ConvertFrom-Json -InputObject $_ })
    $bins = @($messages | Where-Object {
        $_.reason -eq 'compiler-artifact' -and $_.target.name -eq $Binary -and
        $_.target.kind -contains 'bin' -and $_.executable
    })
    if ($bins.Count -ne 1 -or -not (Test-Path -LiteralPath $bins[0].executable -PathType Leaf)) {
        throw "Cargo did not report a unique executable for $Binary"
    }
    $buildScripts = @($messages | Where-Object {
        $_.reason -eq 'build-script-executed' -and $_.package_id -eq $bins[0].package_id
    })
    [pscustomobject]@{
        Executable = $bins[0].executable
        BuildScriptDir = if ($buildScripts.Count -eq 1) { $buildScripts[0].out_dir }
    }
}
