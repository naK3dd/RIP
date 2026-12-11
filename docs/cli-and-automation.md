# CLI Reference & Enterprise Automation

`rip-cli.exe` provides a zero-GUI, scriptable interface over `rip-core` for workstation provisioning, benchmark harnesses, group policy startup scripts, and automated auditing.

## 1. Global Flags

| Flag | Description |
| :--- | :--- |
| `--simulate` | Run against an in-memory sandbox (`SimulatedBackend::ryzen_9950x3d()`) instead of the live Windows Registry |
| `--json` | Emit structured JSON output for `list` and `topology` |

## 2. Subcommands

### `list`
Enumerate all active IRQ-bearing hardware devices.
```powershell
rip-cli list
rip-cli list --filter "NVIDIA"
rip-cli list --json | ConvertFrom-Json
```

### `topology`
Display host CPU topology (`NUMA → CCD/LLC → Efficiency Class → Core → Thread`).
```powershell
rip-cli topology
rip-cli topology --json
```

### `set`
Modify MSI mode, message limits, interrupt policy, priority, and CPU affinity for a single device matched by either `DevObjName` or PnP `InstanceId`.
```powershell
rip-cli set `
  --device "\Device\NTPNP_PCI0027" `
  --msi on `
  --msi-limit 16 `
  --policy 4 `
  --priority 3 `
  --cpu 2,4-7 `
  --restart-on-change
```

**Policy Enum Values (`--policy`)**:
- `0` — `IrqPolicyMachineDefault`
- `1` — `IrqPolicyAllCloseProcessors`
- `2` — `IrqPolicyOneCloseProcessor`
- `3` — `IrqPolicyAllProcessorsInMachine`
- `4` — `IrqPolicySpecifiedProcessors` (requires `--cpu`)
- `5` — `IrqPolicySpreadMessagesAcrossAllProcessors`

**Priority Enum Values (`--priority`)**:
- `0` — `Undefined`, `1` — `Low`, `2` — `Normal`, `3` — `High`

**CPU Spec Syntax (`--cpu`)**:
Supports individual logical processor indices and inclusive ranges beyond 64 threads: e.g., `0,2,4-7,64-71`.

### `export-reg`
Export Windows Registry Editor Version 5.00 `.reg` scripts (CRLF line endings, explicit `-` value deletions for clean rollback).
```powershell
# Export all IRQ devices
rip-cli export-reg -o all-devices-backup.reg

# Export a single device
rip-cli export-reg --device "PCI\VEN_10DE&DEV_2684..." -o gpu-backup.reg
```

### `profile export` & `profile apply`
Snapshot and reapply portable JSON profiles across reboots or Windows driver reinstalls (note: GPU driver updates frequently reset `Device Parameters\Interrupt Management` keys!).

```powershell
# Capture golden baseline
rip-cli profile export -o golden-workstation.json --name "Audio Workstation Baseline"

# Reapply after driver update (skips live-restarting Display adapters by default for safety)
rip-cli profile apply -i golden-workstation.json --restart-changed

# Explicitly include Display adapters in live restart
rip-cli profile apply -i golden-workstation.json --restart-changed --include-display
```

## 3. JSON Profile Schema (`schema_version: 1`)

```json
{
  "schema_version": 1,
  "name": "Audio Workstation Baseline",
  "description": "Exported by rip-cli (Windows Live)",
  "entries": [
    {
      "instance_id": "PCI\\VEN_1022&DEV_149C...",
      "dev_obj_name": "\\Device\\NTPNP_PCI0032",
      "device_description": "AMD USB 3.10 eXtensible Host Controller",
      "msi_enabled": true,
      "message_number_limit": 8,
      "device_policy": "SpecifiedProcessors",
      "device_priority": "High",
      "assignment_set_override": {
        "cpus": [6]
      }
    }
  ]
}
```

## 4. Recommended Enterprise Rollout Pattern
1. **Always snapshot first**: Run `rip-cli export-reg -o pre-change-backup.reg` before deploying changes.
2. **Test in Sandbox**: Validate CLI pipelines in CI with `--simulate` before running elevated on endpoints.
3. **Avoid Live GPU Restarts in Interactive Sessions**: Omit `--include-display` during live sessions and schedule a maintenance reboot for Display adapter policy changes.
