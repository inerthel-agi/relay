use super::*;

// The sample reader only receives numbers. Never wait behind a cache writer.
fn usage(
    sizes: impl ExactSizeIterator<Item = (usize, usize)>,
    items: usize,
    bytes: usize,
) -> [usize; 5] {
    let count = sizes.len();
    let (mut used, mut capacity) = (0, 0);
    for (len, reserved) in sizes {
        used += len;
        capacity += reserved;
    }
    [count, items, used, bytes, capacity]
}

impl AppCore {
    fn cache_usage(&self) -> Option<[[usize; 5]; 3]> {
        let media = self.cached_media.try_read().ok()?;
        let audio = self.media_audio.try_read().ok()?;
        let artwork = self.media_artwork.try_read().ok()?;
        Some([
            usage(
                media
                    .iter()
                    .map(|item| (item.bytes.len(), item.buffer_capacity)),
                MEDIA_CACHE_ITEM_LIMIT,
                MEDIA_CACHE_BYTE_LIMIT,
            ),
            usage(
                audio
                    .iter()
                    .map(|item| (item.bytes.len(), item.buffer_capacity)),
                MEDIA_AUDIO_CACHE_LIMIT,
                MEDIA_AUDIO_CACHE_BYTE_LIMIT,
            ),
            usage(
                artwork
                    .iter()
                    .map(|item| (item.bytes.len(), item.buffer_capacity)),
                ARTWORK_CACHE_LIMIT,
                ARTWORK_CACHE_BYTE_LIMIT,
            ),
        ])
    }

    /// One local, output-only snapshot per connection. No polling or files.
    #[cfg(windows)]
    pub(crate) async fn serve_cache_usage(self: Arc<Self>) -> std::io::Result<()> {
        use tokio::io::AsyncWriteExt;

        let name = format!(r"\\.\pipe\Relay.CacheUsage.v1.{}", std::process::id());
        let mut pipe = crate::diagnostic_pipe::create(&name, true)?;
        loop {
            pipe.connect().await?;
            // Keep the name reserved while the previous reader drains its response.
            let next = crate::diagnostic_pipe::create(&name, false)?;
            if let Some(stats) = self.cache_usage() {
                // Append capacities after the original 96 bytes for older sample readers.
                let bytes: Vec<_> = stats
                    .iter()
                    .flat_map(|row| &row[..4])
                    .chain(stats.iter().map(|row| &row[4]))
                    .flat_map(|&n| (n as u64).to_le_bytes())
                    .collect();
                let _ = pipe.write_all(&bytes).await;
            }
            pipe = next;
        }
    }

    pub async fn cache_artwork(&self, id: String, artwork: EmbeddedArtwork) {
        let mut cache = self.media_artwork.write().await;
        cache.retain(|item| item.id != id);
        cache.push_front(MediaArtwork {
            id,
            content_type: artwork.content_type,
            buffer_capacity: artwork.bytes.capacity(),
            bytes: Bytes::from(artwork.bytes),
        });
        while cache.len() > ARTWORK_CACHE_LIMIT
            || cache.iter().map(|item| item.bytes.len()).sum::<usize>() > ARTWORK_CACHE_BYTE_LIMIT
        {
            cache.pop_back();
        }
    }

    pub(super) async fn cached_artwork_bytes(&self, id: &str) -> Option<Vec<u8>> {
        self.media_artwork
            .read()
            .await
            .iter()
            .find(|item| item.id == id)
            .map(|item| item.bytes.to_vec())
    }

    pub async fn cache_audio(&self, id: String, content_type: String, bytes: Vec<u8>) {
        let mut cache = self.media_audio.write().await;
        cache.retain(|item| item.id != id);
        cache.push_front(MediaAudio {
            id,
            content_type,
            buffer_capacity: bytes.capacity(),
            bytes: Bytes::from(bytes),
        });
        while cache.len() > MEDIA_AUDIO_CACHE_LIMIT
            || cache.iter().map(|item| item.bytes.len()).sum::<usize>()
                > MEDIA_AUDIO_CACHE_BYTE_LIMIT
        {
            cache.pop_back();
        }
    }

    pub async fn embed_claimed(&self, id: &str) -> bool {
        self.processed_embed_ids
            .read()
            .await
            .iter()
            .any(|claimed| claimed == id)
    }

    pub async fn claim_embed(&self, id: String) -> bool {
        let mut processed = self.processed_embed_ids.write().await;
        if processed.contains(&id) {
            return false;
        }
        processed.push_front(id);
        processed.truncate(PROCESSED_EMBED_LIMIT);
        true
    }

    pub async fn cache_media(&self, id: String, content_type: String, bytes: Vec<u8>) {
        let mut cache = self.cached_media.write().await;
        cache.retain(|item| item.id != id);
        cache.push_front(CachedMedia {
            id,
            content_type,
            buffer_capacity: bytes.capacity(),
            bytes: Bytes::from(bytes),
        });
        while cache.len() > MEDIA_CACHE_ITEM_LIMIT
            || cache.iter().map(|item| item.bytes.len()).sum::<usize>() > MEDIA_CACHE_BYTE_LIMIT
        {
            cache.pop_back();
        }
    }

    pub async fn cached_media_bytes(&self, id: &str) -> Option<Vec<u8>> {
        self.cached_media
            .read()
            .await
            .iter()
            .find(|item| item.id == id)
            .map(|item| item.bytes.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn usage_counts_only_retained_payloads_and_never_waits_for_writers() {
        let dir = tempfile::tempdir().unwrap();
        let core = AppCore::load(dir.path().join("fixture.json")).unwrap();
        let mut expected = [
            [0, MEDIA_CACHE_ITEM_LIMIT, 0, MEDIA_CACHE_BYTE_LIMIT, 0],
            [
                0,
                MEDIA_AUDIO_CACHE_LIMIT,
                0,
                MEDIA_AUDIO_CACHE_BYTE_LIMIT,
                0,
            ],
            [0, ARTWORK_CACHE_LIMIT, 0, ARTWORK_CACHE_BYTE_LIMIT, 0],
        ];
        assert_eq!(core.cache_usage(), Some(expected));
        for n in 0..=MEDIA_CACHE_ITEM_LIMIT {
            let mut data = Vec::with_capacity(n + 11);
            data.resize(n, 0);
            if n > 0 {
                expected[0][4] += data.capacity();
            }
            core.cache_media(n.to_string(), "image/png".into(), data)
                .await;
        }
        for size in [9, 3] {
            let mut data = Vec::with_capacity(size + 20);
            data.resize(size, 0);
            expected[1][4] = data.capacity();
            core.cache_audio("same".into(), "audio/wav".into(), data)
                .await;
        }
        let mut cover = Vec::with_capacity(64);
        cover.extend_from_slice(b"fixture");
        expected[2][4] = cover.capacity();
        core.cache_artwork(
            "cover".into(),
            EmbeddedArtwork {
                content_type: "image/png".into(),
                bytes: cover,
            },
        )
        .await;
        expected[0][0] = MEDIA_CACHE_ITEM_LIMIT;
        expected[0][2] = (1..=MEDIA_CACHE_ITEM_LIMIT).sum();
        expected[1][0] = 1;
        expected[1][2] = 3;
        expected[2][0] = 1;
        expected[2][2] = 7;
        assert_eq!(core.cache_usage(), Some(expected));
        let guard = core.media_audio.write().await;
        assert_eq!(core.cache_usage(), None);
        drop(guard);
        assert_eq!(core.cache_usage(), Some(expected));
    }
}
