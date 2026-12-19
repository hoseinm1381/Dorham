# Android 2.7.4 transfer checks

The comparison uses the Android code paths in the 2.6.4 bundle, the Kotlin client and the Go attachment API. The list records implemented paths and available checks. See the candidate's Gradle XML results for executed tests.

| Previous behavior | 2.7.4 path | Verification |
| --- | --- | --- |
| Pause large transfers to protect voice and TTS | `Transfer.checkpoint` consults `Calls.pauseFiles()` between upload chunks and download ranges. Manual pause remains independent. | Voice policy tests. On a device start a large transfer, join a call, enable data saver, verify waiting status and then automatic continuation. |
| Resume interrupted upload after process death | `UploadLedger` stages immutable bytes in app-private no-backup storage, saves reservation and request ID atomically and resumes from the server offset. Transfers → Resume upload. Cancel releases the reservation. | `TransferTest.resumeAfterLostProcessUsesServerOffsetAndOnlyOneReservation` interrupts the sender against the local Go server and rebuilds the client and ledger. |
| Retain uploaded files in a draft when navigating | `bindUploads`, `deliver`, `ackUpload` and Chat draft context. The completion receipt survives until the draft is saved. | Leave a chat during an upload and return. Confirm the file is attached once. |
| Select up to four files | Message options → Attach file → Files or Photos & videos. `EXTRA_ALLOW_MULTIPLE`, URI de-duplication, capacity check and a serial queue. | Device picker returning ClipData and single URI. |
| See original and compressed sizes before sending | `Transfers.review` displays a decoded preview of the actual JPEG and both sizes. Selection is per photo. | Device gallery and shared-image intents. |
| Download, pause, resume, open saved file | `stream` checks Content-Range and ETag, resumes partial data and verifies the digest when supplied. Open via a read-granted content URI in Transfers or message options. | Go range test in `SessionTest`. Verify external provider grants, Downloads and Gallery on a device. |
| Stream and seek videos while downloading | `MovieSource` uses authenticated HTTP ranges and Android MediaPlayer. `MovieBlocks` supports noncontiguous seeks and only caches completed files. Pinch or double tap for zoom. | Two `TransferTest` cases for first frame bytes, seeking, range reuse, cache publication and early close. Physical decoder and playback controls still need a device. |
| Bounded offline media and upgrade | `MediaDisk` reuses the 2.6.4 native directory and digest layout. Pictures, movies and file saves share the cache. IndexedDB imports use `importMedia` and `importUpload`. Storage → Offline media limit or Clear media cache. | `adoptsLegacyAndroidCacheWithoutMixingAccounts` and `legacyUploadRestoresOriginalReservationAfterRestart` exercise formats and isolation. Actual WebView migration needs an installed upgrade. |
| Attachment availability, size and expiry | `Transfers.describe` in message captions. | Check an available and an expired attachment in English and Persian. |
| Personal and shared quota warnings | Attachment picker or Storage → Daily upload usage. Automatic post-upload warning for nearing a cap, small-only mode and hard cap. | `quotaWarnsBeforeSharedAndIndividualCaps` checks thresholds. |
| Hold update while transferring | `hasActive` includes staging, queued and paused work. | Verify an update remains deferred while a transfer is active. |

Resume after process loss is an explicit action. If the server has expired the upload, a fresh reservation requires a further tap. App-private media can be evicted by Android, and limited storage may prevent staging a file. Logout clears account-local uploads and cached media. User-selected external copies remain in place.
