param(
    [Parameter(Mandatory = $true)][string]$Version,
    [Parameter(Mandatory = $true)][string]$GithubUrl,
    [Parameter(Mandatory = $true)][string]$GiteeUrl,
    [Parameter(Mandatory = $true)][string]$ExePath,
    [Parameter(Mandatory = $true)][string]$OutputPath,
    [string]$PrivateKey = (Join-Path $HOME '.woodnote\update_signing_ed25519.pem'),
    [string]$OpenSsl = 'C:\Users\11431\AppData\Local\Programs\Git\usr\bin\openssl.exe'
)

$ErrorActionPreference = 'Stop'
$exe = Get-Item -LiteralPath $ExePath
$sha = (Get-FileHash -LiteralPath $exe.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
$payload = "format=woodnote-update-v1`nversion=$Version`ngithub=$GithubUrl`ngitee=$GiteeUrl`nsha256=$sha`nsize=$($exe.Length)`n"
$utf8 = New-Object System.Text.UTF8Encoding($false)
$tmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("woodnote_sign_" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null
try {
    $unsigned = Join-Path $tmpDir 'payload.txt'
    $sigFile = Join-Path $tmpDir 'signature.bin'
    [System.IO.File]::WriteAllBytes($unsigned, $utf8.GetBytes($payload))
    & $OpenSsl pkeyutl -sign -rawin -inkey $PrivateKey -in $unsigned -out $sigFile
    if ($LASTEXITCODE -ne 0) { throw 'OpenSSL 签名失败' }
    $sigHex = ([BitConverter]::ToString([System.IO.File]::ReadAllBytes($sigFile)) -replace '-', '').ToLowerInvariant()
    $manifest = $payload + "signature=$sigHex`n"
    [System.IO.File]::WriteAllBytes($OutputPath, $utf8.GetBytes($manifest))
    Write-Output "signed=$OutputPath sha256=$sha size=$($exe.Length)"
}
finally {
    Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
}
