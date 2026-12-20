<#
.SYNOPSIS
Uploads a Store MSIX to Partner Center, applies store-listing.json, and submits for certification.

.DESCRIPTION
Requires the Microsoft Store Developer CLI (msstore), already configured with `msstore reconfigure`.
The steps run in this order because `msstore publish` replaces any pending draft:
  1. Upload the package into a new draft (no commit).
  2. Read the draft, set release notes, search terms and short description for every language,
     and put the descriptionIntro paragraph and leadFeature first in the description and features.
     A language the Store does not have yet, or has nothing filled in for, gets its title,
     description and screenshots from its `newListing` entry.
  3. Upload any new screenshots, save the draft, then commit it for certification (unless -NoSubmit).
Existing descriptions and features are kept after the intro and lead feature. Release screenshots go first, followed by existing screenshots that fit.
The base price tier and trial
come from store-listing.json and are checked in the draft before it is submitted.
#>
param(
    [Parameter(Mandatory)] [string] $Msix,
    [string] $ListingFile = (Join-Path $PSScriptRoot 'store-listing.json'),
    [switch] $NoSubmit
)
$ErrorActionPreference = 'Stop'

function Invoke-MsStore {
    $output = & msstore @args
    if ($LASTEXITCODE -ne 0) {
        throw "msstore $($args[0]) $($args[1]) failed (exit code $LASTEXITCODE):`n$($output -join "`n")"
    }
    $output
}

function Set-Field($Object, [string] $Name, $Value) {
    if ($Object.PSObject.Properties[$Name]) {
        $Object.$Name = $Value
    } else {
        $Object | Add-Member -NotePropertyName $Name -NotePropertyValue $Value
    }
}

$listing = Get-Content -Raw -Encoding utf8 $ListingFile | ConvertFrom-Json
$productId = $listing.productId
if (!(Test-Path $Msix)) { throw "Package not found: $Msix" }
if ((Split-Path -Leaf $Msix) -notmatch [regex]::Escape($listing.version)) {
    throw "$Msix does not look like version $($listing.version) from $ListingFile."
}

$priceId = $listing.pricing.priceId
$trialPeriod = $listing.pricing.trialPeriod
if ($priceId -notmatch '^(Free|Tier\d+)$' -or [string]::IsNullOrWhiteSpace($trialPeriod)) {
    throw "Set pricing.priceId (Free or TierNNNN) and pricing.trialPeriod in $ListingFile."
}

# Partner Center can report a managed price as "Base", which the submission API will not
# take back. State the price explicitly instead; the draft is checked below before anything
# is submitted.
Write-Host "Uploading $Msix to $productId as a draft (base price $priceId, trial $trialPeriod)"
Invoke-MsStore publish $Msix --appId $productId --noCommit --priceId $priceId | Write-Host

$submission = (Invoke-MsStore submission get $productId) -join "`n" | ConvertFrom-Json
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$screenshots = @{}  # name inside the upload archive -> file in this repository
foreach ($language in $listing.listings.PSObject.Properties.Name) {
    $wanted = $listing.listings.$language
    $current = $submission.Listings.$language
    $new = $wanted.newListing
    if (!$current) {
        if (!$new) {
            throw "Partner Center has no '$language' listing. Add a newListing entry for it in $ListingFile, or add the language in Partner Center."
        }
        $current = [pscustomobject]@{}
        $submission.Listings | Add-Member -NotePropertyName $language -NotePropertyValue $current
    }
    if (!$current.BaseListing) { Set-Field $current 'BaseListing' ([pscustomobject]@{}) }
    $base = $current.BaseListing
    # Fill title and description only when the live listing lacks them.
    $existingImages = @($base.Images | Where-Object { $_ })
    $existingShots = @($existingImages | Where-Object { $_.ImageType -eq 'Screenshot' })
    $paths = @($wanted.releaseScreenshots | Where-Object { $_ })
    if ($new) {
        if ([string]::IsNullOrWhiteSpace($base.Title)) { Set-Field $base 'Title' $new.title }
        if ([string]::IsNullOrWhiteSpace($base.Description)) { Set-Field $base 'Description' $new.description }
        if (!$existingShots.Count) { $paths += @($new.screenshots) }
    }
    # The AI paragraph and feature go first, so everyone sees them. A description that
    # already holds the paragraph is left as it is.
    if ($wanted.descriptionIntro) {
        $description = [string]$base.Description
        if (!$description.Contains($wanted.descriptionIntro)) {
            $description = if ([string]::IsNullOrWhiteSpace($description)) { $wanted.descriptionIntro } else { "$($wanted.descriptionIntro)`n`n$description" }
            if ($description.Length -gt 10000) { throw "$language description would be over 10,000 characters." }
            Set-Field $base 'Description' $description
        }
    }
    if ($wanted.leadFeature) {
        $features = @($wanted.leadFeature) + @($base.Features | Where-Object { $_ -and $_ -ne $wanted.leadFeature })
        if ($features.Count -gt 20) { throw "$language would have more than 20 product features." }
        Set-Field $base 'Features' $features
    }
    if ($paths.Count) {
        if ($paths.Count -gt 10) { throw "$language has more than ten screenshots to upload." }
        $images = @(foreach ($path in $paths) {
            $file = Join-Path $root $path
            if (!(Test-Path -LiteralPath $file -PathType Leaf)) { throw "Screenshot not found: $file" }
            $name = "listings/$language/$(Split-Path -Leaf $file)"
            if ($screenshots.ContainsKey($name)) { throw "Duplicate screenshot name: $name" }
            $screenshots[$name] = $file
            [pscustomobject]@{ FileName = $name; FileStatus = 'PendingUpload'; ImageType = 'Screenshot' }
        })
        $oldShots = @($existingShots | Where-Object {
            $leaf = $_.FileName -replace '^.*[/\\]', ''
            !$screenshots.ContainsKey("listings/$language/$leaf")
        })
        $keep = 10 - $images.Count
        $otherImages = @($existingImages | Where-Object { $_.ImageType -ne 'Screenshot' })
        if ($keep -gt 0) { $images += @($oldShots | Select-Object -First $keep) }
        Set-Field $base 'Images' ($otherImages + $images)
        Write-Host "$language listing: uploading $($paths.Count) screenshots"
    }
    Set-Field $base 'ReleaseNotes' $wanted.releaseNotes
    Set-Field $base 'Keywords' @($wanted.searchTerms)
    Set-Field $base 'ShortDescription' $wanted.shortDescription
    Write-Host "$language listing: release notes, $($wanted.searchTerms.Count) search terms, short description"
}
if (!$submission.Pricing) { throw 'The draft has no pricing. Nothing was submitted; check Pricing and availability in Partner Center.' }
Set-Field $submission.Pricing 'PriceId' $priceId
Set-Field $submission.Pricing 'TrialPeriod' $trialPeriod

$json = $submission | ConvertTo-Json -Depth 100 -Compress
# Windows limits a command line to 32,767 characters, and seven full listings pass that, so the
# submission goes to msstore in a file when its --payload option is there. Checked before
# anything is uploaded.
$usePayloadFile = ((& msstore submission update --help) -join "`n") -match '--payload'
if (!$usePayloadFile -and $json.Length -gt 30000) {
    throw "The submission is $($json.Length) characters, too long to pass to msstore on the command line, and this msstore has no --payload option. Update the Microsoft Store CLI. Nothing was submitted."
}
# The draft has one upload archive, so new screenshots go up together with the new package,
# replacing the archive that holds only the package.
if ($screenshots.Count) {
    if (!$submission.FileUploadUrl) { throw 'The draft has no upload address for screenshots. Nothing was submitted.' }
    $pending = @($submission.ApplicationPackages | Where-Object { $_.FileStatus -eq 'PendingUpload' })
    if ($pending.Count -ne 1) {
        throw "Expected one package waiting for upload, found $($pending.Count). Nothing was submitted."
    }
    $work = Join-Path ([IO.Path]::GetTempPath()) "thermalprint-store-$([guid]::NewGuid())"
    $stage = Join-Path $work 'files'
    $files = @{ $pending[0].FileName = (Resolve-Path $Msix).Path } + $screenshots
    foreach ($name in $files.Keys) {
        $target = Join-Path $stage $name
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $target) | Out-Null
        Copy-Item -LiteralPath $files[$name] -Destination $target
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = Join-Path $work 'upload.zip'
    [IO.Compression.ZipFile]::CreateFromDirectory($stage, $archive)
    # A '+' in the signed address must stay encoded. The address is a secret: never print it.
    $address = $submission.FileUploadUrl.Replace('+', '%2B')
    Invoke-RestMethod -Method Put -Uri $address -InFile $archive -ContentType 'application/zip' `
        -Headers @{ 'x-ms-blob-type' = 'BlockBlob' } | Out-Null
    Remove-Item -Recurse -Force $work
    Write-Host "Uploaded the package and $($screenshots.Count) new screenshots"
}

if ($usePayloadFile) {
    $payload = Join-Path ([IO.Path]::GetTempPath()) "thermalprint-submission-$([guid]::NewGuid()).json"
    [IO.File]::WriteAllText($payload, $json, (New-Object Text.UTF8Encoding $false))
    try {
        Invoke-MsStore submission update $productId --payload $payload | Write-Host
    } finally {
        Remove-Item -Force -LiteralPath $payload
    }
} else {
    Invoke-MsStore submission update $productId $json | Write-Host
}

# Read it back so a field the API ignored fails here, not silently in the Store.
$saved = (Invoke-MsStore submission get $productId) -join "`n" | ConvertFrom-Json
foreach ($language in $listing.listings.PSObject.Properties.Name) {
    $base = $saved.Listings.$language.BaseListing
    $want = @($listing.listings.$language.searchTerms) -join '|'
    $have = @($base.Keywords) -join '|'
    if ($have -ne $want) { throw "$language search terms did not save (have '$have')." }
    if ($base.ReleaseNotes -ne $listing.listings.$language.releaseNotes) { throw "$language release notes did not save." }
    $intro = $listing.listings.$language.descriptionIntro
    if ($intro -and !([string]$base.Description).Contains($intro)) { throw "$language description did not save." }
    $feature = $listing.listings.$language.leadFeature
    if ($feature -and @($base.Features)[0] -ne $feature) { throw "$language features did not save." }
    foreach ($path in @($listing.listings.$language.releaseScreenshots | Where-Object { $_ })) {
        $name = "listings/$language/$(Split-Path -Leaf $path)"
        if (!($base.Images | Where-Object { $_.FileName -eq $name -and $_.ImageType -eq 'Screenshot' })) {
            throw "$language screenshot did not save: $name"
        }
    }
}
# Never commit a draft whose price or trial differs from what the app is sold at.
if ($saved.Pricing.PriceId -ne $priceId) {
    throw "The draft's base price is '$($saved.Pricing.PriceId)', not $priceId. Nothing was submitted; review the draft in Partner Center."
}
if ($saved.Pricing.TrialPeriod -ne $trialPeriod) {
    throw "The draft's trial is '$($saved.Pricing.TrialPeriod)', not $trialPeriod. Nothing was submitted; review the draft in Partner Center."
}
$overrides = if ($saved.Pricing.MarketSpecificPricings) { @($saved.Pricing.MarketSpecificPricings.PSObject.Properties).Count } else { 0 }
Write-Host "Pricing: base $priceId, trial $trialPeriod, $overrides market-specific prices"

if ($NoSubmit) {
    Write-Host "Draft saved. Submit it in Partner Center when ready."
} else {
    Invoke-MsStore submission publish $productId | Write-Host
    Write-Host "Submitted $productId $($listing.version) for certification."
}
