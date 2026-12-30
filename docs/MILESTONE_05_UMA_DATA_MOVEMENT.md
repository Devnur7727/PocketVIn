# Milestone 5 — Smart UMA Data Movement Proofs

> Branch: `handheld/core-engine` @ `19a3b4d`. **No unverified bypasses enabled by default.**

## 1. `reserve_direct()` / `send_direct()` Proof (`vk/feed.rs`, `vk/feed/card.rs`)

### Complete Caller Inventory
- Trait declaration: [feed.rs:321-338](file:///data/user/0/com.agy/files/PocketVIn/crates/pengvin-vk/src/vk/feed.rs#L321-L338)
- Sole production caller of `reserve_direct()`: [feed.rs:3599](file:///data/user/0/com.agy/files/PocketVIn/crates/pengvin-vk/src/vk/feed.rs#L3599)
- Sole production caller of `send_direct()`: `Upload::Ring` arm at [feed.rs:907](file:///data/user/0/com.agy/files/PocketVIn/crates/pengvin-vk/src/vk/feed.rs#L907) (and internally at the end of `VkCopies::send()` at [card.rs:552](file:///data/user/0/com.agy/files/PocketVIn/crates/pengvin-vk/src/vk/feed/card.rs#L552))
- Production impl: [card.rs:483-529](file:///data/user/0/com.agy/files/PocketVIn/crates/pengvin-vk/src/vk/feed/card.rs#L483-L529)
- Test fake: `vk/feed/tests.rs:287-297`

### Eligibility & Rejection Conditions
`VkCopies::reserve_direct(want, min_len)` returns `Ok(Some((at, ptr, avail)))` **iff ALL** hold:
1. `self.host_cached == true` (`staging_type()` selected `HOST_VISIBLE | HOST_COHERENT | HOST_CACHED`)
2. `self.clock != VK_NULL_HANDLE` (timeline semaphore alive)
3. `!self.mapped.is_null()` (ring mapped)
4. `self.ring.room_up_to(want, min_len)` finds a contiguous slice `>= PAGE` after `self.settle(self.reached()?)`

Otherwise:
- `Ok(None)` → falls back to `Upload::Host` (`host.clear()` → `copies.send()` → `room()` → `parallel_copy()` → `send_direct()`).
- `Ok(Some((_, ptr, cap)))` with null `ptr` or `cap < PAGE` → aborts batch with `VK_ERROR_INITIALIZATION_FAILED`.
- `Err(result)` → aborts cleanly; `pages.retry_in_place` + `pages.unsent` preserve unsent work.

### Copy Count Honesty
- **NOT zero-copy:** `parallel.rs` still writes diffs to `WorkerDiffOut::bytes`, copies 64B-aligned chunks into `direct_dst` (the mapped ring), and `card.rs:432` emits `vkCmdCopyBuffer` from `self.staging` → `arena`. It saves **1 CPU bounce** (`host` `Vec` + `parallel_copy`).

### Lifetime & Ordering
- `direct_cursor.fetch_add` hands out strictly disjoint 64B-aligned slices inside `[0, cap)`.
- `self.ring.taken(signal, at, len)` marks the slice busy until `self.clock` reaches `signal`.
- `waits` includes bind semaphores, GPU lane points, and prior feed copy `(self.clock, *value)` (`feed.rs:3615-3634`).

---

## 2. `POCKETVIN_DISABLE_ARENA_COPIES=1` Proof (`um/arena.rs`, `um.rs`)

### Verified Call Chain
- `Part::wanted()` ([arena.rs:77-81](file:///data/user/0/com.agy/files/PocketVIn/crates/pengvin-vk/src/um/arena.rs#L77-L81)) returns `false` when `pengvin_apu::disable_arena_copies()` is `true`.
- `arena::keep()` ([arena.rs:413](file:///data/user/0/com.agy/files/PocketVIn/crates/pengvin-vk/src/um/arena.rs#L413)) checks `PARTS.iter().any(Part::wanted)` → returns `false`, never calls `Twin::make()`, so `AT` remains `0` and `CARD` remains `0`.
- `arena::written()` ([arena.rs:265-272](file:///data/user/0/com.agy/files/PocketVIn/crates/pengvin-vk/src/um/arena.rs#L265-L272)) checks `AT == 0` (double-checked after `fence(SeqCst)`) → **always returns `false`**.
- **All 2 callers of `arena::written()` handle `false` safely:**
  - `um::rescan_cpu_writes()` ([um.rs:2559](file:///data/user/0/com.agy/files/PocketVIn/crates/pengvin-vk/src/um.rs#L2559)) → calls `arena.invalidate_feed()`.
  - `um::writeback()` ([um.rs:2569](file:///data/user/0/com.agy/files/PocketVIn/crates/pengvin-vk/src/um.rs#L2569)) → calls `um.door.announce(at, at + len)`.
- **Caller of `arena::keep()` (`um.rs:5291`):** when `keep()` returns `false` (and not on NVK), `settle_residency()` adds `[14 MiB, +4 MiB]` and `[32 MiB, +4 MiB]` `Keep::Card` marks.
- **No skipped copy path:** when disabled, zero NT streaming stores run and zero `map_gpu_only_keep_cpu` views hide title RAM from the feed.

### Verdict
- **Fallback logic is source-proven safe.**
- **Performance & runtime behavior** (whether removing 100 MiB NT stores helps or hurts LPDDR5 bandwidth/frame time on Steam Deck / Z1E) remain **BLOCKED: requires hardware A/B measurement**. Keep `POCKETVIN_DISABLE_ARENA_COPIES` **always opt-in**.
