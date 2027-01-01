# PSO L1 Cache Lifecycle Audit (`+0xb5a5d0` / `+0x2482c70`)

> Read-only source audit performed `2027-01-01` against PocketVIn commit `305fa4e`
> (`crates/pengvin-game/src/title_opt.rs`, ported from `recompdev/tequila` Wave 9I,
> GPL-3.0-or-later). **No runtime modification was made to the cache itself.**
> Because neither the retail title executable nor a Steam Deck / ROG Ally Z1E host is
> available in this environment, every item below strictly separates source-verified facts
> from unprovable runtime invariants.

---

## 1. Hook Surface & Non-Overlap

| Hook / Table | RVA | Size / Bound | Owner / Interaction |
| --- | --- | --- | --- |
| `PSO_LOOKUP_RVA` | `0x00b5_a5d0` | 6-byte prologue `[41 57 41 56 41 55]` | `title_opt::hook_pso_lookup` (`extern "win64"`) |
| `PSO_TEARDOWN_RVA` | `0x0248_2c70` | 6-byte prologue `[41 56 56 57 55 53]` | `title_opt::hook_pso_teardown` (`extern "win64"`); entry-only detour |
| `bvh.teardown_call` | `0x0248_3991` | 5-byte `call` inside `0x0248_2c70` | `hooks/bvh.rs` / `apps/pengvin/src/arena.rs` — **zero byte overlap** with entry prologue |
| `PSO_TABLE_CAP_RVA` | `0x075d_5ad8` | `u32` (4 B) | Verified inside `size` by `pso_tables_fit(size)` |
| `PSO_TABLE_PTR_RVA` | `0x075d_5ae0` | `usize` (8 B) | Verified inside `size` by `pso_tables_fit(size)` |
| `BLEND_TBL_RVA` | `0x075a_7ee0` | `512 × 8` B | Capacity documented from disposal loop `0x2475ac0` (`-0x400 / 2`) |
| `DS_TBL_RVA` | `0x075a_58d0` | `270 × 8` B | Capacity documented from disposal loop `0x2475b00` (`-0x21c / 2`) |
| `RS_TBL_RVA` | `0x075a_5080` | `78 × 8` B | Capacity documented from disposal loop `0x2475b40` (`-0x9c / 2`) |
| `DS_FALLBACK_RVA` | `0x09dd_6f40` | `u16` (2 B) | Used when `desc[0x1f] == 0` (`dsv_format == 0`) |

---

## 2. Source-Verified Protections (Proven in `title_opt.rs` & CI `53162003935`)

1. **Cross-platform ABI:** Both `hook_pso_lookup` and `hook_pso_teardown` use explicit
   `extern "win64"`, matching Windows and Linux (Steam Deck) guest calling conventions.
2. **Pre-install bounds & prologue checks:** `install_pso_cache(base, size)` checks
   `pso_tables_fit(size)` and exact 6-byte prologues at both `0xb5a5d0` and `0x2482c70`
   before writing any detour; teardown is hooked first, so lookup cannot install without it.
3. **State-table slot bounds:** `extract_key()` checks `blend_slot < 512`, `ds_slot < 270`
   (including `ds_fallback` when `dsv_format == 0`), and `rs_slot < 78`, plus null guards on
   `desc`, `prog`, `blend_ptr`, `ds_ptr`, and `rs_ptr`, before dereferencing any state entry.
4. **Custom vertex declaration bypass:** When `desc[+8] != null`, `prog[+8] != null`, and
   `(*prog[+8 + 0x56] & 0x10) == 0`, `extract_key()` returns `None` and delegates directly to
   `orig`.
5. **Sync-compile bypass:** `sync_compile != 0` never reads or populates the L1 cache, and is
   checked *after* `!table_live()` so non-empty → empty transitions still bump `PSO_GEN`.
6. **Re-entrancy safety:** `TL_PSO_CACHE` uses `RefCell::try_borrow_mut()` strictly outside
   `orig`, so nested lookups bypass cleanly rather than panicking or aliasing (covered by
   `nested_lookup_and_concurrent_teardown_never_panic_or_return_stale`).
7. **Generation double-bump & post-call recheck:** `hook_pso_teardown` bumps `PSO_GEN` both
   before and after calling `orig()`, clears `TABLE_WAS_NONEMPTY`, and `pso_lookup_with()`
   checks `PSO_GEN` after cache hits and re-extracts the full `PsoKey` + checks `table_live()`
   before inserting after a miss.
8. **Diagnostic parity mode:** `POCKETVIN_TITLE_OPT_PSO_VERIFY=1` (always `false` even under
   `POCKETVIN_TITLE_OPT=1`) calls `orig()` on every cache hit and logs/counts mismatches.
9. **Safe default:** `POCKETVIN_TITLE_OPT_PSO_CACHE` defaults to `false` (unlike Tequila,
   where it defaults ON).

---

## 3. Unprovable Without the Retail Binary or Runtime Trace (Open Risks)

| Risk Category | Specific Unverified Question | Consequence if Violated |
| --- | --- | --- |
| **Pointer lifetime during `extract_key()`** | Are `prog`, `blend_ptr`, `ds_ptr`, and `rs_ptr` guaranteed to stay mapped/unfreed (and free of concurrent slot deallocation) while a worker thread reads `*(ptr + 8)` without holding the title's lock? | Use-after-free read or torn hash on concurrent disposal |
| **Complete teardown coverage** | Tequila documents `0x248b570` (`0x248b697`) as the sole caller of `0x2482c70`. Without the retail binary, PocketVIn cannot independently verify that *no other* path frees, shrinks, or clears the PSO hash table or invalidates individual PSO handles without calling `0x2482c70` or zeroing `table_cap`/`table_ptr`. | Stale PSO pointer returned on hit |
| **Single-entry eviction / replacement** | If the title ever removes or replaces one PSO entry in place (without resetting the whole table), `PSO_GEN` would not advance. | Stale PSO pointer returned for that key |
| **State-hash collision / reuse** | `PsoKey` assumes `*(u64*)(state + 8)` uniquely identifies the blend/DS/RS state contents and `*(u64*)(prog + 0x68)` uniquely identifies the shader program. If any field outside `desc[0x15..0x20]` (with bit 7 of `desc[0x15]` masked) participates in lookup, a false hit is possible. | Incorrect pipeline state bound |
| **Theoretical `PSO_GEN` wrap** | `PSO_GEN` is masked to 40 bits (`1..=(2^40 - 1)`), skipping `0`. Effectively unreachable in normal sessions, noted for completeness. | Theoretical ABA after ~1 trillion bumps |
| **Real-workload parity gap** | Pure-software tests only cover synthetic mocks; no retail capture has run `POCKETVIN_TITLE_OPT_PSO_VERIFY=1` across scene loads, alt-tab/resizes, vehicle spawns, and teardown cycles. | Hidden mismatch in untested state combinations |
| **Teardown lock / `bvh.teardown_call` ordering** | No byte overlap exists with `0x248_3991`, and `hook_pso_teardown` simply wraps `orig()`, so `arena::free` runs normally. Interaction under real runtime timing has not been tested on Deck/Ally. | Unverified timing interaction |

---

## 4. Verdict & Promotion Gate

- **Keep `POCKETVIN_TITLE_OPT_PSO_CACHE=0` (opt-in)** under default `POCKETVIN_PROFILE=auto`
  and all handheld bundles.
- Before considering promotion on Steam Deck or ROG Ally Z1E:
  1. Run a real retail session (scene transitions, loading screens, teardown cycles, heavy
     world traversal) with `POCKETVIN_TITLE_OPT_PSO_CACHE=1 POCKETVIN_TITLE_OPT_PSO_VERIFY=1`
     and confirm `PSO_PARITY_MISMATCH == 0`.
  2. Independently confirm from the retail binary (if audited on a desktop host with the
     image) that no second table-reset or single-entry eviction path bypasses `0x2482c70` and
     that state-object pointers remain valid for the duration of `0xb5a5d0`.
  3. Only then run an A/B frame-time / CPU-time comparison with `PSO_VERIFY=0` against
     baseline.
