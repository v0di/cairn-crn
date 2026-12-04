param(
    [Parameter(Mandatory)][string]$OpenSsl,
    [Parameter(Mandatory)][string]$Vectors,
    [Parameter(Mandatory)][string]$RunDirectory
)
$ErrorActionPreference = 'Stop'
$OpenSsl = (Resolve-Path -LiteralPath $OpenSsl).Path
$Vectors = (Resolve-Path -LiteralPath $Vectors).Path
$run = (New-Item -ItemType Directory -Path $RunDirectory).FullName
$oid = '2.16.840.1.101.3.4.4.3'

function Get-Group($Operation, $Name) {
    $path = Join-Path $Vectors "kem-$Operation-$Name.json"
    (Get-Content -Raw -LiteralPath $path | ConvertFrom-Json).testGroups | Where-Object tgId -eq 3
}

function Invoke-Crypto([string[]]$Arguments) {
    & $OpenSsl @Arguments
    if ($LASTEXITCODE) { throw "OpenSSL operation failed: $($Arguments[0])" }
}

function Write-PublicKey([string]$Hex) {
    $writer = [System.Formats.Asn1.AsnWriter]::new([System.Formats.Asn1.AsnEncodingRules]::DER)
    $outer = $writer.PushSequence()
    $alg = $writer.PushSequence()
    $writer.WriteObjectIdentifier($oid)
    $alg.Dispose()
    $writer.WriteBitString([Convert]::FromHexString($Hex))
    $outer.Dispose()
    [IO.File]::WriteAllBytes((Join-Path $run 'input.der'), $writer.Encode())
}

function Assert-Hex([string]$File, [string]$Expected, [string]$Description) {
    if ([Convert]::ToHexString([IO.File]::ReadAllBytes($File)) -cne $Expected.ToUpperInvariant()) { throw $Description }
}

$keygen = Get-Group keyGen prompt
$expectedKey = Get-Group keyGen expectedResults
$encap = Get-Group encapDecap prompt
$expectedEncap = Get-Group encapDecap expectedResults
if ($keygen.parameterSet -ne 'ML-KEM-1024' -or $encap.parameterSet -ne 'ML-KEM-1024' -or $encap.function -ne 'encapsulation') {
    throw 'Unexpected ACVP input groups'
}
Push-Location -LiteralPath $run
try {
    foreach ($case in $keygen.tests) {
        $expected = $expectedKey.tests | Where-Object tcId -eq $case.tcId
        Invoke-Crypto @('genpkey','-algorithm','ML-KEM-1024','-pkeyopt',('hexseed:'+$case.d+$case.z),'-out','nist.pem')
        Invoke-Crypto @('pkey','-in','nist.pem','-pubout','-outform','DER','-out','public.der')
        $der = [ReadOnlyMemory[byte]]::new([IO.File]::ReadAllBytes((Join-Path $run 'public.der')))
        $reader = [System.Formats.Asn1.AsnReader]::new($der,[System.Formats.Asn1.AsnEncodingRules]::DER)
        $seq = $reader.ReadSequence()
        $alg = $seq.ReadSequence()
        $observedOid = $alg.ReadObjectIdentifier()
        $unused = 0
        $key = $seq.ReadBitString([ref]$unused)
        if ($reader.HasData -or $seq.HasData -or $alg.HasData -or $unused -ne 0 -or $observedOid -ne $oid -or
            [Convert]::ToHexString($key) -cne $expected.ek.ToUpperInvariant()) { throw "ACVP key generation case $($case.tcId)" }
    }
    foreach ($case in $encap.tests) {
        $expected = $expectedEncap.tests | Where-Object tcId -eq $case.tcId
        Write-PublicKey $case.ek
        Invoke-Crypto @('pkeyutl','-encap','-inkey','input.der','-keyform','DER','-pubin','-pkeyopt',('hexikme:'+$case.m),'-out','ct.bin','-secret','secret.bin')
        Assert-Hex (Join-Path $run 'ct.bin') $expected.c "ACVP ciphertext case $($case.tcId)"
        Assert-Hex (Join-Path $run 'secret.bin') $expected.k "ACVP shared secret case $($case.tcId)"
    }
    Invoke-Crypto @('pkeyutl','-encap','-inkey','public.der','-keyform','DER','-pubin','-out','ct.bin','-secret','secret.bin')
    Invoke-Crypto @('pkeyutl','-decap','-inkey','nist.pem','-in','ct.bin','-secret','decap.bin')
    $shared = [IO.File]::ReadAllBytes((Join-Path $run 'secret.bin'))
    if ($shared.Length -ne 32) { throw 'Unexpected shared secret size' }
    Assert-Hex (Join-Path $run 'decap.bin') ([Convert]::ToHexString($shared)) 'Decapsulation round trip differs'
    [ordered]@{ keyGenerationCases=$keygen.tests.Count; encapsulationCases=$encap.tests.Count; roundTrip=$true } | ConvertTo-Json
} finally {
    Pop-Location
    foreach ($name in 'nist.pem','public.der','input.der','ct.bin','secret.bin','decap.bin') {
        $file = Join-Path $run $name
        if (Test-Path -LiteralPath $file -PathType Leaf) { Remove-Item -LiteralPath $file }
    }
}
