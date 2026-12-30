use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, RwLock};
use std::time::{Duration, Instant};

const MIB: usize = 1 << 20;
pub(super) const REFRESH: Duration = Duration::from_secs(1);

/// Reserve floor scaled to total system RAM and APU profile (when `POCKETVIN_DSTORAGE_TUNING=1` or bundle).
pub(super) fn reserve_bytes() -> usize {
    pengvin_apu::memory::dstorage_reserve_bytes(
        pengvin_linux::mem::total() as u64,
        pengvin_apu::dstorage_tuning_enabled(),
    ) as usize
}

fn file_cache_floor_bytes() -> usize {
    pengvin_apu::memory::dstorage_file_cache_floor_bytes(
        pengvin_linux::mem::total() as u64,
        pengvin_apu::dstorage_tuning_enabled(),
    ) as usize
}

const DECODED_SHARDS: usize = 8;
const DECODED_BASE: usize = 512 * MIB;
const DECODED_MIN: usize = 4 << 10;
const DECODED_MAX: usize = DECODED_CHUNK;
const DECODED_CHUNK: usize = 8 * MIB;

/// Cards below this size have the keep that grows while the card is short of memory.
const SMALL_CARD_MIB: u64 = 14 << 10;

/// Which keeps of unpacked blocks work: 1 the packed block with its unpacked bytes, 2 the unpacked requests,
/// 4 more of these while a small card is short of memory, 8 the same on any card. Windows with more than six cores
/// and APUs (both Linux and Windows, including 4C handhelds) default to 4: filling the others costs RAM and CPU
/// more than their answers save; a small card gains by its keep. (Test) `PENGVIN_TEST_KEEPS=<sum>`.
fn keeps(which: u8) -> bool {
    static ON: std::sync::LazyLock<u8> = std::sync::LazyLock::new(|| {
        std::env::var("PENGVIN_TEST_KEEPS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or_else(|| {
            let (topology, placement) = pengvin_linux::cpu::host();
            if pengvin_apu::dstorage_tuning_enabled() || (cfg!(windows) && topology.cores_in(&placement.all()) > 6) { 4 } else { 15 }
        })
    });
    *ON & which != 0
}

/// For `PENGVIN_STREAM_TELL`: requests and KiB written to and answered by the two keeps.
pub(super) static TOLD: [std::sync::atomic::AtomicU64; 8] = [const { std::sync::atomic::AtomicU64::new(0) }; 8];

fn told(at: usize, bytes: usize) {
    TOLD[at].fetch_add(1, Ordering::Relaxed);
    TOLD[at + 1].fetch_add((bytes >> 10) as u64, Ordering::Relaxed);
}

#[derive(Default)]
struct FastHasher(u64);

impl Hasher for FastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        let mut h = self.0;
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        h
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.write_u64(u64::from(i));
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub(super) struct DecodedKey {
    dev: u64,
    ino: u64,
    file_size: u64,
    mtime_ns: u64,
    offset: u64,
    source_size: u32,
    intermediate_size: u32,
    destination_size: u32,
    decoding: u32,
}

impl DecodedKey {
    pub(super) fn new(
        (dev, ino, file_size, mtime_ns): (u64, u64, u64, u64),
        offset: u64,
        source_size: u32,
        intermediate_size: u32,
        destination_size: u32,
        decoding: u32,
    ) -> Self {
        Self {
            dev,
            ino,
            file_size,
            mtime_ns,
            offset,
            source_size,
            intermediate_size,
            destination_size,
            decoding,
        }
    }

    fn shard(self) -> usize {
        let mut h = FastHasher::default();
        self.hash(&mut h);
        (h.finish() as usize) & (DECODED_SHARDS - 1)
    }
}

#[derive(Clone, Copy)]
struct Slot {
    chunk: u32,
    off: u32,
    len: u32,
}

struct Chunk {
    data: Vec<u8>,
    keys: Vec<DecodedKey>,
}

impl Chunk {
    fn try_new(bytes: usize) -> Option<Self> {
        let mut data = Vec::new();
        data.try_reserve_exact(bytes).ok()?;
        Some(Self {
            data,
            keys: Vec::with_capacity(64),
        })
    }
}

struct DecodedShard {
    map: HashMap<DecodedKey, Slot, BuildHasherDefault<FastHasher>>,
    chunks: VecDeque<Chunk>,
    oldest: u32,
    max_chunks: usize,
    chunk_bytes: usize,
    limit: usize,
    payload_bytes: usize,
    allocated_bytes: usize,
}

impl Default for DecodedShard {
    fn default() -> Self {
        Self::new(DECODED_CHUNK)
    }
}

impl DecodedShard {
    fn new(chunk_bytes: usize) -> Self {
        Self {
            map: HashMap::default(),
            chunks: VecDeque::new(),
            oldest: 0,
            max_chunks: 0,
            chunk_bytes,
            limit: 0,
            payload_bytes: 0,
            allocated_bytes: 0,
        }
    }

    fn retire(&mut self) -> Option<Chunk> {
        let mut chunk = self.chunks.pop_front()?;
        for key in chunk.keys.drain(..) {
            if self.map.get(&key).is_some_and(|slot| slot.chunk == self.oldest) {
                self.map.remove(&key);
            }
        }
        self.payload_bytes = self.payload_bytes.saturating_sub(chunk.data.len());
        chunk.data.clear();
        self.oldest = self.oldest.wrapping_add(1);
        Some(chunk)
    }

    fn append(&mut self, key: DecodedKey, bytes: &[u8]) {
        if self.max_chunks == 0 || bytes.len() > self.chunk_bytes {
            return;
        }
        if self.chunks.back().is_none_or(|chunk| chunk.data.len() + bytes.len() > self.chunk_bytes) {
            let grown = if self.chunks.len() < self.max_chunks {
                Chunk::try_new(self.chunk_bytes)
            } else {
                None
            };
            let is_new = grown.is_some();
            let Some(chunk) = grown.or_else(|| self.retire()) else {
                return;
            };
            if is_new {
                self.allocated_bytes = self.allocated_bytes.saturating_add(chunk.data.capacity());
            }
            self.chunks.push_back(chunk);
        }
        let newest = self.oldest.wrapping_add(self.chunks.len() as u32 - 1);
        let Some(chunk) = self.chunks.back_mut() else {
            return;
        };
        let slot = Slot { chunk: newest, off: chunk.data.len() as u32, len: bytes.len() as u32 };
        chunk.data.extend_from_slice(bytes);
        self.payload_bytes = self.payload_bytes.saturating_add(bytes.len());
        chunk.keys.push(key);
        self.map.insert(key, slot);
    }

    fn shrink_to(&mut self, limit: usize) -> Vec<Chunk> {
        self.limit = limit;
        self.max_chunks = limit / self.chunk_bytes;
        let mut dropped = Vec::new();
        while self.chunks.len() > self.max_chunks {
            if let Some(chunk) = self.retire() {
                self.allocated_bytes = self.allocated_bytes.saturating_sub(chunk.data.capacity());
                dropped.push(chunk);
            }
        }
        dropped
    }

    fn leaves_soon(&self, slot: Slot) -> bool {
        let after = slot.chunk.wrapping_sub(self.oldest) as usize;
        self.chunks.len() == self.max_chunks && after * 2 + 1 < self.chunks.len()
    }

    fn read_into(&self, key: DecodedKey, dst: &mut [u8]) -> Option<bool> {
        let slot = *self.map.get(&key)?;
        if dst.len() != slot.len as usize {
            return None;
        }
        let off = slot.off as usize;
        let chunk = &self.chunks[slot.chunk.wrapping_sub(self.oldest) as usize];
        dst.copy_from_slice(&chunk.data[off..off + dst.len()]);
        Some(self.leaves_soon(slot))
    }

    fn renew(&mut self, key: DecodedKey, bytes: &[u8]) {
        if self.map.get(&key).is_some_and(|&slot| self.leaves_soon(slot)) {
            self.append(key, bytes);
        }
    }

    fn insert(&mut self, key: DecodedKey, bytes: &[u8]) {
        if !self.map.contains_key(&key) {
            self.append(key, bytes);
        }
    }
}

static DECODED: OnceLock<[RwLock<DecodedShard>; DECODED_SHARDS]> = OnceLock::new();
static DECODED_LIMIT: AtomicUsize = AtomicUsize::new(usize::MAX);
static DECODED_CHUNKS: AtomicUsize = AtomicUsize::new(0);
static DECODED_CHECK: Mutex<Option<Instant>> = Mutex::new(None);

fn apply_chunk_delta_to(counter: &AtomicUsize, before: usize, after: usize) {
    if after > before {
        counter.fetch_add(after - before, Ordering::Release);
    } else if before > after {
        counter.fetch_sub(before - after, Ordering::Release);
    }
}

fn apply_chunk_and_payload_delta(
    before_chunks: usize,
    after_chunks: usize,
    before_payload: usize,
    after_payload: usize,
    before_alloc: usize,
    after_alloc: usize,
) {
    apply_chunk_delta_to(&DECODED_CHUNKS, before_chunks, after_chunks);
    if after_payload > before_payload {
        pengvin_apu::add_decoded_payload_live((after_payload - before_payload) as u64);
    } else if before_payload > after_payload {
        pengvin_apu::sub_decoded_payload_live((before_payload - after_payload) as u64);
    }
    if after_alloc > before_alloc {
        pengvin_apu::add_decoded_allocated_live((after_alloc - before_alloc) as u64);
    } else if before_alloc > after_alloc {
        pengvin_apu::sub_decoded_allocated_live((before_alloc - after_alloc) as u64);
    }
}

/// True only when `POCKETVIN_UMA_COORDINATOR=1` requests deferral and decoded chunk storage
/// still holds chunks. Uses an exact atomic chunk counter updated under each shard's write lock,
/// avoiding lost-wakeup races between `put_decoded()` and `trim_decoded()`.
pub(super) fn should_trim_decoded_for_coordinator() -> bool {
    pengvin_apu::uma_coordinator_enabled()
        && pengvin_apu::last_memory_decision().is_some_and(|d| d.defer_noncritical_work)
        && DECODED_CHUNKS.load(Ordering::Acquire) != 0
}

fn decoded_shards() -> &'static [RwLock<DecodedShard>; DECODED_SHARDS] {
    DECODED.get_or_init(|| std::array::from_fn(|_| RwLock::new(DecodedShard::default())))
}

fn decoded_limit(free: usize) -> usize {
    if pengvin_apu::uma_coordinator_enabled()
        && pengvin_apu::last_memory_decision().is_some_and(|d| d.defer_noncritical_work)
    {
        return 0;
    }
    let base = if keeps(2) { (free.saturating_sub(reserve_bytes()) / 2).min(DECODED_BASE) } else { 0 };
    let grows = keeps(8) || (keeps(4) && pengvin_gpu::streamed::card_mib() < SMALL_CARD_MIB);
    let short = if grows { pengvin_gpu::streamed::short_of_card() as usize } else { 0 };
    let extra = (free.saturating_sub(pengvin_linux::mem::kept_free()) / 2).min(short);
    (base + extra) / DECODED_SHARDS
}

fn current_decoded_limit() -> usize {
    let cached = DECODED_LIMIT.load(Ordering::Relaxed);
    if let Ok(mut last) = DECODED_CHECK.try_lock() {
        let stale = cached == usize::MAX || last.is_none_or(|t| t.elapsed() >= REFRESH);
        if stale {
            let (sampled, free) = available();
            let limit = decoded_limit(free);
            DECODED_LIMIT.store(limit, Ordering::Relaxed);
            *last = Some(sampled);
            return limit;
        }
    }
    if cached == usize::MAX { 0 } else { cached }
}

pub(super) fn decoded_eligible(len: usize) -> bool {
    (DECODED_MIN..=DECODED_MAX).contains(&len)
}

pub(super) fn decoded_active() -> bool {
    let limit = DECODED_LIMIT.load(Ordering::Relaxed);
    let limit = if limit == usize::MAX {
        current_decoded_limit()
    } else {
        limit
    };
    limit >= DECODED_CHUNK
}

pub(super) fn holds_decoded(key: DecodedKey) -> bool {
    let shard = decoded_shards()[key.shard()].read().unwrap_or_else(|e| e.into_inner());
    shard.map.contains_key(&key)
}

pub(super) fn get_decoded_into(key: DecodedKey, dst: &mut [u8]) -> bool {
    if !decoded_eligible(dst.len()) {
        return false;
    }
    let limit = DECODED_LIMIT.load(Ordering::Relaxed);
    if limit == 0 || limit == usize::MAX {
        return false;
    }
    let shard = &decoded_shards()[key.shard()];
    let leaves_soon = {
        let s = shard.read().unwrap_or_else(|e| e.into_inner());
        match s.read_into(key, dst) {
            Some(leaves_soon) => leaves_soon,
            None => return false,
        }
    };
    told(6, dst.len());
    if leaves_soon && let Ok(mut s) = shard.try_write() {
        s.renew(key, dst);
    }
    true
}

pub(super) fn put_decoded(key: DecodedKey, bytes: &[u8]) {
    if !decoded_eligible(bytes.len()) {
        return;
    }
    let limit = current_decoded_limit();
    if limit == 0 {
        return;
    }
    told(4, bytes.len());
    let shard = &decoded_shards()[key.shard()];
    let dropped = {
        let mut s = shard.write().unwrap_or_else(|e| e.into_inner());
        let before_chunks = s.chunks.len();
        let before_payload = s.payload_bytes;
        let before_alloc = s.allocated_bytes;
        let dropped = if s.limit != limit {
            s.shrink_to(limit)
        } else {
            Vec::new()
        };
        s.insert(key, bytes);
        apply_chunk_and_payload_delta(
            before_chunks,
            s.chunks.len(),
            before_payload,
            s.payload_bytes,
            before_alloc,
            s.allocated_bytes,
        );
        dropped
    };
    drop(dropped);
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct Key {
    format: u8,
    size: usize,
    packed: usize,
    prefix: [u8; 16],
    suffix: [u8; 16],
}

#[derive(Default)]
struct Blocks {
    data: HashMap<Key, (Arc<Vec<u8>>, bool)>,
    order: VecDeque<Key>,
    bytes: usize,
    limit: usize,
    checked: Option<Instant>,
    refreshing: bool,
}

static BLOCKS: OnceLock<Mutex<Blocks>> = OnceLock::new();
static LARGE: OnceLock<Mutex<Blocks>> = OnceLock::new();

fn blocks(cache: &'static OnceLock<Mutex<Blocks>>) -> MutexGuard<'static, Blocks> {
    cache
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

pub(super) fn clear() {
    for cache in [&BLOCKS, &LARGE] {
        let released = std::mem::take(&mut *blocks(cache));
        drop(released);
    }
    if let Some(shards) = DECODED.get() {
        for shard in shards {
            let released = std::mem::take(&mut *shard.write().unwrap_or_else(|e| e.into_inner()));
            apply_chunk_and_payload_delta(
                released.chunks.len(),
                0,
                released.payload_bytes,
                0,
                released.allocated_bytes,
                0,
            );
            drop(released);
        }
    }
    DECODED_LIMIT.store(usize::MAX, Ordering::Relaxed);
}

pub(super) fn trim_decoded(free: usize) {
    let Some(shards) = DECODED.get() else {
        return;
    };
    let limit = decoded_limit(free);
    DECODED_LIMIT.store(limit, Ordering::Relaxed);
    let track = pengvin_apu::diagnostics_enabled() || pengvin_apu::uma_coordinator_enabled();
    let mut reclaimed = 0u64;
    let mut retained = 0u64;
    for shard in shards {
        let mut s = shard.write().unwrap_or_else(|e| e.into_inner());
        let before_chunks = s.chunks.len();
        let before_payload = s.payload_bytes;
        let before_alloc = s.allocated_bytes;
        let before = if track {
            (before_chunks * s.chunk_bytes) as u64
        } else {
            0
        };
        let dropped = s.shrink_to(limit);
        let after_chunks = s.chunks.len();
        apply_chunk_and_payload_delta(
            before_chunks,
            after_chunks,
            before_payload,
            s.payload_bytes,
            before_alloc,
            s.allocated_bytes,
        );
        if track {
            let after = (after_chunks * s.chunk_bytes) as u64;
            reclaimed = reclaimed.saturating_add(before.saturating_sub(after));
            retained = retained.saturating_add(after);
        }
        drop(s);
        drop(dropped);
    }
    if track {
        pengvin_apu::record_decoded_chunk_storage(reclaimed, retained);
    }
}

type Sample = Mutex<Option<(Instant, usize)>>;

fn sampled(sample: &Sample, every: Duration, measure: fn() -> usize) -> (Instant, usize) {
    let cached = *sample.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(reading) = cached
        && reading.0.elapsed() < every
    {
        return reading;
    }
    let bytes = measure();
    let reading = (Instant::now(), bytes);
    *sample.lock().unwrap_or_else(|e| e.into_inner()) = Some(reading);
    reading
}

pub(super) fn available() -> (Instant, usize) {
    static SAMPLE: Sample = Mutex::new(None);
    sampled(&SAMPLE, REFRESH, pengvin_linux::mem::available)
}

/// Whether what was just read from a file may stay in the kernel's file cache. The cache itself counts as room, since
/// the kernel takes it back when it needs to: by unused memory alone, a cache that had filled the RAM once would have
/// every later read dropped, and read from the disk again each time.
pub(super) fn room_for_file_cache() -> bool {
    available().1 > file_cache_floor_bytes()
}

impl Blocks {
    fn make_room(&mut self, bytes: usize) -> Vec<Arc<Vec<u8>>> {
        let mut dropped = Vec::new();
        while self.bytes + bytes > self.limit {
            let Some(key) = self.order.pop_front() else {
                break;
            };
            if let Some((_, used)) = self.data.get_mut(&key)
                && std::mem::take(used)
            {
                self.order.push_back(key);
            } else if let Some((buf, _)) = self.data.remove(&key) {
                self.bytes -= buf.capacity();
                dropped.push(buf);
            }
        }
        dropped
    }
}

fn ready(cache: &'static OnceLock<Mutex<Blocks>>, cap: usize) -> MutexGuard<'static, Blocks> {
    let mut c = blocks(cache);
    let now = Instant::now();
    if c.refreshing
        || c.checked
            .is_some_and(|last| now.duration_since(last) < REFRESH)
    {
        return c;
    }
    c.checked = Some(now);
    c.refreshing = true;
    drop(c);
    let (sampled, free) = available();
    let limit = (free.saturating_sub(reserve_bytes()) / 16).min(cap);
    let mut c = blocks(cache);
    if c.checked == Some(now) {
        c.refreshing = false;
        if limit == 0 {
            let retired = std::mem::take(&mut *c);
            c.checked = Some(sampled);
            drop(c);
            drop(retired);
            return blocks(cache);
        }
        c.checked = Some(sampled);
        c.limit = limit;
        if c.bytes > limit {
            let dropped = c.make_room(0);
            drop(c);
            drop(dropped);
            return blocks(cache);
        }
    }
    c
}

pub(super) fn decode<E>(
    format: u8,
    file: bool,
    src: &[u8],
    dst: &mut [u8],
    decode: impl FnOnce(&mut [u8]) -> Result<(), E>,
) -> Result<(), E> {
    let bytes = src.len() + dst.len();
    if !keeps(1) || src.len() < 256 || !(4096..=8 * MIB).contains(&bytes) {
        return decode(dst);
    }
    let large = format == 7 && file && dst.len() >= MIB;
    let (cache, cap) = if large {
        (&LARGE, 14 * MIB)
    } else {
        (&BLOCKS, 128 * MIB)
    };
    let key = Key {
        format,
        size: dst.len(),
        packed: src.len(),
        prefix: *src.first_chunk().unwrap(),
        suffix: *src.last_chunk().unwrap(),
    };
    let existing = {
        let mut c = ready(cache, cap);
        let max = if large { c.limit } else { c.limit / 8 };
        if bytes > max {
            drop(c);
            return decode(dst);
        }
        if let Some((buf, used)) = c.data.get_mut(&key) {
            *used = true;
            Some(Arc::clone(buf))
        } else {
            None
        }
    };
    if let Some(buf) = existing {
        let (packed, decoded) = buf.split_at(src.len());
        if packed == src {
            dst.copy_from_slice(decoded);
            told(2, dst.len());
            return Ok(());
        }
        return decode(dst);
    }
    decode(dst)?;
    let mut buf = Vec::new();
    if buf.try_reserve_exact(bytes).is_ok() {
        buf.extend_from_slice(src);
        buf.extend_from_slice(dst);
        told(0, bytes);
        let mut c = blocks(cache);
        if buf.capacity() <= c.limit && !c.data.contains_key(&key) {
            let dropped = c.make_room(buf.capacity());
            c.bytes += buf.capacity();
            c.order.push_back(key);
            c.data.insert(key, (Arc::new(buf), false));
            drop(c);
            drop(dropped);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(id: u64) -> DecodedKey {
        DecodedKey::new((1, 2, 4096, 3), id, 16, 0, 16, 0)
    }

    #[test]
    fn chunk_counter_tracks_insert_retire_and_shrink_without_lost_updates() {
        let counter = AtomicUsize::new(0);
        let mut s0 = DecodedShard::new(64);
        let mut s1 = DecodedShard::new(64);

        // Allocate 1 chunk in shard 0.
        let b0 = s0.chunks.len();
        let _ = s0.shrink_to(128);
        s0.insert(key(1), &[1u8; 40]);
        apply_chunk_delta_to(&counter, b0, s0.chunks.len());
        assert_eq!(counter.load(Ordering::Acquire), 1);
        assert_eq!(s0.payload_bytes, 40);

        // Simulate concurrent trim on shard 1 while shard 0 still holds 1 chunk.
        let b1 = s1.chunks.len();
        let _ = s1.shrink_to(0);
        apply_chunk_delta_to(&counter, b1, s1.chunks.len());
        assert_eq!(counter.load(Ordering::Acquire), 1);
        assert_eq!(s1.payload_bytes, 0);

        // Allocate a second chunk in shard 0.
        let b0 = s0.chunks.len();
        s0.insert(key(2), &[2u8; 40]);
        apply_chunk_delta_to(&counter, b0, s0.chunks.len());
        assert_eq!(counter.load(Ordering::Acquire), 2);
        assert_eq!(s0.payload_bytes, 80);

        // Inserting a third retires the oldest chunk and reuses it (delta = 0).
        let b0 = s0.chunks.len();
        s0.insert(key(3), &[3u8; 40]);
        apply_chunk_delta_to(&counter, b0, s0.chunks.len());
        assert_eq!(counter.load(Ordering::Acquire), 2);
        assert_eq!(s0.payload_bytes, 80);

        // Drain shard 0 to 0.
        let b0 = s0.chunks.len();
        let _ = s0.shrink_to(0);
        apply_chunk_delta_to(&counter, b0, s0.chunks.len());
        assert_eq!(counter.load(Ordering::Acquire), 0);
        assert_eq!(s0.payload_bytes, 0);
        assert_eq!(s0.allocated_bytes, 0);
    }

    #[test]
    fn concurrent_insert_and_trim_keep_counters_exact() {
        use std::sync::atomic::AtomicU64;

        let shards: [RwLock<DecodedShard>; DECODED_SHARDS] =
            std::array::from_fn(|_| RwLock::new(DecodedShard::new(64)));
        let chunks = AtomicUsize::new(0);
        let payload = AtomicU64::new(0);
        let allocated = AtomicU64::new(0);

        let update = |before_c: usize, after_c: usize, before_p: usize, after_p: usize, before_a: usize, after_a: usize| {
            apply_chunk_delta_to(&chunks, before_c, after_c);
            if after_p > before_p {
                payload.fetch_add((after_p - before_p) as u64, Ordering::Release);
            } else if before_p > after_p {
                let _ = payload.fetch_update(Ordering::Release, Ordering::Acquire, |cur| {
                    Some(cur.saturating_sub((before_p - after_p) as u64))
                });
            }
            if after_a > before_a {
                allocated.fetch_add((after_a - before_a) as u64, Ordering::Release);
            } else if before_a > after_a {
                let _ = allocated.fetch_update(Ordering::Release, Ordering::Acquire, |cur| {
                    Some(cur.saturating_sub((before_a - after_a) as u64))
                });
            }
        };

        let update_ref = &update;
        std::thread::scope(|scope| {
            for w in 0..4u64 {
                let shards = &shards;
                scope.spawn(move || {
                    for i in 0..400u64 {
                        let k = key(w * 1000 + i);
                        let mut s = shards[k.shard()].write().unwrap_or_else(|e| e.into_inner());
                        let (bc, bp, ba) = (s.chunks.len(), s.payload_bytes, s.allocated_bytes);
                        if s.limit != 128 {
                            let _ = s.shrink_to(128);
                        }
                        s.insert(k, &[w as u8; 40]);
                        update_ref(bc, s.chunks.len(), bp, s.payload_bytes, ba, s.allocated_bytes);
                    }
                });
            }
            for _ in 0..2 {
                let shards = &shards;
                scope.spawn(move || {
                    for round in 0..200usize {
                        let limit = if round % 3 == 0 { 0 } else { 64 };
                        for shard in shards {
                            let mut s = shard.write().unwrap_or_else(|e| e.into_inner());
                            let (bc, bp, ba) = (s.chunks.len(), s.payload_bytes, s.allocated_bytes);
                            let _ = s.shrink_to(limit);
                            update_ref(bc, s.chunks.len(), bp, s.payload_bytes, ba, s.allocated_bytes);
                        }
                    }
                });
            }
        });

        let mut expected_c = 0usize;
        let mut expected_p = 0u64;
        let mut expected_a = 0u64;
        for shard in &shards {
            let s = shard.read().unwrap_or_else(|e| e.into_inner());
            expected_c += s.chunks.len();
            expected_p += s.payload_bytes as u64;
            expected_a += s.allocated_bytes as u64;
            assert!(s.allocated_bytes >= s.payload_bytes);
        }
        assert_eq!(chunks.load(Ordering::Acquire), expected_c);
        assert_eq!(payload.load(Ordering::Acquire), expected_p);
        assert_eq!(allocated.load(Ordering::Acquire), expected_a);

        // Drain all shards and confirm exact zero across all three counters.
        for shard in &shards {
            let mut s = shard.write().unwrap_or_else(|e| e.into_inner());
            let (bc, bp, ba) = (s.chunks.len(), s.payload_bytes, s.allocated_bytes);
            let _ = s.shrink_to(0);
            update(bc, s.chunks.len(), bp, s.payload_bytes, ba, s.allocated_bytes);
        }
        assert_eq!(chunks.load(Ordering::Acquire), 0);
        assert_eq!(payload.load(Ordering::Acquire), 0);
        assert_eq!(allocated.load(Ordering::Acquire), 0);
    }
}
