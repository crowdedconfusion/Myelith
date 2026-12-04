# Pruefung eines geholten Stands gegen die Freigabeschluessel, bevor er
# eingespielt wird: das Gegenstueck zu `freigabe.sh` fuer Windows, Regel fuer
# Regel dieselbe. Eingebunden von `installieren-windows.ps1` (`. freigabe.ps1`),
# nicht fuer sich aufzurufen.
#
# ⚑ **Drei Signaturen, alle Pflicht** (2026-12-04): Ed25519 ueber den Commit
# (`git verify-commit`, Liste `SYSTEM/install/freigabeschluessel`), dazu
# ML-DSA-87 und SLH-DSA-SHAKE-256s ueber Commit und Baumsumme im Tag
# `freigabe/<commit>` (Liste `SYSTEM/install/freigabeschluessel-pq`, Pruefer
# `CLIENT/myl-freigabe`). Listen und Pruefer stammen aus dem **bisherigen**
# Stand (`HEAD`), nie aus dem neuen: Sonst truege der neue Stand die
# Schluessel, mit denen er sich selbst beglaubigt.
#
# Eine leere Liste heisst: dieses Bein wird nicht geprueft, und das steht
# laut da. Mit dem ersten Eintrag ist es Pflicht.
#
# 📌 **Fehlervorgabe innen `Continue`, entschieden wird ueber
# `$LASTEXITCODE`.** Das Installationsskript setzt `Stop`; unter Windows
# PowerShell 5.1 wird dann jede Zeile, die ein externes Programm auf stderr
# schreibt, trotz `2>$null` zum Abbruch, und `git verify-commit` schreibt
# schon im Erfolgsfall dorthin. Ein `throw` bleibt endgueltig.

function Get-FreigabeListe([string]$Pfad, [string]$Datei) {
  $ErrorActionPreference = "Continue"
  $inhalt = git show "HEAD:$Pfad" 2>$null
  if ($LASTEXITCODE -ne 0) { return $false }
  $zeilen = @($inhalt | Where-Object { $_ -match '^[^#\s]' })
  if ($zeilen.Count -eq 0) { return $false }
  Set-Content -Path $Datei -Value $inhalt -Encoding ascii
  return $true
}

# Der Pruefer aus dem bisherigen Stand; `MYL_FREIGABE_PRUEFER` nennt ein
# fertiges Programm (fuer die Proben der Kiste).
function Get-FreigabePruefer {
  $ErrorActionPreference = "Continue"
  if ($env:MYL_FREIGABE_PRUEFER) { return $env:MYL_FREIGABE_PRUEFER }
  $wurzel = git rev-parse --show-toplevel 2>$null
  if ($LASTEXITCODE -ne 0) { return $null }
  $kiste = Join-Path $wurzel "CLIENT/myl-freigabe"
  if (-not (Test-Path (Join-Path $kiste "Cargo.toml"))) { return $null }
  $netz = @()
  if ($script:CargoNetz) { $netz = $script:CargoNetz }
  Push-Location $kiste
  try { cargo build --release --quiet --locked @netz 2>&1 | Out-Host; $ok = ($LASTEXITCODE -eq 0) } finally { Pop-Location }
  if (-not $ok) { return $null }
  $ziel = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $wurzel "SYSTEM/full-build" }
  $programm = Join-Path $ziel "release/myl-freigabe.exe"
  if (-not (Test-Path $programm)) { return $null }
  return $programm
}

# Wirft, wenn der Stand nicht eingespielt werden darf.
function Assert-Freigabe([string]$Ziel) {
  $ErrorActionPreference = "Continue"
  if ((git rev-parse $Ziel) -eq (git rev-parse HEAD)) { return }
  $gitDir = (git rev-parse --absolute-git-dir)

  # Bein 1: Ed25519 ueber den Commit.
  $liste = Join-Path $gitDir "myelith-freigabeschluessel"
  if (-not (Get-FreigabeListe "SYSTEM/install/freigabeschluessel" $liste)) {
    Write-Warning "Im bisherigen Stand steht kein Freigabeschluessel. Der neue Stand wird NICHT auf eine Signatur geprueft."
  } else {
    git -c "gpg.ssh.allowedSignersFile=$liste" verify-commit $Ziel 2>$null | Out-Null
    $gueltig = ($LASTEXITCODE -eq 0)
    Remove-Item -Force $liste
    if (-not $gueltig) {
      throw "Der neue Stand traegt keine gueltige Signatur eines Freigabeschluessels. Nichts eingespielt. Pruefen: git verify-commit $Ziel"
    }
    Write-Host "   Signatur des neuen Stands: gueltig (Freigabeschluessel)"
  }

  # Beine 2 und 3: ML-DSA-87 und SLH-DSA ueber Commit und Baumsumme.
  $listePq = Join-Path $gitDir "myelith-freigabeschluessel-pq"
  if (-not (Get-FreigabeListe "SYSTEM/install/freigabeschluessel-pq" $listePq)) {
    Write-Warning "Im bisherigen Stand steht kein quantensicherer Freigabeschluessel. Geprueft wurde nur die Ed25519-Signatur."
    return
  }
  try {
    $commit = git rev-parse --verify --quiet "$Ziel^{commit}"
    if ($LASTEXITCODE -ne 0) { throw "$Ziel ist kein Commit. Nichts eingespielt." }
    git remote get-url origin 2>$null | Out-Null
    if ($LASTEXITCODE -eq 0) {
      git fetch --quiet --no-write-fetch-head origin "+refs/tags/freigabe/${commit}:refs/tags/freigabe/${commit}" 2>$null | Out-Null
    }
    $pruefer = Get-FreigabePruefer
    if (-not $pruefer -or -not (Test-Path -LiteralPath $pruefer -PathType Leaf)) {
      throw "Der Pruefer der quantensicheren Freigabe fehlt oder liess sich nicht bauen. Nichts eingespielt (ohne Pruefer keine Zustimmung)."
    }
    # 📌 Ein Programm, das sich nicht starten laesst, ist unter `Continue`
    #    kein abbrechender Fehler, und `$LASTEXITCODE` behielte den Wert des
    #    vorigen Aufrufs (`git fetch`, also 0): Die Freigabe galte, ohne dass
    #    geprueft wurde (Probe der Kiste unter Linux und Windows, 2026-12-04).
    #    Darum vorher auf einen Fehlerwert, und nur eine 0 des Pruefers zaehlt.
    $global:LASTEXITCODE = 1
    try { $aus = & $pruefer pruefen $listePq $commit 2>&1 } catch { $aus = "$_"; $global:LASTEXITCODE = 1 }
    if ($LASTEXITCODE -ne 0) { throw "Der neue Stand traegt keine gueltige quantensichere Freigabe: $aus Nichts eingespielt." }
    Write-Host "   Quantensichere Freigabe: $(($aus | Out-String).Trim() -replace '^Freigabe gueltig: ', '')"
  } finally {
    Remove-Item -Force -ErrorAction SilentlyContinue $listePq
  }
}
