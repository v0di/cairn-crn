param([Parameter(Mandatory)][string]$DownloadedVectors)
$ErrorActionPreference = 'Stop'
$output = Join-Path $PSScriptRoot '../tests/vectors'
New-Item -Path $output -ItemType Directory -Force | Out-Null

function Read-Group($Operation, $Document, $GroupId) {
    $raw = Get-Content -Raw -LiteralPath (Join-Path $DownloadedVectors "$Operation-$Document.json") | ConvertFrom-Json
    $raw.testGroups | Where-Object tgId -eq $GroupId
}

$keygen = Read-Group keyGen prompt 3
$verify = Read-Group sigVer prompt 5
if ($keygen.parameterSet -ne 'ML-DSA-87' -or $verify.parameterSet -ne 'ML-DSA-87' -or
    $verify.signatureInterface -ne 'external' -or $verify.preHash -ne 'pure') { throw 'Unexpected ACVP groups' }
$keyExpected = Read-Group keyGen expectedResults 3
$signatureExpected = Read-Group sigVer expectedResults 5
$keygen.tests | ForEach-Object {
    $case = $_
    $expected = $keyExpected.tests | Where-Object tcId -eq $case.tcId
    if ($expected.Count -ne 1) { throw 'Missing key expectation' }
    "$($case.tcId)|$($case.seed)|$($expected.pk)"
} | Set-Content -Encoding ascii -LiteralPath (Join-Path $output 'mldsa87-keygen.txt')
$verify.tests | ForEach-Object {
    $case = $_
    $expected = $signatureExpected.tests | Where-Object tcId -eq $case.tcId
    if ($expected.Count -ne 1) { throw 'Missing signature expectation' }
    "$($case.tcId)|$($case.pk)|$($case.message)|$($case.context)|$($case.signature)|$($expected.testPassed.ToString().ToLowerInvariant())"
} | Set-Content -Encoding ascii -LiteralPath (Join-Path $output 'mldsa87-verify.txt')

if (Test-Path -LiteralPath (Join-Path $DownloadedVectors 'slh-prompt.json')) {
    $verify = Read-Group slh prompt 29
    $signatureExpected = Read-Group slh expectedResults 29
    if ($verify.parameterSet -ne 'SLH-DSA-SHAKE-256s' -or $verify.signatureInterface -ne 'external' -or
        $verify.preHash -ne 'pure') { throw 'Unexpected SLH-DSA ACVP group' }
    $verify.tests | ForEach-Object {
        $case = $_
        $expected = $signatureExpected.tests | Where-Object tcId -eq $case.tcId
        if ($expected.Count -ne 1) { throw 'Missing signature expectation' }
        "$($case.tcId)|$($case.pk)|$($case.message)|$($case.context)|$($case.signature)|$($expected.testPassed.ToString().ToLowerInvariant())"
    } | Set-Content -Encoding ascii -LiteralPath (Join-Path $output 'slhdsa-shake256s-verify.txt')
}

if (Test-Path -LiteralPath (Join-Path $DownloadedVectors 'kem-keyGen-prompt.json')) {
    $groups = @(
        @{operation='kem-keyGen'; id=3; mode=''; label='keygen'; fields=@('d','z'); expected=@('ek','dk'); count=25},
        @{operation='kem-encapDecap'; id=3; mode='encapsulation'; label='encap'; fields=@('ek','m'); expected=@('c','k'); count=25},
        @{operation='kem-encapDecap'; id=6; mode='decapsulation'; label='decap'; fields=@('dk','c'); expected=@('k'); count=10},
        @{operation='kem-encapDecap'; id=12; mode='encapsulationKeyCheck'; label='check'; fields=@('ek'); expected=@('testPassed'); count=10}
    )
    $rows = foreach ($group in $groups) {
        $prompt = Read-Group $group.operation prompt $group.id
        $result = Read-Group $group.operation expectedResults $group.id
        if ($prompt.parameterSet -ne 'ML-KEM-1024' -or [string]$prompt.function -ne $group.mode -or
            $prompt.tests.Count -ne $group.count -or $result.tests.Count -ne $group.count) {
            throw 'Unexpected ML-KEM ACVP group'
        }
        foreach ($case in $prompt.tests) {
            $expected = $result.tests | Where-Object tcId -eq $case.tcId
            if ($expected.Count -ne 1) { throw 'Missing ML-KEM expectation' }
            $values = @($group.label, $case.tcId)
            $values += @($group.fields | ForEach-Object { $case.$_ })
            $values += @($group.expected | ForEach-Object { $expected.$_.ToString().ToLowerInvariant() })
            $values -join '|'
        }
    }
    $rows | Set-Content -Encoding ascii -LiteralPath (Join-Path $output 'mlkem1024.txt')
}
