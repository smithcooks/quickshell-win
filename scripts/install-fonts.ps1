# Downloads the Google Fonts and Material Symbols Rounded icon font used across
# all 17 desktop themes into %LOCALAPPDATA%\quickshell-win\fonts so DirectWrite
# loads them per-process without requiring administrator permissions.

$ErrorActionPreference = "Continue"
$fontDir = Join-Path $env:LOCALAPPDATA "quickshell-win\fonts"
New-Item -ItemType Directory -Path $fontDir -Force | Out-Null

$base = "https://raw.githubusercontent.com/google/fonts/main"
$themeFonts = @(
    "ofl/limelight/Limelight-Regular.ttf",
    "ofl/poiretone/PoiretOne-Regular.ttf",
    "ofl/josefinsans/JosefinSans[wght].ttf",
    "ofl/josefinsans/JosefinSans-Italic[wght].ttf",
    "ofl/unifrakturmaguntia/UnifrakturMaguntia-Book.ttf",
    "ofl/grenzegotisch/GrenzeGotisch[wght].ttf",
    "ofl/cinzel/Cinzel[wght].ttf",
    "ofl/alegreya/Alegreya[wght].ttf",
    "ofl/alegreya/Alegreya-Italic[wght].ttf",
    "ofl/playfairdisplay/PlayfairDisplay[wght].ttf",
    "ofl/playfairdisplay/PlayfairDisplay-Italic[wght].ttf",
    "ofl/oldstandardtt/OldStandard-Regular.ttf",
    "ofl/oldstandardtt/OldStandard-Bold.ttf",
    "ofl/oldstandardtt/OldStandard-Italic.ttf",
    "ofl/anton/Anton-Regular.ttf",
    "ofl/stardosstencil/StardosStencil-Regular.ttf",
    "ofl/stardosstencil/StardosStencil-Bold.ttf",
    "ofl/bigshouldersstencil/BigShouldersStencil[opsz,wght].ttf",
    "ofl/barlowcondensed/BarlowCondensed-Regular.ttf",
    "ofl/barlowcondensed/BarlowCondensed-Medium.ttf",
    "ofl/barlowcondensed/BarlowCondensed-SemiBold.ttf",
    "ofl/barlowcondensed/BarlowCondensed-Bold.ttf",
    "ofl/barlowsemicondensed/BarlowSemiCondensed-Regular.ttf",
    "ofl/barlowsemicondensed/BarlowSemiCondensed-Medium.ttf",
    "ofl/barlowsemicondensed/BarlowSemiCondensed-SemiBold.ttf",
    "ofl/barlowsemicondensed/BarlowSemiCondensed-Bold.ttf",
    "ofl/barlowsemicondensed/BarlowSemiCondensed-Italic.ttf",
    "apache/specialelite/SpecialElite-Regular.ttf",
    "ofl/imfellenglish/IMFeENrm28P.ttf",
    "ofl/imfellenglish/IMFeENit28P.ttf",
    "ofl/imfellenglishsc/IMFeENsc28P.ttf",
    "ofl/ebgaramond/EBGaramond[wght].ttf",
    "ofl/ebgaramond/EBGaramond-Italic[wght].ttf",
    "ofl/marcellussc/MarcellusSC-Regular.ttf",
    "ofl/michroma/Michroma-Regular.ttf",
    "ofl/b612/B612-Regular.ttf",
    "ofl/b612/B612-Bold.ttf",
    "ofl/b612/B612-Italic.ttf",
    "ofl/b612mono/B612Mono-Regular.ttf",
    "ofl/b612mono/B612Mono-Bold.ttf",
    "ofl/eczar/Eczar[wght].ttf",
    "ofl/tirodevanagarisanskrit/TiroDevanagariSanskrit-Regular.ttf",
    "ofl/tirodevanagarisanskrit/TiroDevanagariSanskrit-Italic.ttf",
    "ofl/germaniaone/GermaniaOne-Regular.ttf",
    "ofl/texturina/Texturina[opsz,wght].ttf",
    "ofl/texturina/Texturina-Italic[opsz,wght].ttf",
    "ofl/mashanzheng/MaShanZheng-Regular.ttf",
    "ofl/yujisyuku/YujiSyuku-Regular.ttf",
    "ofl/zenoldmincho/ZenOldMincho-Regular.ttf",
    "ofl/zenoldmincho/ZenOldMincho-Bold.ttf",
    "ofl/zenantique/ZenAntique-Regular.ttf",
    "ofl/yujiboku/YujiBoku-Regular.ttf",
    "ofl/pirataone/PirataOne-Regular.ttf",
    "ofl/metamorphous/Metamorphous-Regular.ttf",
    "ofl/spectral/Spectral-Regular.ttf",
    "ofl/spectral/Spectral-Bold.ttf",
    "ofl/spectral/Spectral-Italic.ttf",
    "ofl/spectralsc/SpectralSC-Regular.ttf",
    "ofl/orbitron/Orbitron[wght].ttf",
    "ofl/rubik/Rubik[wght].ttf",
    "ofl/rubik/Rubik-Italic[wght].ttf",
    "ofl/jetbrainsmono/JetBrainsMono[wght].ttf"
)

foreach ($rel in $themeFonts) {
    $name = Split-Path -Leaf $rel
    $dst = Join-Path $fontDir $name
    if ((Test-Path $dst) -and ((Get-Item $dst).Length -gt 0)) { continue }
    $encoded = $rel.Replace("[", "%5B").Replace("]", "%5D")
    $url = "$base/$encoded"
    Write-Host "Fetching $name..."
    curl.exe -fsSL --retry 2 -o $dst $url
}

$symbolsDst = Join-Path $fontDir "MaterialSymbolsRounded.ttf"
if (-not (Test-Path $symbolsDst) -or ((Get-Item $symbolsDst).Length -eq 0)) {
    Write-Host "Fetching MaterialSymbolsRounded.ttf..."
    $symbolsUrl = "https://raw.githubusercontent.com/google/material-design-icons/master/variablefont/MaterialSymbolsRounded%5BFILL,GRAD,opsz,wght%5D.ttf"
    curl.exe -fsSL --retry 2 -o $symbolsDst $symbolsUrl
}

Write-Host "Fonts ready in $fontDir"
