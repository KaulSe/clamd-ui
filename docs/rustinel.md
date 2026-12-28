# Rustinel integration checks

The current integration targets the [managed layout](https://github.com/Karib0u/rustinel/blob/7d7978f3c69402a67d397b3c396325085268b833/src/service.rs) and [alert fields](https://github.com/Karib0u/rustinel/blob/7d7978f3c69402a67d397b3c396325085268b833/src/models/ecs/alert.rs) from upstream source. Treat administrator controls as experimental until tested with the intended Rustinel release. The app does not bundle Rustinel.

| Location | macOS | Linux |
| --- | --- | --- |
| Agent | `/Library/Rustinel/Rustinel.app/Contents/MacOS/rustinel` | `/opt/rustinel/rustinel` |
| Service | `/Library/LaunchDaemons/com.rustinel.agent.plist` | `/etc/systemd/system/rustinel.service` |
| Configuration | `/Library/Application Support/Rustinel/config.toml` | `/etc/rustinel/config.toml` |
| Logs | `/Library/Logs/Rustinel` | `/var/log/rustinel` |

The GUI tracks the service and log access separately. It reads a maximum of 512 KiB per alert file and refreshes **Protection → Endpoint monitoring** approximately every four seconds. The summary refreshes every 15 seconds. The feed is a recent sample, not a complete audit trail. The service owns alert retention and processing. The app never sends alerts to ClamAV quarantine.

## macOS bundle ownership

Rustinel 1.13.1 managed setup can leave files inside the signed app owned by the account that downloaded it. Harbor requires a root-owned executable for service control. With the current helper installed, open **Protection → Endpoint monitoring → Repair ownership…** and approve the repair. The helper verifies the vendor signature, builds a temporary package from the installed bundle and lets macOS Installer apply system ownership. It checks the signature and ownership again afterward.

The repair targets `/Library/Rustinel/Rustinel.app`. Review Full Disk Access for that app in System Settings before starting the service. For a signature or layout error, use Rustinel’s official setup and refresh its status.

## Recovery and revocation

Before enabling integration access on a managed machine, retain a private backup of the configuration, log ownership and permissions. Custom groups or paths require administrator review. The helper rejects an existing integration when setting up access. If authorization is cancelled before launch, nothing changes.

If setup fails after making changes, the helper attempts to restore the previous settings and running state. If interrupted or recovery is incomplete, check the service with `rustinel service status`. Have an administrator compare the configuration and permissions with the backup, including files created during the restart. Restore matching ownership and configuration together before restarting. Check `rustinel doctor` and refresh the GUI. A pending group change can require a fresh login.

To revoke access, an administrator should remove the account from the dedicated `clamduilogs<uid>` group and end sessions with the old membership. To undo the integration completely, stop the service during maintenance, remove only the helper-created integration setting, restore the original configuration and log ownership and permissions, including rotated logs, and remove the unused group. Start the service again if it was previously running. Verify that the former reader can no longer read the logs. Removing the helper alone leaves permissions and response settings intact.

## Release verification

Run formatting, workspace Clippy, locked tests and `scripts/package.sh`. Record the Rustinel version, OS version and results for each packaged build. Use disposable systems for changes to service state and response.

1. With Rustinel absent, check that Home leads with scans and schedules and that **Protection → Endpoint monitoring** offers setup. Exercise ClamAV scans, schedules, history, quarantine and tray. Confirm the Linux ClamOnAcc controls still work. Check compact and full windows in light and dark mode.
2. With a managed installation, compare status with the CLI. Change the service externally. Verify Home and Protection refresh and cancellation leaves settings unchanged. Test a missing authorization agent, untrusted paths and unavailable telemetry. On macOS test with and without Rustinel Full Disk Access.
3. Check access before and after **Enable Alert Access**, including a new login and rotation. Confirm the account cannot change rules, configuration or logs. Test a stopped service, a conflicting integration group and a failed restart. Verify recovery.
4. Use synthetic records to check severity, rule, time and activity. Confirm partial, malformed and truncated logs never produce a false clean result. Test an existing response policy and concurrent edits. Confirm that thresholds and exclusions survive and dry run is restored when termination is disabled. Verify any actual termination only with a disposable test process in an isolated system.

### Current evidence

The macOS build was checked with Rustinel absent and with a live Rustinel 1.13.1 service. After repairing ownership of the vendor-signed managed bundle, the helper started the service and granted alert access. The GUI displayed a real lifecycle alert. The local account could read the alert file but could not write it or read the managed configuration.

The helper confirmed restart, stop and start against the real launchd service. With response off, a temporary Sigma rule detected a disposable process and the process exited normally. With response enabled, the same rule detected the probe and Rustinel logged that it terminated the process. The probe exited with status 137. The test restored the pre-test configuration, removed the temporary rule directory and restarted the service. Rustinel loaded the original five Sigma rules. The read-only alert grant remained in place.

Linux adapter and helper tests used a disposable container with a simulated managed service, including denied stale writes, restart failure, rollback and read-only log access. A live Linux agent and desktop authorization prompt still need a separate check.
