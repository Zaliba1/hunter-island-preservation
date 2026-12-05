# Release procedure

1. Freeze one clean source commit for all three platforms.
2. Prepare pinned dependencies and build in a fresh source/build directory.
3. Run engine and launcher tests, package audits and import checks. Exercise
   changed save paths with copies of existing checkpoints before publishing.
4. Export matching Source and SourceDependencies archives and compute hashes.
5. Record actual runtime hashes, results and limits in VALIDATION.md.
6. Publish the Windows ZIP, Android APK, Apple Silicon macOS ZIP, matching
   sources, checks and SHA256SUMS.txt together as a prerelease.
7. Verify the uploaded commit, files, hashes and intended visibility.

The owner has requested that this repository be public. A source push does not
publish a new binary release. Each packaged release must retain its own source correspondence.

Make matching source assets available to each binary recipient and retain
them for every distributed version. A build-PC test does not establish support
for every device.

Runtime inventories map compiled/font payloads to notices. Package checks scan
actual exports and compressed content for known private markers. Private keys,
game data, user profiles and private QA captures are excluded.
