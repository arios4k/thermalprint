//! The Microsoft Store listing that the release workflow submits. A version bump without new
//! "What's new" text, or search terms the Store would reject, fails here instead of in Partner Center.
use serde_json::Value;
use std::collections::HashSet;

const LISTING: &str = include_str!("../packaging/windows/store-listing.json");
const LANGUAGES: [&str; 7] = ["en-us", "es", "de", "fr", "pt-br", "it", "id"];
const MANIFEST: &str = include_str!("../packaging/windows/AppxManifest.xml");

fn listing() -> Value {
    serde_json::from_str(LISTING).expect("store-listing.json is valid JSON")
}

#[test]
fn the_listing_matches_the_crate_version() {
    let listing = listing();
    assert_eq!(
        listing["version"],
        env!("CARGO_PKG_VERSION"),
        "update packaging/windows/store-listing.json (version and releaseNotes) for the new version"
    );
    for language in LANGUAGES {
        let notes = listing["listings"][language]["releaseNotes"]
            .as_str()
            .unwrap_or_else(|| panic!("{language} needs releaseNotes"));
        assert!(
            notes.contains(env!("CARGO_PKG_VERSION")),
            "the {language} release notes should name version {}",
            env!("CARGO_PKG_VERSION")
        );
        assert!(
            notes.chars().count() <= 1500,
            "{language} release notes are over 1,500 characters"
        );
    }
}

#[test]
fn every_package_language_has_a_listing_and_nothing_else() {
    let listing = listing();
    let mut keys: Vec<&str> = listing["listings"]
        .as_object()
        .expect("listings is an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    let mut expected = LANGUAGES.to_vec();
    expected.sort_unstable();
    assert_eq!(keys, expected);
}

#[test]
fn the_package_declares_exactly_the_listed_languages() {
    let declared: Vec<&str> = MANIFEST
        .split("<Resource Language=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    assert_eq!(declared, LANGUAGES);
}

/// Languages added after the first submission carry what the Store needs to create them.
#[test]
fn new_listings_have_a_title_description_and_store_sized_screenshots() {
    let listing = listing();
    for language in ["pt-br", "it", "id"] {
        let new = &listing["listings"][language]["newListing"];
        assert_eq!(new["title"], "ThermalPrint", "{language}");
        let description = new["description"]
            .as_str()
            .unwrap_or_else(|| panic!("{language} needs a description"));
        assert!(!description.is_empty() && description.chars().count() <= 10_000);
        let screenshots = new["screenshots"]
            .as_array()
            .unwrap_or_else(|| panic!("{language} needs screenshots"));
        assert!((1..=10).contains(&screenshots.len()), "{language}");
        for path in screenshots {
            let path = path.as_str().expect("screenshot paths are strings");
            let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
            let (width, height) =
                image::image_dimensions(&file).unwrap_or_else(|error| panic!("{path}: {error}"));
            assert!(width >= 1366 && height >= 768, "{path} is too small");
        }
    }
}

#[test]
fn release_screenshots_cover_both_features_in_every_language() {
    let listing = listing();
    for language in LANGUAGES {
        let screenshots = listing["listings"][language]["releaseScreenshots"]
            .as_array()
            .unwrap_or_else(|| panic!("{language} needs release screenshots"));
        assert_eq!(screenshots.len(), 2);
        for (path, feature) in screenshots.iter().zip(["assist-crop", "label-check"]) {
            let path = path.as_str().expect("screenshot paths are strings");
            assert_eq!(
                path,
                format!("docs/store/screenshots/{language}/{feature}.png")
            );
            let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
            let (width, height) =
                image::image_dimensions(&file).unwrap_or_else(|error| panic!("{path}: {error}"));
            assert!(width >= 1366 && height >= 768, "{path} is too small");
        }
    }
}

#[test]
fn search_terms_fit_the_store_rules_and_never_repeat_a_word() {
    let listing = listing();
    for language in LANGUAGES {
        let terms: Vec<&str> = listing["listings"][language]["searchTerms"]
            .as_array()
            .unwrap_or_else(|| panic!("{language} needs searchTerms"))
            .iter()
            .map(|t| t.as_str().expect("search terms are strings"))
            .collect();
        assert!(
            (1..=7).contains(&terms.len()),
            "{language}: the Store allows up to 7 search terms"
        );
        let mut seen = HashSet::new();
        let mut words = 0;
        for term in &terms {
            assert!(
                term.chars().count() <= 30,
                "{language}: \"{term}\" is over 30 characters"
            );
            for word in term.split_whitespace() {
                words += 1;
                let word = word.to_lowercase();
                assert!(
                    !word.contains("thermalprint"),
                    "{language}: the app name is already searchable"
                );
                assert!(
                    seen.insert(word.clone()),
                    "{language}: \"{word}\" is repeated"
                );
            }
        }
        assert!(
            words <= 21,
            "{language}: {words} words, the Store allows 21"
        );
        let short = listing["listings"][language]["shortDescription"]
            .as_str()
            .unwrap_or_else(|| panic!("{language} needs a shortDescription"));
        assert!(!short.is_empty() && short.chars().count() <= 1000);
    }
}

#[test]
fn pricing_names_a_price_and_a_trial_the_store_accepts() {
    let listing = listing();
    let price = listing["pricing"]["priceId"]
        .as_str()
        .expect("pricing.priceId is set");
    assert!(
        price == "Free"
            || price
                .strip_prefix("Tier")
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())),
        "pricing.priceId must be Free or a Store tier such as Tier1052 ($4.99), not {price}"
    );
    if price == "Free" {
        assert_eq!(
            listing["pricing"]["trialPeriod"], "NoFreeTrial",
            "a free app has no trial"
        );
    }
    let trial = listing["pricing"]["trialPeriod"]
        .as_str()
        .expect("pricing.trialPeriod is set");
    assert!(
        [
            "NoFreeTrial",
            "OneDay",
            "SevenDays",
            "FifteenDays",
            "ThirtyDays",
            "TrialNeverExpires"
        ]
        .contains(&trial),
        "pricing.trialPeriod {trial} is not a Store trial value"
    );
}

/// The AI labels paragraph and feature that lead every listing (see packaging/windows/README.md).
#[test]
fn every_listing_leads_with_the_ai_labels_feature() {
    let listing = listing();
    for language in LANGUAGES {
        let entry = &listing["listings"][language];
        let intro = entry["descriptionIntro"]
            .as_str()
            .unwrap_or_else(|| panic!("{language} needs descriptionIntro"));
        assert!(
            intro.contains("Claude") && intro.contains("MCP"),
            "{language} descriptionIntro should name Claude and MCP"
        );
        assert!(
            intro.chars().count() <= 2_000,
            "{language} descriptionIntro is too long"
        );
        let feature = entry["leadFeature"]
            .as_str()
            .unwrap_or_else(|| panic!("{language} needs leadFeature"));
        assert!(
            !feature.is_empty() && feature.chars().count() <= 200,
            "{language} leadFeature must be 1 to 200 characters"
        );
    }
}
