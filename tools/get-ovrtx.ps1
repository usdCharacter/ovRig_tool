# Downloads NVIDIA's ovrtx renderer and the ovstage release it needs, which
# ovRig draws with on Windows. ovRig does not ship them: they come straight
# from NVIDIA's GitHub releases, once the user has accepted NVIDIA's license.
#
# ovrig.cmd runs this on the first start (-FirstRun) and for
# "ovrig.cmd --get-ovrtx". The release workflow runs it with -ForBuild.
#
#   -FirstRun       offer it only when it makes sense: an RTX GPU is here and
#                   the user has not said to stop asking
#   -AcceptLicense  do not ask; the caller has accepted NVIDIA's license
#   -ForBuild       unpack what compiling ovRig needs, not the runtime
#   -Dir            where to install (default OVRIG_SDK_DIR, then
#                   %LOCALAPPDATA%\ovRig\sdk)
#
# ovrtx-sdk.json beside this file pins the versions, sizes and SHA-256 sums.
# An archive that does not match is deleted and never unpacked. An interrupted
# download continues where it stopped. Exit codes: 0 installed, 1 failed,
# 3 not installed by choice. Runs in Windows PowerShell 5.1; keep it ASCII.
param(
    [switch]$FirstRun,
    [switch]$AcceptLicense,
    [switch]$ForBuild,
    [string]$Dir = $env:OVRIG_SDK_DIR
)
$ErrorActionPreference = 'Stop'
# Windows' own tools, whatever else is on PATH.
$curl = Join-Path $env:SystemRoot 'System32\curl.exe'
$tar = Join-Path $env:SystemRoot 'System32\tar.exe'

function Test-Installed($Name, $Pin) {
    Test-Path -LiteralPath (Join-Path $Dir "$Name-$($Pin.version)\bin\$($Pin.dll)")
}

function Install-Package($Name, $Pin) {
    $final = Join-Path $Dir "$Name-$($Pin.version)"
    $zip = "$final.zip.part"
    $staging = "$final.unpacking"

    if ((Test-Path -LiteralPath $zip) -and (Get-Item -LiteralPath $zip).Length -gt $Pin.size) {
        Remove-Item -LiteralPath $zip
    }
    if (-not (Test-Path -LiteralPath $zip) -or (Get-Item -LiteralPath $zip).Length -lt $Pin.size) {
        Write-Host ("Downloading {0} {1} ({2:N0} MB)" -f $Name, $Pin.version, ($Pin.size / 1MB))
        & $curl --fail --location --proto '=https' --proto-redir '=https' --retry 5 --retry-delay 2 `
            --continue-at - --progress-bar --output $zip $Pin.url
        if ($LASTEXITCODE -ne 0) { throw "the download of $Name stopped (curl error $LASTEXITCODE); run this again to continue it" }
    }

    Write-Host "Checking $Name"
    $hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash
    if ($hash -ne $Pin.sha256) {
        Remove-Item -LiteralPath $zip
        throw "the $Name archive does not match its expected SHA-256 and was deleted"
    }

    Write-Host "Unpacking $Name"
    if (Test-Path -LiteralPath $staging) { Remove-Item -LiteralPath $staging -Recurse -Force }
    New-Item -ItemType Directory -Path $staging | Out-Null
    $members = @($Pin.texts)
    if ($ForBuild) { $members += 'include', 'lib', "bin/$($Pin.dll)" } else { $members += 'bin' }
    & $tar -xf $zip -C $staging @members
    if ($LASTEXITCODE -ne 0) { throw "unpacking $Name failed (tar error $LASTEXITCODE); is the disk full?" }
    # The folder gets its real name only once it is whole.
    if (Test-Path -LiteralPath $final) { Remove-Item -LiteralPath $final -Recurse -Force }
    Move-Item -LiteralPath $staging -Destination $final
    Remove-Item -LiteralPath $zip
}

try {
    # A build unpack has no runtime, so it must not pass for an install.
    if ($ForBuild -and -not $PSBoundParameters.ContainsKey('Dir')) { throw '-ForBuild needs -Dir' }
    if (-not $Dir) { $Dir = Join-Path $env:LOCALAPPDATA 'ovRig\sdk' }
    $Dir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Dir)
    $dontAsk = Join-Path $Dir 'do-not-ask.txt'
    $pins = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'ovrtx-sdk.json') -Raw | ConvertFrom-Json
    $missing = @('ovstage', 'ovrtx' | Where-Object { -not (Test-Installed $_ $pins.$_) })
    if (-not $missing) {
        Write-Host "ovrtx $($pins.ovrtx.version) is installed in $Dir"
        exit 0
    }

    if ($FirstRun) {
        if ((Test-Path -LiteralPath $dontAsk) -or [Console]::IsInputRedirected) { exit 3 }
        $gpus = @(Get-CimInstance Win32_VideoController | ForEach-Object { $_.Name })
        if (-not ($gpus -match 'NVIDIA.*RTX')) {
            Write-Host 'No NVIDIA RTX GPU found, so ovRig opens without its 3D renderer (ovrtx):'
            Write-Host 'the viewport shows controls but not the models. If this PC has one, run'
            Write-Host '"ovrig.cmd --get-ovrtx".'
            exit 3
        }
    }

    if (-not $AcceptLicense) {
        $download = ($missing | ForEach-Object { $pins.$_.size } | Measure-Object -Sum).Sum
        Write-Host ''
        Write-Host 'ovRig draws the 3D viewport with NVIDIA ovrtx, which is not installed yet.'
        Write-Host 'Without it the viewport shows controls but not the models.'
        Write-Host ''
        Write-Host ("  Download  {0:N1} GB from NVIDIA's GitHub releases; about 2.4 GB once installed" -f ($download / 1GB))
        Write-Host "  Folder    $Dir"
        Write-Host '  Needs     an NVIDIA RTX GPU and a current driver'
        Write-Host '  Privacy   ovrtx sends NVIDIA an anonymous report each time it starts'
        Write-Host ''
        Write-Host "ovrtx is NVIDIA's software, under NVIDIA's license. Please read:"
        Write-Host '  https://www.nvidia.com/en-us/agreements/enterprise-software/nvidia-software-license-agreement/'
        Write-Host '  https://www.nvidia.com/en-us/agreements/enterprise-software/product-specific-terms-for-ai-products/'
        Write-Host ''
        Write-Host '  Y  I accept the license: download it now'
        Write-Host '  N  Not now'
        Write-Host '  D  Do not ask again ("ovrig.cmd --get-ovrtx" installs it later)'
        do { $answer = "$(Read-Host 'Y, N or D')".Trim() } until ($answer -match '^(y|yes|n|no|d|)$')
        if ($answer -eq 'd') {
            New-Item -ItemType Directory -Path $Dir -Force | Out-Null
            Set-Content -LiteralPath $dontAsk -Value 'Delete this file to have ovRig offer ovrtx again.' -Encoding Ascii
        }
        if ($answer -notmatch '^y') { exit 3 }
    }

    New-Item -ItemType Directory -Path $Dir -Force | Out-Null
    try { $lock = [IO.File]::Open((Join-Path $Dir 'install.lock'), 'OpenOrCreate', 'ReadWrite', 'None') }
    catch { throw "another ovRig is already installing ovrtx in $Dir" }
    try { foreach ($name in $missing) { Install-Package $name $pins.$name } }
    finally { $lock.Dispose() }
    if (Test-Path -LiteralPath $dontAsk) { Remove-Item -LiteralPath $dontAsk }
    Write-Host "ovrtx $($pins.ovrtx.version) is installed. The first start can take a minute or two."
    exit 0
} catch {
    Write-Host "ovrtx was not installed: $($_.Exception.Message)"
    exit 1
}
