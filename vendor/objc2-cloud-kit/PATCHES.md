# Changes against objc2-cloud-kit 0.3.2

This directory is a copy of `objc2-cloud-kit` 0.3.2 as published on crates.io (git `7b1abfd7`, see `.cargo_vcs_info.json`; `.crate` SHA-256 `73ad74d880bb43877038da939b7427bba67e9dd42004a18b809ba7d87cee241c`), included through `[patch.crates-io]` in the root `Cargo.toml` and in Tapa's (E444). Upstream marks every CloudKit method `unsafe` because nobody has reviewed the framework yet; this copy drops `unsafe` from the methods Dango calls that meet objc2's criteria in `docs/frameworks_soundness.md` of the objc2 repository. Each change carries a `Dango:` comment. To move to a newer upstream version, copy its crate source and remove `unsafe` again from the methods below, unless upstream has marked them safe itself.

## Safe methods (`src/generated/`)

Invalid arguments make CloudKit throw an Objective-C exception, which objc2 turns into a panic, not undefined behaviour; checked against the macOS 27.3 SDK with invalid names, types, keys, predicates and URLs.

- `CKRecordID`: `initWithRecordName:`, `recordName`.
- `CKRecord`: `initWithRecordType:recordID:`, `modificationDate`, `encryptedValues`, `objectForKey:`, `setObject:forKey:`, `allKeys`; the last three also on the protocol `CKRecordKeyValueSetting`.
- `CKAsset`: `initWithFileURL:`, `fileURL`.
- `CKQuery`: `initWithRecordType:predicate:`.
- `CKContainer`: `containerWithIdentifier:` (without the entitlement the process ends on purpose, which is no memory error), `privateCloudDatabase`.
- `CKDatabase`: `addOperation:`, like Foundation's `NSOperationQueue addOperation:`, which objc2 marks safe.
- `CKOperationConfiguration`: `new`, `qualityOfService`, `setQualityOfService:` (atomic properties).
- `CKFetchRecordsOperation`: `initWithRecordIDs:` (copies the array).
- `CKQueryOperation`: `initWithQuery:`, `initWithCursor:`.
- `CKQuerySubscription`: `initWithRecordType:predicate:subscriptionID:options:`, `querySubscriptionOptions`.
- `CKSubscription`: `notificationInfo`, `setNotificationInfo:`, `subscriptionID` (atomic copy properties).
- `CKNotificationInfo`: `new` and the getters and setters of `shouldSendContentAvailable`, `titleLocalizationKey`, `titleLocalizationArgs`, `alertLocalizationKey`, `alertLocalizationArgs`, `soundName`, `category`, `desiredKeys` (atomic copy properties).
- `CKQueryNotification`: `recordFields`, `recordID` (read-only on a thread-safe class).

## Kept unsafe on purpose

- Methods with completion handlers (`accountStatusWithCompletionHandler:`, `fetchUserRecordIDWithCompletionHandler:`, `saveSubscription:completionHandler:`, `deleteSubscriptionWithID:completionHandler:`) and the operations' block setters: the block types carry no `Send` bound and raw pointers, while CloudKit calls them on its own queue.
- The operations' `setDesiredKeys:`, `setSavePolicy:`, `setConfiguration:`: non-atomic properties.
- `CKModifyRecordsOperation initWithRecordsToSave:recordIDsToDelete:`: keeps the caller's records without copying them and reads them on a background thread.
- `CKNotification notificationFromRemoteNotificationDictionary:`: takes a dictionary of untyped objects.
