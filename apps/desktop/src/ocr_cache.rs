//! OCR result cache keyed by the document's OCR-relevant source revision and
//! selected OCR region.
//!
//! Viewport zoom/pan and ordinary annotation edits do not change the source
//! revision, so cached results remain valid across those changes.

use lugsnap_core::domain::{OcrDocument, Rect};

/// Cached OCR document paired with the source revision and region that produced it.
#[derive(Debug, Default)]
pub struct OcrCache {
    entry: Option<(u64, Option<Rect>, OcrDocument)>,
}

impl OcrCache {
    /// Creates an empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the cached document if both revision and region match.
    pub fn get(&self, source_revision: u64, region: Option<Rect>) -> Option<&OcrDocument> {
        self.entry
            .as_ref()
            .filter(|(revision, cached_region, _)| {
                *revision == source_revision && *cached_region == region
            })
            .map(|(_, _, document)| document)
    }

    /// Stores a document for `source_revision` and `region`, replacing stale entries.
    pub fn store(&mut self, source_revision: u64, region: Option<Rect>, document: OcrDocument) {
        self.entry = Some((source_revision, region, document));
    }

    /// Drops the cached document when it no longer matches `source_revision`.
    /// Returns `true` when an entry was removed.
    pub fn clear_if_stale(&mut self, source_revision: u64) -> bool {
        let stale = self
            .entry
            .as_ref()
            .is_some_and(|(revision, _, _)| *revision != source_revision);
        if stale {
            self.entry = None;
        }
        stale
    }

    /// Drops the cached document when its region no longer matches.
    #[cfg(test)]
    pub fn clear_if_region_changed(&mut self, region: Option<Rect>) -> bool {
        let stale = self
            .entry
            .as_ref()
            .is_some_and(|(_, cached_region, _)| *cached_region != region);
        if stale {
            self.entry = None;
        }
        stale
    }

    /// Removes any cached entry.
    #[cfg(test)]
    pub fn clear(&mut self) {
        self.entry = None;
    }
}

#[cfg(test)]
mod tests {
    use lugsnap_core::domain::{OcrDocument, OcrLanguage, Rect};

    use super::*;

    fn document() -> OcrDocument {
        OcrDocument::new(OcrLanguage::default(), Vec::new())
    }

    fn region() -> Rect {
        Rect::new(10, 20, 30, 40).expect("rect")
    }

    #[test]
    fn cache_hits_only_for_matching_revision_and_region() {
        let mut cache = OcrCache::new();
        assert!(cache.get(1, None).is_none());
        cache.store(1, None, document());
        assert!(cache.get(1, None).is_some());
        assert!(cache.get(2, None).is_none());
        assert!(cache.get(1, Some(region())).is_none());
        cache.store(1, Some(region()), document());
        assert!(cache.get(1, Some(region())).is_some());
        assert!(cache.get(1, None).is_none());
    }

    #[test]
    fn stale_entries_are_cleared_on_revision_change() {
        let mut cache = OcrCache::new();
        cache.store(4, Some(region()), document());
        assert!(!cache.clear_if_stale(4));
        assert!(cache.get(4, Some(region())).is_some());
        assert!(cache.clear_if_stale(5));
        assert!(cache.get(4, Some(region())).is_none());
        assert!(!cache.clear_if_stale(5));
    }

    #[test]
    fn region_change_invalidates_previous_result() {
        let mut cache = OcrCache::new();
        cache.store(1, Some(region()), document());
        assert!(cache.clear_if_region_changed(None));
        assert!(cache.get(1, Some(region())).is_none());
        assert!(!cache.clear_if_region_changed(None));
    }

    #[test]
    fn storing_replaces_previous_entry_and_clear_empties_cache() {
        let mut cache = OcrCache::new();
        cache.store(1, None, document());
        cache.store(2, Some(region()), document());
        assert!(cache.get(1, None).is_none());
        assert!(cache.get(2, Some(region())).is_some());
        cache.clear();
        assert!(cache.get(2, Some(region())).is_none());
    }
}
