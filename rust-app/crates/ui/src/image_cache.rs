//! Collision-safe, byte-bounded LRU cache for inline compressed [`gpui::Image`] payloads.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use gpui::{Image, ImageFormat};

const DEFAULT_MAX_ENTRIES: usize = 512;
const DEFAULT_MAX_BYTES: usize = 64 * 1024 * 1024;

struct CacheEntry {
    image: Arc<Image>,
    byte_len: usize,
    last_used: u64,
}

struct InlineImageCache {
    buckets: HashMap<u64, Vec<CacheEntry>>,
    entry_count: usize,
    total_bytes: usize,
    access_seq: u64,
    max_entries: usize,
    max_bytes: usize,
}

impl InlineImageCache {
    fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            buckets: HashMap::new(),
            entry_count: 0,
            total_bytes: 0,
            access_seq: 0,
            max_entries,
            max_bytes,
        }
    }

    fn next_seq(&mut self) -> u64 {
        self.access_seq = self.access_seq.saturating_add(1);
        self.access_seq
    }

    fn get_with_hash(&mut self, hash: u64, bytes: &[u8]) -> Option<Arc<Image>> {
        let seq = self.next_seq();
        let bucket = self.buckets.get_mut(&hash)?;
        for entry in bucket.iter_mut() {
            if entry.image.bytes.as_slice() == bytes {
                entry.last_used = seq;
                return Some(Arc::clone(&entry.image));
            }
        }
        None
    }

    fn insert_with_hash(&mut self, hash: u64, image: Arc<Image>) {
        let byte_len = image.bytes.len();
        if self.max_entries == 0 || self.max_bytes == 0 || byte_len > self.max_bytes {
            return;
        }
        let seq = self.next_seq();
        if let Some(bucket) = self.buckets.get_mut(&hash) {
            for entry in bucket.iter_mut() {
                if entry.image.bytes.as_slice() == image.bytes.as_slice() {
                    entry.last_used = seq;
                    return;
                }
            }
        }
        while self.entry_count >= self.max_entries
            || self.total_bytes.saturating_add(byte_len) > self.max_bytes
        {
            if !self.evict_lru() {
                break;
            }
        }
        self.buckets.entry(hash).or_default().push(CacheEntry {
            image,
            byte_len,
            last_used: seq,
        });
        self.entry_count = self.entry_count.saturating_add(1);
        self.total_bytes = self.total_bytes.saturating_add(byte_len);
    }

    fn evict_lru(&mut self) -> bool {
        let mut oldest: Option<(u64, usize, u64)> = None;
        for (&hash, bucket) in &self.buckets {
            for (idx, entry) in bucket.iter().enumerate() {
                match oldest {
                    None => oldest = Some((hash, idx, entry.last_used)),
                    Some((_, _, best_seq)) if entry.last_used < best_seq => {
                        oldest = Some((hash, idx, entry.last_used));
                    }
                    Some(_) => {}
                }
            }
        }
        let Some((hash, idx, _)) = oldest else {
            return false;
        };
        let mut remove_bucket = false;
        if let Some(bucket) = self.buckets.get_mut(&hash) {
            let removed = bucket.swap_remove(idx);
            self.entry_count = self.entry_count.saturating_sub(1);
            self.total_bytes = self.total_bytes.saturating_sub(removed.byte_len);
            remove_bucket = bucket.is_empty();
        }
        if remove_bucket {
            self.buckets.remove(&hash);
        }
        true
    }
}

fn fnv1a_bytes_key(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01B3);
    }
    hash ^ (u64::try_from(bytes.len())
        .unwrap_or(u64::MAX)
        .rotate_left(17))
}

static INLINE_IMAGE_CACHE: OnceLock<Mutex<InlineImageCache>> = OnceLock::new();

/// Decodes raw compressed image bytes (`PNG`, `JPEG`, `WebP`, `GIF`, `ICO`) into a cached GPU [`Image`].
#[must_use]
pub fn decode_inline_image(bytes: &[u8]) -> Option<Arc<Image>> {
    if bytes.is_empty() {
        return None;
    }
    let key = fnv1a_bytes_key(bytes);
    let cache = INLINE_IMAGE_CACHE.get_or_init(|| {
        Mutex::new(InlineImageCache::new(
            DEFAULT_MAX_ENTRIES,
            DEFAULT_MAX_BYTES,
        ))
    });
    if let Some(hit) = cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_with_hash(key, bytes)
    {
        return Some(hit);
    }

    let guessed = image::guess_format(bytes).ok()?;
    let gpui_fmt = match guessed {
        image::ImageFormat::Png => ImageFormat::Png,
        image::ImageFormat::Jpeg => ImageFormat::Jpeg,
        image::ImageFormat::WebP => ImageFormat::Webp,
        image::ImageFormat::Gif => ImageFormat::Gif,
        image::ImageFormat::Bmp => ImageFormat::Bmp,
        image::ImageFormat::Tiff => ImageFormat::Tiff,
        image::ImageFormat::Ico => ImageFormat::Ico,
        image::ImageFormat::Pnm => ImageFormat::Pnm,
        _ => return None,
    };
    let decoded = Arc::new(Image::from_bytes(gpui_fmt, bytes.to_vec()));
    cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert_with_hash(key, Arc::clone(&decoded));
    Some(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_png(rgb: [u8; 3]) -> Vec<u8> {
        let mut out = Vec::new();
        let img = image::RgbImage::from_pixel(2, 2, image::Rgb(rgb));
        let mut cursor = std::io::Cursor::new(&mut out);
        img.write_to(&mut cursor, image::ImageFormat::Png)
            .expect("encode test png");
        out
    }

    #[test]
    fn inline_cache_handles_hash_collision_without_substitution() {
        let mut cache = InlineImageCache::new(4, 1024);
        let a_bytes = vec![1_u8, 2, 3, 4];
        let b_bytes = vec![9_u8, 8, 7, 6];
        let img_a = Arc::new(Image::from_bytes(ImageFormat::Png, a_bytes.clone()));
        let img_b = Arc::new(Image::from_bytes(ImageFormat::Png, b_bytes.clone()));

        let forced_hash = 0xDEAD_BEEF_u64;
        cache.insert_with_hash(forced_hash, Arc::clone(&img_a));
        cache.insert_with_hash(forced_hash, Arc::clone(&img_b));

        assert_eq!(cache.entry_count, 2);
        let hit_a = cache.get_with_hash(forced_hash, &a_bytes).expect("hit a");
        let hit_b = cache.get_with_hash(forced_hash, &b_bytes).expect("hit b");
        assert!(Arc::ptr_eq(&hit_a, &img_a));
        assert!(Arc::ptr_eq(&hit_b, &img_b));
        assert!(cache.get_with_hash(forced_hash, &[5, 5, 5]).is_none());
    }

    #[test]
    fn inline_cache_evicts_lru_by_entry_limit() {
        let mut cache = InlineImageCache::new(2, 1024);
        let a = vec![1_u8, 1];
        let b = vec![2_u8, 2];
        let c = vec![3_u8, 3];
        let img_a = Arc::new(Image::from_bytes(ImageFormat::Png, a.clone()));
        let img_b = Arc::new(Image::from_bytes(ImageFormat::Png, b.clone()));
        let img_c = Arc::new(Image::from_bytes(ImageFormat::Png, c.clone()));

        cache.insert_with_hash(1, Arc::clone(&img_a));
        cache.insert_with_hash(2, Arc::clone(&img_b));
        // Touch `a` so `b` becomes least-recently-used.
        assert!(cache.get_with_hash(1, &a).is_some());
        cache.insert_with_hash(3, Arc::clone(&img_c));

        assert_eq!(cache.entry_count, 2);
        assert!(cache.get_with_hash(1, &a).is_some(), "hot entry kept");
        assert!(cache.get_with_hash(2, &b).is_none(), "LRU entry evicted");
        assert!(cache.get_with_hash(3, &c).is_some(), "new entry present");
    }

    #[test]
    fn inline_cache_enforces_byte_budget_and_skips_oversized() {
        let mut cache = InlineImageCache::new(10, 10);
        let a = vec![1_u8; 6];
        let b = vec![2_u8; 6];
        let huge = vec![3_u8; 16];

        cache.insert_with_hash(1, Arc::new(Image::from_bytes(ImageFormat::Png, a.clone())));
        assert_eq!(cache.total_bytes, 6);

        // Oversized entry must not evict existing hot cache entry or blow budget.
        cache.insert_with_hash(2, Arc::new(Image::from_bytes(ImageFormat::Png, huge)));
        assert_eq!(cache.entry_count, 1);
        assert_eq!(cache.total_bytes, 6);
        assert!(cache.get_with_hash(1, &a).is_some());

        // Inserting `b` (6 bytes) exceeds 10 bytes, so `a` is evicted.
        cache.insert_with_hash(3, Arc::new(Image::from_bytes(ImageFormat::Png, b.clone())));
        assert_eq!(cache.entry_count, 1);
        assert_eq!(cache.total_bytes, 6);
        assert!(cache.get_with_hash(1, &a).is_none());
        assert!(cache.get_with_hash(3, &b).is_some());
    }

    #[test]
    fn decode_inline_image_returns_cached_arc_and_rejects_empty() {
        assert!(decode_inline_image(&[]).is_none());
        let png = make_png([212, 168, 83]);
        let first = decode_inline_image(&png).expect("decode first");
        let second = decode_inline_image(&png).expect("decode second");
        assert!(Arc::ptr_eq(&first, &second));
    }
}
