param([Parameter(Mandatory)][string]$Executable)
$ErrorActionPreference = 'Stop'

function Assert-Status($Release, [string]$Version, [int]$Expected) {
    $json = $Release | ConvertTo-Json -Depth 8 -Compress
    $json | & $Executable '--test-release' $Version
    if ($LASTEXITCODE -ne $Expected) { throw "Expected updater status $Expected for $Version, got $LASTEXITCODE" }
}

function Sample-Release([string]$Name = 'Cairn-Windows-Setup.exe') {
    @{
        draft=$false
        prerelease=$false
        tag_name='v0.10.0'
        assets=@(@{
            name=$Name
            state='uploaded'
            size=12345
            browser_download_url="https://github.com/v0di/cairn-crn/releases/download/v0.10.0/$Name"
            digest='sha256:' + ('a' * 64)
        })
    }
}

Assert-Status (Sample-Release) '0.9.1' 10
Assert-Status (Sample-Release 'Cairn-0.10.0-windows-x64-unsigned-setup.exe') '0.9.1' 10
Assert-Status (Sample-Release 'Cairn-0.9.1-windows-x64-unsigned-setup.exe') '0.9.1' 30
$case = Sample-Release
$case.assets[0].browser_download_url = $case.assets[0].browser_download_url.Replace('v0.10.0','v0.10.1')
Assert-Status $case '0.9.1' 30
$case = Sample-Release
$case.assets += (Sample-Release 'Cairn-0.10.0-windows-x64-unsigned-setup.exe').assets[0]
Assert-Status $case '0.9.1' 30
Assert-Status (Sample-Release) '0.10.0' 0
Assert-Status (Sample-Release) '0.10.1' 0
$case = Sample-Release
$case.prerelease = $true
Assert-Status $case '0.9.1' 30
$case = Sample-Release
$case.draft = $true
Assert-Status $case '0.9.1' 30
$case = Sample-Release
$case.tag_name = 'v00.10.0'
Assert-Status $case '0.9.1' 30
$case = Sample-Release
$case.assets[0].browser_download_url = $case.assets[0].browser_download_url.Replace('github.com','example.invalid')
Assert-Status $case '0.9.1' 30
$case = Sample-Release
$case.assets[0].digest = $null
Assert-Status $case '0.9.1' 30
$case = Sample-Release
$case.assets[0].size = 129MB
Assert-Status $case '0.9.1' 30
$case = Sample-Release
$case.assets += $case.assets[0]
Assert-Status $case '0.9.1' 30
$real = (Get-FileHash -LiteralPath $Executable -Algorithm SHA256).Hash.ToLowerInvariant()
$real | & $Executable '--test-file' $Executable
if ($LASTEXITCODE -ne 0) { throw 'Known file checksum was rejected' }
('0' * 64) | & $Executable '--test-file' $Executable
if ($LASTEXITCODE -ne 30) { throw 'Incorrect file checksum was accepted' }
'16 setup update checks passed.'
