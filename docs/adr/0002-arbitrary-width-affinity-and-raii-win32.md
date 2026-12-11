# ADR-0002: Arbitrary-Width `AffinityMask` & Deterministic RAII Win32 Wrappers

- **Status**: Accepted
- **Date**: 2026-12-11

## Context

In `GoInterruptPolicy`:
1. CPU affinity masks were stored as `type Bits uint64`, which silently overflows on workstations and servers with >64 logical processors (e.g., AMD Threadripper / EPYC, dual-socket Xeon).
2. `SetupDiOpenDevRegKey` handles (`dev.reg`) were held open on every enumerated `Device` struct for the entire process lifetime and never explicitly closed.
3. `NtQueryKey(KeyNameInformation)` output was decoded as raw UTF-16 without skipping the 4-byte `KEY_NAME_INFORMATION.NameLength` header field, relying incidentally on substring splitting at `\REGISTRY\MACHINE\`.

## Decision

1. Implement `AffinityMask` in `rip-core/src/mask.rs` backed by `BTreeSet<u16>`, supporting arbitrary processor indices with lossless round-trip encoding to trimmed little-endian `REG_BINARY`, `.reg` `hex:`, big-endian `0x...` display, and range syntax (`"0,2,4-7,64-71"`).
2. Wrap every Win32 resource handle in a zero-cost `Drop` RAII struct inside `crates/rip-core/src/win32/`:
   - `OwnedDevInfoSet(HDEVINFO)` → `SetupDiDestroyDeviceInfoList`
   - `OwnedHkey(HKEY)` → `RegCloseKey`
   - `OwnedLogConf(usize)` → `CM_Free_Log_Conf_Handle`
   - `OwnedResDes(usize)` → `CM_Free_Res_Des_Handle`
3. Resolve registry paths immediately during enumeration (properly parsing `KEY_NAME_INFORMATION.NameLength` and `buf[4..end]`) and close every `HKEY` before returning `Vec<DeviceRecord>`. Re-open `HKEY` with `KEY_QUERY_VALUE | KEY_SET_VALUE` only on demand during `apply_patch`.

## Consequences

- **Positive**: Zero leaked kernel/registry handles; safe operation on >64-thread CPUs; clean value-type `DeviceRecord` structs that are `Clone + Send + Sync + Serialize + Deserialize`.
- **Tradeoffs**: `apply_patch` performs a fresh SetupAPI lookup by `instance_id` (~1–3 ms), which is negligible for interactive or scripted policy updates and avoids stale handle hazards if hardware changes mid-session.
