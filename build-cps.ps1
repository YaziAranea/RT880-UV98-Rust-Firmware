param(
    [switch]$PublicTests,
    [switch]$Reproducible,
    [string]$SourceCommit,
    [string]$PortableOutput='target\cps-portable'
)
$ErrorActionPreference = 'Stop'
$projectRoot = $PSScriptRoot
$previousLocation = Get-Location
$previousPath = $env:PATH
$previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
$reportStarted = $false
$previousLinker = $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER
$summaryPath = Join-Path $projectRoot 'validation\cps-build-summary.json'
$started = (Get-Date).ToUniversalTime().ToString('o')

function Invoke-Checked {
    param([string]$Executable, [string[]]$Arguments)
    & $Executable @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Executable exited with code $LASTEXITCODE" }
}

try {
    Set-Location -LiteralPath $projectRoot
    $portable = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($PortableOutput)
    if (Test-Path -LiteralPath $portable) {
        throw 'Portable output already exists. Supply a new directory with -PortableOutput.'
    }
    New-Item -ItemType Directory -Path 'validation' -Force | Out-Null
    $reportStarted = $true
    @{ status='running'; started_at=$started; device_accessed=$false } | ConvertTo-Json | Set-Content -LiteralPath $summaryPath -Encoding utf8
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        $env:PATH = (Join-Path $env:USERPROFILE '.cargo\bin') + ';' + $env:PATH
    }
    $sourceTree = $null
    if ($SourceCommit) {
        $sourceTree = Invoke-Checked 'python' @('tools/release_source.py', $SourceCommit)
    }
    $info = & rustc -vV
    if ($LASTEXITCODE -ne 0) { throw 'Rust is unavailable' }
    $hostLine = $info | Where-Object { $_ -match '^host: ' }
    $hostTriple = $hostLine.Substring(6)
    if ($hostTriple -notlike '*windows*') { throw 'This packaging script targets Windows' }
    $sysroot = & rustc --print sysroot
    if ($LASTEXITCODE -ne 0) { throw 'Cannot find Rust sysroot' }
    if ($hostTriple -eq 'x86_64-pc-windows-gnullvm') {
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER = Join-Path $sysroot 'lib\rustlib\x86_64-pc-windows-gnullvm\bin\rust-lld.exe'
        Invoke-Checked 'python' @('tools/prepare_windows_link.py', '--sysroot', $sysroot)
    }
    Invoke-Checked 'cargo' @('fmt', '--all', '--', '--check')
    $runner = if (Get-Command rtk -ErrorAction SilentlyContinue) { 'rtk' } else { 'cargo' }
    [string[]]$prefix = @()
    if ($runner -eq 'rtk') { $prefix = @('cargo') }
    $testArgs = @('test','--locked','-p','uv98-codeplug','-p','uv98-cps-core','-p','uv98-radio-read','-p','uv98-cps','--target',$hostTriple)
    if ($PublicTests) {
        # The private golden-data integration suite is an extra owner check.
        # Do not substitute dummy data for it or report it as having run.
        Write-Host 'Public host tests; private calibration-edit integration suite not requested.'
        Invoke-Checked $runner ($prefix + @('test','--locked','-p','uv98-calibration-edit','--lib','--target',$hostTriple))
    } else {
        $testArgs += @('-p','uv98-calibration-edit')
    }
    Invoke-Checked $runner ($prefix + $testArgs)
    . (Join-Path $PSScriptRoot 'tools/cargo-build-output.ps1')
    if ($Reproducible) {
        if ($hostTriple -ne 'x86_64-pc-windows-gnullvm' -or $previousFlags -or $env:RUSTFLAGS -or
            $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_RUSTFLAGS) {
            throw 'Reproducible CPS requires gnullvm with no custom rustflags.'
        }
        # Only the host release is remapped. Do not touch the ARM flags,
        # signed file contents, or the normal host test environment.
        $flags = @("--remap-path-prefix=$env:USERPROFILE=/rust")
        if ($env:CARGO_HOME) {
            $flags += "--remap-path-prefix=$env:CARGO_HOME=/rust/.cargo"
        }
        $flags += "--remap-path-prefix=$projectRoot=/source"
        if ($env:CARGO_TARGET_DIR) {
            $target = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($env:CARGO_TARGET_DIR)
            $flags += "--remap-path-prefix=$target=/target"
        }
        $flags += @('-C','link-arg=--no-insert-timestamp')
        $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    }
    $built = Get-CargoBuildOutput -Binary 'uv98-cps' -BuildArgs @('--locked','-p','uv98-cps','--release','--target',$hostTriple)
    $exe = $built.Executable
    $importsJson = & python tools/pe_imports.py $exe
    if ($LASTEXITCODE -ne 0) { throw 'Cannot inspect application imports' }
    $importsJson | Set-Content -LiteralPath 'validation/cps-imports.json' -Encoding utf8
    $imports = $importsJson | ConvertFrom-Json
    $files = @{'UV98-CPS.exe'=$exe}
    if ($imports.imports -contains 'libunwind.dll') {
        $runtime = Join-Path $sysroot "lib\rustlib\$hostTriple\bin\libunwind.dll"
        $files['libunwind.dll'] = $runtime
    }
    if ($SourceCommit -and $sourceTree -ne (Invoke-Checked 'python' @('tools/release_source.py', $SourceCommit))) {
        throw 'Source checkout changed during the build.'
    }
    $parent = Split-Path -Parent $portable
    [IO.Directory]::CreateDirectory($parent) | Out-Null
    $stage = Join-Path $parent ('.uv98-cps-' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $stage -ErrorAction Stop | Out-Null
    foreach ($entry in $files.GetEnumerator()) {
        $dest = Join-Path $stage $entry.Key
        [IO.File]::Copy($entry.Value, $dest, $false)
        if ((Get-FileHash -LiteralPath $entry.Value).Hash -ne (Get-FileHash -LiteralPath $dest).Hash) {
            throw 'CPS staging copy differs from the inspected artifact.'
        }
    }
    [IO.Directory]::Move($stage, $portable)
    [ordered]@{
        status='passed'; started_at=$started; finished_at=(Get-Date).ToUniversalTime().ToString('o')
        host=$hostTriple; rustc=$info; device_accessed=$false
        private_calibration_tests=(-not $PublicTests)
        reproducible_flags=[bool]$Reproducible
        source_commit=$SourceCommit; source_tree=$sourceTree
        app_sha256=(Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
        app_bytes=(Get-Item -LiteralPath $exe).Length
        ui_validation='separate manual/Computer Use check required'
    } | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $summaryPath -Encoding utf8
    Write-Host "Portable CPS built: $portable"
}
catch {
    if ($reportStarted) {
        @{ status='failed'; started_at=$started; error=$_.Exception.Message; device_accessed=$false } | ConvertTo-Json | Set-Content -LiteralPath $summaryPath -Encoding utf8
    }
    throw
}
finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags
    $env:PATH = $previousPath
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER = $previousLinker
    Set-Location -LiteralPath $previousLocation.Path
}
