# Milestones 10 & 11 — Texture/Image Paths & Synchronization/Queue Map

> Source-verified against `handheld/core-engine` @ `19a3b4d`.

---

## Milestone 10 — Texture, Image, and Layout Data Paths

### Verified Path Inventory
- **Retiling & compaction (`crates/pengvin-gpu/src/d3d12x/sync.rs:2161-2305`):**
  - `URGENT_QUEUE.collect(batch, textures::take_pending, take_images)` gathers pending texture uploads.
  - `textures::sort_retile_jobs(&mut work.retiles)` orders work before recording.
  - `textures::time_retiles(cmd, &retiles)` and `textures::record_compactions(cmd, &mut compacts)` record GPU-side work; `RetileHold` pins resources until GPU completion.
  - Late retiles arriving before submission are sorted and recorded in the same batch (`sync.rs:2302`).
- **Sweeping & unmapped eviction (`backend.rs:2937`):** `textures::sweep_unmapped(step.budget, step.idle_frames)` reclaims unmapped image memory under budget pressure.
- **Unmirrored slot & zero-view fallback (`descriptors/`):**
  - `descriptors/slot.rs:103` routes reads through `textures::read_through_unmirrored_slot(address)`.
  - `descriptors/handle_views/native.rs:453` serves `textures::zero_view(...)` when a descriptor has no valid backing image.
- **Image readback (`d3d12x/readback.rs:1-70`):** copies `ConsoleLinearLayout` rows out of images with `VK_IMAGE_USAGE_TRANSFER_SRC_BIT` + `VK_ACCESS_2_HOST_READ_BIT` / `VK_PIPELINE_STAGE_2_HOST_BIT`.
- **Visual-quality invariant:** zero resolution, filtering, compression, or mip downgrades. All texture upload byte savings must preserve exact format semantics.

**Hardware-gated:** image comparison regression captures, upload-batch timing, and Steam Deck / Ally format-conversion overhead.

---

## Milestone 11 — Synchronization & Queue Efficiency Map

| Primitive | Location | Producer → Consumer | Ordering / Visibility Guarantee | Safe to Remove? |
| --- | --- | --- | --- | --- |
| **Feed timeline semaphore (`self.clock`)** | `vk/feed/card.rs:235, 513` | `VkCopies` copy queue → arena readers & ring slot reuse | Prevents overwriting in-flight staging slices and orders uploads after `bind`/lane waits | **No** |
| **Lane wait semaphores (`waits`)** | `vk/feed.rs:3615-3634` | GPU lanes + prior feed copy → next `upload.send()` | Preserves order of memory updates relative to active GPU work | **No** |
| **`DirtyStages` barrier pruning** | `d3d12x/barriers.rs:264-481` | `list/plan.rs`, `commands.rs` → Vulkan command buffer | Already prunes redundant stage/image barriers (`prune`, `prune_image`, `prune_and_update`, `enhanced_dependency`) | **Measure before changing** |
| **Frame compiler (`d3d12x/frame/`)** | `d3d12x/frame/mod.rs:20-28` | `plan.rs` → fused/scheduled lists | `FRAME_COMPILER` defaults to `Never` and `frame::on()` requires `pengvin_core::gpu::nvidia::plan().is_some()` (**inactive on AMD**) | N/A on AMD today |
| **`pengvin-send` thread (`INBOX` / `CALLS` / `DONE` / `MOVED_ON`)** | `d3d12x/queue/sender.rs:22-234` | Title threads → dedicated send thread → Vulkan queue submit | `PARKED` written only by send thread (comment lines 56-58); `futex::wait`/`wake` with `_rdtsc()` spin loops (`linger_ticks()`) | **No** (spin duration is tunable opt-in via `POCKETVIN_SENDER_TUNING`) |
| **`PRESENT_BESIDE`** | `d3d12x/queue/sender.rs:12, 105-124` | Present overlap → next frame prep | Default `NvidiaAndNvk`; on AMD falls through to `hand_and_wait()` unless `POCKETVIN_PRESENT_BESIDE=1` | **Hardware A/B only** |
| **`StripeLock` + `fence(SeqCst)` / `_mm_sfence()`** | `um/arena.rs:34, 212-286` | CPU parameter writes → NT stores to `CARD` twin | Serializes 16 KiB stripes and orders NT writes before `AT`/`CARD` publication | **No** |
| **Shard `RwLock` + `DECODED_CHUNKS`** | `dstorage/blocks.rs` | `dstorage` workers → `DECODED` cache | Protects chunk map/data; `DECODED_CHUNKS` delta applied under shard write lock (M2 C1 fix) | **No** |
| **`guarded_delivery` `catch_unwind`** | `dstorage.rs:1005-1010` | Worker panic → `Lanes::finish(E_FAIL)` | Prevents hanging title queue wait (`wait_for_lane`) on worker panic | **No** |
| **`Readback` `Lands` trait** | `d3d12x/readback.rs:46-70` | GPU copy → CPU VA | Orders overlapping readbacks to the same target address | **No** |

**Hardware-gated:** GPU/CPU wait duration, `sender.rs` spin/linger overhead on shared TDP, `PRESENT_BESIDE=1` behavior on RADV (Linux & Windows), and barrier timing.
