param(
    [Parameter(Mandatory)][string]$Qemu,
    [Parameter(Mandatory)][string]$Kernel,
    [Parameter(Mandatory)][string]$Initramfs,
    [string]$Archive = 'dist/cairn-linux-x64.tar.gz',
    [string[]]$QemuPrefix = @(),
    [string]$Machine = 'pc,accel=tcg',
    [string]$KernelOptions = '',
    [string]$TestExecutables,
    [switch]$TestDiskFull,
    [ValidateRange(30,900)][int]$TimeoutSeconds = 360
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$archivePath = [IO.Path]::GetFullPath($Archive,$root)
$working = Join-Path $root ('var/vm-' + [Guid]::NewGuid().ToString('N').Substring(0,8))
New-Item -ItemType Directory -Force -Path $working | Out-Null
$expanded = Join-Path $working 'with-tests.initramfs'
$serial = Join-Path $working 'serial.log'
$stage = [IO.MemoryStream]::new()
$sequence = 0

function Write-Newc([string]$Name,[int]$Mode,[byte[]]$Payload,[int]$Inode) {
    $nameBytes = [Text.Encoding]::ASCII.GetBytes($Name + [char]0)
    $fields = @($Inode,$Mode,0,0,1,0,$Payload.Length,0,0,0,0,$nameBytes.Length,0)
    $header = [Text.Encoding]::ASCII.GetBytes('070701' + (($fields | ForEach-Object { $_.ToString('x8') }) -join ''))
    $zeros = [byte[]]::new(3)
    $stage.Write($header,0,$header.Length)
    $stage.Write($nameBytes,0,$nameBytes.Length)
    $stage.Write($zeros,0,(4 - $stage.Length % 4) % 4)
    $stage.Write($Payload,0,$Payload.Length)
    $stage.Write($zeros,0,(4 - $stage.Length % 4) % 4)
}

$init = @'
#!/usr/bin/busybox sh
export PATH=/usr/bin:/usr/sbin:/bin:/sbin
/usr/bin/busybox --install -s /usr/bin
/usr/bin/busybox mount -t devtmpfs devtmpfs /dev
/usr/bin/busybox mount -t proc proc /proc
/usr/bin/busybox mount -t sysfs sysfs /sys
mkdir -p /etc /tmp
if [ -f /cairn-disk-full.sh ]; then
    mkdir /cairn-full
    mount -t tmpfs -o size=8m,mode=1777,nosuid,nodev,noexec tmpfs /cairn-full || exit 1
fi
# Alpine's early initramfs gives the guest root directory mode 0700.
chmod 755 /
chmod 1777 /tmp
printf '127.0.0.1 localhost\n::1 localhost\n' > /etc/hosts
/usr/bin/busybox ip link set lo up
/usr/bin/busybox su -s /usr/bin/sh -c '/usr/bin/busybox sh -e /cairn-run' nobody
code=$?
printf 'CAIRN_LINUX_EXIT=%s\n' "$code"
/usr/bin/busybox poweroff -f
'@
$run = @'
test "$(id -u)" = 65534
printf 'Guest user ID: %s\n' "$(id -u)"
cd /tmp
tar -xzf /cairn-release.tar.gz
cd Cairn-Rust-0.3-linux-x64
sha256sum -c SHA256SUMS > /tmp/checksums.log
printf 'Verified package payload hashes: '
wc -l < /tmp/checksums.log
uname -srmo
./cairn-rust --help > /tmp/help.log
if [ -f ./install.sh ]; then
    ./install.sh --prefix /tmp/cairn-installed
    cmp ./cairn-rust /tmp/cairn-installed/bin/cairn-rust
    /tmp/cairn-installed/bin/cairn-rust --help > /tmp/installed-help.log
    printf '%s\n' 'Installed and verified the Linux executable as an unprivileged user'
fi
./demo.sh
if [ -f /cairn-disk-full.sh ]; then
    sh /cairn-disk-full.sh "$PWD/cairn-rust"
fi
export CAIRN_TEST_BIN="$PWD/cairn-rust"
for test in /cairn-test-*; do
    if [ -x "$test" ]; then
        printf 'Guest suite: %s\n' "$test"
        "$test" --test-threads=1
    fi
done
'@

$required = @('consensus','model','phone','system')
try {
    Write-Newc 'cairn-init' 33261 ([Text.Encoding]::UTF8.GetBytes($init.Replace([string][char]13,'') + [char]10)) (++$sequence)
    Write-Newc 'cairn-run' 33188 ([Text.Encoding]::UTF8.GetBytes($run.Replace([string][char]13,'') + [char]10)) (++$sequence)
    Write-Newc 'cairn-release.tar.gz' 33188 ([IO.File]::ReadAllBytes($archivePath)) (++$sequence)
    if ($TestDiskFull) {
        $script = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'test-disk-full-linux.sh')).Replace([string][char]13,'')
        Write-Newc 'cairn-disk-full.sh' 33188 ([Text.Encoding]::UTF8.GetBytes($script)) (++$sequence)
    }
    if ($TestExecutables) {
        $tests = @(Get-Content -LiteralPath $TestExecutables -Raw | ConvertFrom-Json)
        if ($tests.Count -ne $required.Count) { throw 'Expected four Rust integration executables' }
        foreach ($name in $required) {
            $match = @($tests | Where-Object name -CEQ $name)
            if ($match.Count -ne 1) { throw "Test executable required for $name" }
            Write-Newc "cairn-test-$name" 33261 ([IO.File]::ReadAllBytes($match[0].path)) (++$sequence)
        }
    }
    Write-Newc 'TRAILER!!!' 0 ([byte[]]::new(0)) 0
    $output = [IO.File]::Create($expanded)
    try {
        $base = [IO.File]::OpenRead((Resolve-Path -LiteralPath $Initramfs).Path)
        try { $base.CopyTo($output) } finally { $base.Dispose() }
        $payload = [IO.Compression.GZipStream]::new($output,[IO.Compression.CompressionLevel]::Fastest,$true)
        try { $stage.WriteTo($payload) } finally { $payload.Dispose() }
    } finally { $output.Dispose() }
} finally { $stage.Dispose() }

$boot = [Diagnostics.ProcessStartInfo]::new((Resolve-Path -LiteralPath $Qemu).Path)
$boot.UseShellExecute = $false
$boot.CreateNoWindow = $true
$boot.RedirectStandardOutput = $true
$boot.RedirectStandardError = $true
$kernelArguments = ('console=ttyS0 rdinit=/cairn-init ' + $KernelOptions).TrimEnd()
$arguments = $QemuPrefix + @('-machine',$Machine,'-nodefaults','-display','none','-serial',"file:$serial",
    '-monitor','none','-net','none','-no-reboot','-m','768','-smp','2','-kernel',(Resolve-Path -LiteralPath $Kernel).Path,
    '-initrd',$expanded,'-append',$kernelArguments)
foreach ($argument in $arguments) { $boot.ArgumentList.Add($argument) }
$process = [Diagnostics.Process]::Start($boot)
$stdout = $process.StandardOutput.ReadToEndAsync()
$stderr = $process.StandardError.ReadToEndAsync()
try {
    if (!$process.WaitForExit($TimeoutSeconds * 1000)) { throw 'The isolated Linux VM timed out' }
    if ($process.ExitCode -ne 0) { throw "QEMU exited with code $($process.ExitCode)" }
} finally {
    if (!$process.HasExited) { $process.Kill(); $process.WaitForExit() }
    $stdout.Result | Set-Content -LiteralPath (Join-Path $working 'qemu.log')
    $stderr.Result | Add-Content -LiteralPath (Join-Path $working 'qemu.log')
    $process.Dispose()
    if (Test-Path -LiteralPath $serial) { Get-Content -LiteralPath $serial -Tail 75 | Out-Host }
}
$results = Get-Content -LiteralPath $serial -Raw
if ($results -notmatch '(?m)^CAIRN_LINUX_EXIT=0\r?$') { throw 'Linux guest checks did not complete successfully' }
if ($TestDiskFull -and $results -notmatch '(?m)^CAIRN_DISK_FULL=backup_and_init_rejected_originals_preserved_recovery_verified\r?$') {
    throw 'Linux guest disk-full check did not complete successfully'
}
[ordered]@{guestPassed=$true;testedArchiveSha256=(Get-FileHash -LiteralPath $archivePath).Hash.ToLowerInvariant();
    suites=if($TestExecutables){$required}else{@()};diskFullTested=[bool]$TestDiskFull;
    console=[IO.Path]::GetRelativePath($root,$serial)} | ConvertTo-Json
