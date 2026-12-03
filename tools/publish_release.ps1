# Push main + the newest tag and publish the GitHub release with the zip (run after tools/release.py).
# Uses the homelab API wrapper, so the GitHub token comes from OpenBao and is never printed.
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot
$api  = "C:\dev\homelab\scripts\api\api.ps1"
Set-Location $root
$tag = (git describe --tags --abbrev=0).Trim()
$ver = $tag.TrimStart("v")
$zip = Join-Path $root "dist\glitchwall-$ver-windows-x64.zip"
$notes = Get-Content (Join-Path $root "dist\release-notes.md") -Raw
git push origin main
git push origin $tag
$body = @{ tag_name = $tag; name = $tag; body = $notes } | ConvertTo-Json
$rel = & $api github POST "/repos/marklesterb28/glitchwall/releases" -Body $body
& $api github POST "https://uploads.github.com/repos/marklesterb28/glitchwall/releases/$($rel.id)/assets?name=$(Split-Path $zip -Leaf)" -InFile $zip | Out-Null
Write-Host "published $($rel.html_url)"
