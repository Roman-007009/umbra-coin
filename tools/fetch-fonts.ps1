# Fetch woff2 subsets (latin+cyrillic) from Google Fonts CSS API and build fonts.css
$ErrorActionPreference = "Stop"
$outDir = "D:\newcoin\site\assets\fonts"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

$cssUrl = "https://fonts.googleapis.com/css2?family=Cormorant+Garamond:ital,wght@0,400;0,500;0,600;0,700;1,500&family=Manrope:wght@400;500;600;700;800&family=JetBrains+Mono:wght@400;600&display=swap"
$ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36"
$css = (Invoke-WebRequest -Uri $cssUrl -UserAgent $ua -UseBasicParsing).Content

# Parse @font-face blocks
$blocks = [regex]::Matches($css, "@font-face\s*\{[^}]+\}")
$cssOut = New-Object System.Text.StringBuilder
$i = 0
foreach ($b in $blocks) {
  $t = $b.Value
  $fam    = [regex]::Match($t, "font-family:\s*'([^']+)'").Groups[1].Value
  $style  = if ($t -match "font-style:\s*italic") { "italic" } else { "normal" }
  $weight = [regex]::Match($t, "font-weight:\s*(\d+)").Groups[1].Value
  $range  = [regex]::Match($t, "unicode-range:\s*([^;]+);").Groups[1].Value
  $url    = [regex]::Match($t, "url\((https[^)]+)\)").Groups[1].Value
  if (-not $url) { continue }
  # subset name from comment above block
  $i++
  $slug = ($fam -replace "\s+","-").ToLower()
  $sub  = if ($range -match "U\+0301") { "cyrillic" } elseif ($range -match "U\+0000-00FF") { "latin" } else { "other$i" }
  $file = "$slug-$sub-$weight$(if($style -eq 'italic'){'-italic'})" + ".woff2"
  $local = Join-Path $outDir $file
  if (-not (Test-Path $local)) {
    Invoke-WebRequest -Uri $url -UserAgent $ua -OutFile $local -UseBasicParsing
  }
  [void]$cssOut.AppendLine("@font-face{font-family:'$fam';font-style:$style;font-weight:$weight;font-display:swap;src:url('../assets/fonts/$file') format('woff2');unicode-range:$range;}")
}
Set-Content -Path (Join-Path $outDir "fonts.css") -Value $cssOut.ToString() -Encoding UTF8
Write-Host "Blocks: $($blocks.Count), files:"
Get-ChildItem $outDir | Select-Object Name, Length | Format-Table -AutoSize