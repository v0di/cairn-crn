param([string]$Cargo = 'cargo', [switch]$Offline)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$command = @('test','--manifest-path',(Join-Path $root 'Cargo.toml'),'--locked','--release','--test','network')
if ($Offline) { $command += '--offline' }
$command += @('--','--exact','five_nodes_sync_mine_relay_and_reorganize_over_authenticated_transport','--nocapture')
& $Cargo @command
exit $LASTEXITCODE
