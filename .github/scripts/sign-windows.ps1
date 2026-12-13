# Sign and verify each binary without printing or passing the PFX password to signtool.
param([Parameter(Mandatory=$true)][string[]]$Files)
$ErrorActionPreference = 'Stop'
foreach ($file in $Files) {
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing signing input: $file" }
}
$hasCert = -not [string]::IsNullOrWhiteSpace($env:WIN_CER)
$hasPassword = -not [string]::IsNullOrWhiteSpace($env:WIN_PWD)
if (-not $hasCert -and -not $hasPassword) {
    Write-Output 'No signing credentials configured; artifacts will be unsigned.'
    return
}
if ($hasCert -ne $hasPassword) { throw 'Incomplete Windows signing credentials.' }

$sdk = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Windows Kits\10\bin'
$tool = Get-ChildItem -LiteralPath $sdk -Directory | Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+$' } |
    Sort-Object { [version]$_.Name } -Descending | ForEach-Object { Join-Path $_.FullName 'x64\signtool.exe' } |
    Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
if (-not $tool) { throw 'Windows SDK signtool.exe not found.' }
$pfx = Join-Path $env:RUNNER_TEMP ("z4-fm-" + [guid]::NewGuid().ToString() + ".pfx")
$before = @(Get-ChildItem Cert:\CurrentUser\My | ForEach-Object Thumbprint)
try {
    [IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:WIN_CER))
    $password = ConvertTo-SecureString $env:WIN_PWD -AsPlainText -Force
    $imported = @(Import-PfxCertificate -FilePath $pfx -CertStoreLocation Cert:\CurrentUser\My -Password $password)
    $cert = @($imported | Where-Object {
        $_.HasPrivateKey -and @($_.EnhancedKeyUsageList | Where-Object { $_.ObjectId -eq '1.3.6.1.5.5.7.3.3' }).Count -gt 0
    })
    if ($cert.Count -ne 1) { throw 'Expected exactly one code-signing certificate with a private key.' }
    foreach ($file in $Files) {
        & $tool sign /s My /sha1 $cert[0].Thumbprint /fd SHA256 /tr https://timestamp.digicert.com /td SHA256 $file
        if ($LASTEXITCODE -ne 0) { throw "Signing failed: $file" }
        & $tool verify /pa /v $file
        if ($LASTEXITCODE -ne 0) { throw "Signature verification failed: $file" }
    }
} finally {
    Remove-Item -LiteralPath $pfx -Force -ErrorAction SilentlyContinue
    Get-ChildItem Cert:\CurrentUser\My | Where-Object { $_.Thumbprint -notin $before } |
        Remove-Item -DeleteKey -Force -ErrorAction SilentlyContinue
    Remove-Item Env:\WIN_CER, Env:\WIN_PWD -ErrorAction SilentlyContinue
}
