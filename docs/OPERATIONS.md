# Operations and recovery

This guide assumes the Go service, application directory, and persistent storage from [self-hosting](SELF-HOSTING.md). Use one running instance per data directory.

## Backups

For a coordinated SQLite backup, schedule a short outage so the database, avatars, and uploads describe the same point in time. Keep a second copy off the application host. Backups and environment files contain private data and possibly active sessions or service credentials.

On a systemd deployment using the example paths, run the following. Choose a new backup directory for each run. Include any separately configured upload directory.

```sh
backup_dir="/var/backups/dorham/$(date -u +%Y%m%dT%H%M%SZ)"
sudo install -d -o dorham -g dorham -m 0700 "$backup_dir"
sudo systemctl stop dorham
sudo -u dorham env DATA_DIR=/var/lib/dorham \
  /opt/dorham/apps/api-go/dist/dorham backup "$backup_dir/dorham.sqlite"
sudo cp -a /var/lib/dorham "$backup_dir/data"
sudo install -m 0600 /etc/dorham/dorham.env "$backup_dir/dorham.env"
sudo systemctl start dorham
curl --fail http://127.0.0.1:3001/ready
```

The `backup` subcommand refuses a live instance lock and writes a new SQLite snapshot. Check each backup command's result before relying on its output. Restart the service promptly if a backup step fails and resolve the backup failure separately. For PostgreSQL use `pg_dump` with private credentials, and capture the application files and uploads during the same maintenance window.

## Restore to a test instance

1. Stop the destination service. Use an empty, isolated data directory with its own address and settings. Preserve a copy of the destination's prior state if it contains data.
2. Copy the saved data tree and matching uploads. Use the verified SQLite snapshot as `dorham.sqlite` in the restored data tree, with no companion WAL or SHM files from a different snapshot. For PostgreSQL, restore the dump to an isolated database and point `DATABASE_URL` there.
3. Give the service user permission to read and write the restored files. Start a compatible app version and check readiness, sign-in, historical messages, avatars, attachments, and an invitation.
4. Retain the original backup. If credentials or session data might have been exposed, rotate credentials and revoke affected sessions before reopening a restored public instance.

## Upgrade or roll back

1. Build the target Go binary and web assets from the same commit, in a separate directory. Keep the current binary, frontend, and configuration as a rollback set.
2. Schedule a maintenance window, stop the service, and take a verified backup. Keep the installation's data path and upload settings when switching releases.
3. Install both outputs, check file permissions, and start Dorham. Verify `/ready`, then test existing accounts, history, file access, and voice or screen sharing.
4. For rollback, stop the service and preserve the post-upgrade data before changing binaries or databases. Use the old app files only with a compatible schema, or restore the matching pre-upgrade backup. A database restore may discard writes made since the snapshot.

## Storage and monitoring

Review the runtime limits in [the example environment](../.env.example). Defaults include 250 total identities, 50 online connections, 16 participants per voice room, and retention limits of 90 days and 50,000 messages. Operator settings may override these values. Monitor the actual disk and memory independently of the configured app quotas. Keep reserve space for uploads, SQLite journals, and backups. [Attachment limits](ATTACHMENTS.md)

For a systemd instance, `journalctl -u dorham` shows app logs. Instance administration provides operational metrics. Use external readiness checks and a two-device test for media. Logs, credentials, and backups belong outside the public web root.

## Native builds and signing

The Windows Tauri source lives in `apps/desktop-tauri`. The older Electron packaging command, `npm run package:windows`, builds the compatibility client. Native updater packages need their own publication process and identity.

For Android, install JDK 21 and Android SDK 36, set `JAVA_HOME` and `ANDROID_HOME`, and run `npm run android:build`. The minimum supported Android API level is 29. Debug builds are for testing. Keep release keystores and passwords private and back them up independently. [Third-party notices](README.md#third-party-notices)
