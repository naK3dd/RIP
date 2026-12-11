# Windows Kernel & Win32 Internals Reference

This document details every Windows subsystem API consumed by `rip-core/src/win32/`, why each mechanism was chosen, its memory-safety guarantees, and edge cases encountered on modern Windows 10/11 hardware.

---

## 1. Device Enumeration & Filtering (`setupapi.rs` + `cfgmgr32.rs`)

### 1.1 PnP Device Discovery
`enumerate_irq_devices()` opens a device information set via:
```text
SetupDiGetClassDevsW(None, None, None, DIGCF_ALLCLASSES | DIGCF_PRESENT)
```
and iterates every present devnode with `SetupDiEnumDeviceInfo`.
- **Disabled devices** are excluded by checking `SPDRP_CONFIGFLAGS & CONFIG_FLAG_DISABLED (0x1)`.
- **RAII lifetime**: `OwnedDevInfoSet(HDEVINFO)` calls `SetupDiDestroyDeviceInfoList` unconditionally in `Drop`.

### 1.2 IRQ Resource Detection via CfgMgr32
To identify which devnodes actually consume interrupt resources—and extract their assigned IRQ/MSI vector numbers—`query_devnode_irqs(dev_inst)` probes logical configurations in priority order:
1. `ALLOC_LOG_CONF` (`0x2`) — Currently allocated hardware resources
2. `FILTERED_LOG_CONF` (`0x1`) — Arbiter-filtered resources
3. `BASIC_LOG_CONF` (`0x0`) — Basic device requirements

For each configuration, `CM_Get_Next_Res_Des(..., ResType_IRQ, ...)` iterates IRQ resource descriptors. Each descriptor payload is read via `CM_Get_Res_Des_Data_Size` + `CM_Get_Res_Des_Data` and decoded as `IRQ_DES_64` (`#[repr(C, packed(1))]`) via `ptr::read_unaligned`:
- **Signed MSI Vector Convention**: Windows encodes MSI/MSI-X vectors as negative 32-bit integers stored in `u32` (`IRQD_Alloc_Num > 0x8000_0000`). RIP converts these using `-(0x1_0000_0000i64 - alloc_num as i64)`, matching Device Manager's *Resources* tab (e.g., `-524280`).
- **RAII**: Both `LOG_CONF` (`OwnedLogConf`) and `RES_DES` (`OwnedResDes`) release handles deterministically via `CM_Free_Log_Conf_Handle` and `CM_Free_Res_Des_Handle`.

### 1.3 Un-Elevated Graceful Degradation (`CR_ACCESS_DENIED`)
On Windows 10/11, `CM_Get_First_Log_Conf` returns `CR_ACCESS_DENIED` (`51`) when invoked from a non-elevated or sandboxed token. Rather than failing with an empty table (as legacy tools do), `rip-core` distinguishes `IrqQueryResult::AccessDenied` from `IrqQueryResult::None`:
- When `AccessDenied` occurs, `setupapi.rs` falls back to checking `DEVPKEY_PciDevice_InterruptSupport` (`{3AB22E31-8264-4B4E-9AF5-A8D2D8E33E62}`, PID `14`).
- Any PCI device reporting non-zero interrupt capabilities (`LineBased | MSI | MSI-X`) is surfaced in full read-only mode alongside its current Registry settings (`KEY_QUERY_VALUE`), while the GUI displays a banner offering one-click **Relaunch as Admin** (`ShellExecuteW("runas")`).

### 1.4 PCI Interrupt Properties (`pciprop.h`)
Two undocumented-in-Win32-metadata WDK PCI device properties are queried via `SetupDiGetDevicePropertyW`:

| Property | GUID | PID | Type | Semantics |
| :--- | :--- | :---: | :--- | :--- |
| `DEVPKEY_PciDevice_InterruptSupport` | `{3AB22E31-8264-4B4E-9AF5-A8D2D8E33E62}` | `14` | `u16` bitmask | `0x1` = LineBased, `0x2` = MSI, `0x4` = MSI-X |
| `DEVPKEY_PciDevice_InterruptMessageMaximum` | `{3AB22E31-8264-4B4E-9AF5-A8D2D8E33E62}` | `15` | `u32` | Hardware-reported max MSI/MSI-X vectors (protocol ceiling: `16` for MSI, `2048` for MSI-X) |

---

## 2. CPU Topology Reconstruction (`cpuid_topo.rs` + `topology.rs`)

### 2.1 `GetSystemCpuSetInformation`
RIP calls `GetSystemCpuSetInformation` twice (size probe → buffer fill) and walks the variable-length `SYSTEM_CPU_SET_INFORMATION` records using `info.Size` stride increments. Each record provides:
- `Group` (`u16`) & `LogicalProcessorIndex` (`u8`) → flattened into global index `(Group * 64) + LogicalProcessorIndex`
- `CoreIndex` (`u8`) → groups sibling SMT / Hyper-Threading threads onto the same `PhysicalCore`
- `LastLevelCacheIndex` (`u8`) → identifies AMD CCD / Intel LLC domains
- `NumaNodeIndex` (`u8`) → identifies NUMA topology
- `EfficiencyClass` (`u8`) → distinguishes heterogeneous tiers (e.g., Intel P-Cores `1` vs E-Cores `0`)
- `AllFlags & 0x1` → core parking state

### 2.2 CPUID Vendor & Brand Enrichment
Using `raw-cpuid`, RIP inspects CPUID leaf `0x0` (`GenuineIntel` vs `AuthenticAMD`) and extended brand leaves `0x80000002..=0x80000004`:
- **Intel Hybrid**: Highest `EfficiencyClass` is labeled `P-Cores` (displayed first), class `0` is labeled `E-Cores`; cache domains use `LLC N`.
- **AMD Multi-CCD**: Cache domains use `CCD N` (e.g., `CCD 0`, `CCD 1` on Ryzen 9 9950X3D / 5900X).
- **Dynamic Presets**: Preset buttons (`HT/SMT Off`, `P-Cores Only`, `E-Cores Only`, `CCD 0..N`) are conditionally synthesized from live topology flags (`has_smt`, `has_hybrid_cores`, `has_multiple_llc`).

---

## 3. Windows Registry Schema & `NtQueryKey` (`registry.rs`)

All settings live beneath each device's hardware parameter key (`SetupDiOpenDevRegKey(..., DIREG_DEV, ...)`), typically:
```text
HKLM\SYSTEM\CurrentControlSet\Enum\<InstanceID>\Device Parameters\Interrupt Management\
```

### 3.1 `Affinity Policy` Subkey
| Value Name | Registry Type | Semantics |
| :--- | :--- | :--- |
| `DevicePolicy` | `REG_DWORD` | `0`=MachineDefault, `1`=AllClose, `2`=OneClose, `3`=AllInMachine, `4`=SpecifiedProcessors, `5`=SpreadAcrossAll |
| `DevicePriority` | `REG_DWORD` | `1`=Low, `2`=Normal, `3`=High (deleted when `0`=Undefined) |
| `AssignmentSetOverride` | `REG_BINARY` | Trimmed little-endian CPU bitmask (only written when `DevicePolicy == 4`; deleted otherwise) |

When both `DevicePolicy == 0` and `DevicePriority == 0`, the entire `Affinity Policy` subkey is deleted to restore clean OS defaults.

### 3.2 `MessageSignaledInterruptProperties` Subkey
| Value Name | Registry Type | Semantics |
| :--- | :--- | :--- |
| `MSISupported` | `REG_DWORD` | `1` to enable MSI/MSI-X; disabling deletes the subkey |
| `MessageNumberLimit` | `REG_DWORD` | Explicit vector cap (`1..=max`); setting `0` deletes the value (driver default) |

### 3.3 Canonical Key Path Resolution via `ntdll.dll!NtQueryKey`
SetupAPI returns an opaque `HKEY` without exposing its path string. RIP dynamically resolves `NtQueryKey` from `ntdll.dll` and queries `KeyNameInformation` (`3`):
- Properly skips the leading 4-byte `KEY_NAME_INFORMATION.NameLength` byte count (fixing a latent buffer-prefix quirk in `GoInterruptPolicy`), decodes UTF-16LE via `as_chunks::<2>()`, strips `\REGISTRY\MACHINE\`, normalizes `ControlSet00X` → `CurrentControlSet`, and prepends `HKEY_LOCAL_MACHINE\`.
- Used both for `.reg` backup export and for pre-populating `HKCU\Software\Microsoft\Windows\CurrentVersion\Applets\Regedit\LastKey` before spawning `regedit -m`.

---

## 4. Live Device Restart & GPU TDR Hazards (`setupapi.rs`)

Restarting a device applies registry changes without a full reboot via:
1. `SetupDiSetClassInstallParamsW` with `SP_PROPCHANGE_PARAMS { InstallFunction: DIF_PROPERTYCHANGE, StateChange: DICS_PROPCHANGE, Scope: DICS_FLAG_GLOBAL }`
2. `SetupDiCallClassInstaller(DIF_PROPERTYCHANGE, ...)` (invoked once cleanly, fixing `GoInterruptPolicy`'s duplicate back-to-back call)
3. `SetupDiGetDeviceInstallParamsW` inspecting `Flags & DI_NEEDREBOOT` to report `RestartOutcome::Restarted` vs `RestartOutcome::RebootRequired`.

### Why Display Adapters Are Explicitly Guarded
Because `rip-gui` renders via **Direct3D 11 / DXGI**, triggering `DIF_PROPERTYCHANGE` on the active `Display` adapter forces a Windows display driver stop/start (analogous to a TDR / `DXGI_ERROR_DEVICE_REMOVED` event). RIP detects `device_class.eq_ignore_ascii_case("display")` and:
- Displays a persistent advisory banner inside the Inspector when a Display adapter is selected.
- Escalates the Restart confirmation `AlertDialog` to a `Danger` variant explaining the screen-blank / D3D11 reset risk and defaulting the user's attention toward **Defer to Reboot**.
