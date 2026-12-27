# Hosted OpenLark Web

OpenLark Web starts with a ZSeven application SSO session. Signed-out visitors go to the regional ZSeven login before the editor or its fonts are downloaded. The hosted client binds the server address to the page origin. An unreachable cloud service does not open a local demo.

## Build and check

Install the Rust wasm32-unknown-unknown target, the wasm-bindgen CLI matching Cargo.lock, Python FontTools, Bun, Node.js and Binaryen (tested with version 129). The content-addressed Web bundle has a standalone HTML/JS home. The server returns only directory metadata on the authenticated `GET /api/cloud/snapshot?view=home` request. Selecting a file or an editing tool starts the core and the corresponding view module. The initial font subset contains characters used in the UI. The full font loads after the first frame.

```sh
scripts/build-web.sh
cargo build --locked --release -p openlark-server --features web-store --bin openlark-web-store
cargo test --locked --release -p openlark-server --features web-store --bin openlark-web-store
```

The optional binary has five modes. Pass the private configuration file as the second argument after the mode. Keep its contents out of the repository, command line, client and logs.

- `init` creates the workspace, file and feedback tables in the selected MySQL schema. See `crates/openlark-server/src/bin/openlark-web-store/schema.sql`.
- `feedback` prints the latest 30 private feedback reports as JSON lines to an authorized operator’s terminal. An optional last argument sets the limit (1–500).
- `store` serves encrypted workspace snapshots and private OSS files on loopback.
- `sso` runs the regional login and session service on loopback.
- `device` verifies desktop bearer sessions with the configured ZSeven issuer. Its separate configuration contains only `listen` (loopback), `issuer` (the regional HTTPS SSO origin) and `ticket_key` (the same internal signing key as the regional session service).

SSO configuration uses `listen`, `origin`, `issuer`, `client_id`, `client_secret` and `ticket_key`. Give each regional application an independent secret, with the exact callback at its own `/api/cloud/callback`. The two issuers must use the same authoritative UUID namespace. The 8-hour OpenLark sessions are held in memory and expire at service restart. Session checks and logout also use the SSO origin's own cookie, which is never transferred to OpenLark.

Store configuration uses `listen`, `mysql_host`, `mysql_port`, `mysql_db`, `mysql_user`, `mysql_password`, optional `mysql_ca`, `oss_endpoint`, `oss_bucket`, `oss_id`, `oss_secret`, `ticket_key` and `vault_key`. MySQL verifies TLS by default. The explicit `allow_non_tls_mysql` exception is for deployments where the database has no TLS support. Enable verified TLS when supported. The two independent keys are each 32 random bytes encoded as hex. Only the storage service needs the vault key. Back it up independently, because losing it makes the stored content unreadable.

## Desktop device login

The desktop client opens the regional device approval page in a system browser, exchanges the approved pairing using S256 PKCE and keeps the device token in the OS credential store. Device logout revokes the current device. A separate browser session stays signed in.

For a private nginx authorization subrequest, select the verifier using fixed loopback addresses. Forward the account and client headers unchanged. Do not expose the verifier directly or log its request headers.

```nginx
location = /_openlark_auth {
    internal;
    access_log off;
    proxy_pass_request_body off;
    proxy_set_header Content-Length "";
    proxy_set_header X-OpenLark-Ticket "";
    set $ol_verifier 127.0.0.1:18782;
    set $ol_device_auth "";
    if ($http_x_openlark_client = desktop) {
        set $ol_verifier 127.0.0.1:18784;
        set $ol_device_auth $http_authorization;
    }
    proxy_set_header Authorization $ol_device_auth;
    proxy_method GET;
    proxy_pass http://$ol_verifier/verify;
}
```

## Routing and access

- Serve the Web build over HTTPS with WASM MIME support. Keep index.html revalidated and serve the versioned assets under `/assets/<bundle-id>/` with immutable caching. Retain older asset directories so already open tabs can still load their chunks. Allow same-origin scripts, WASM compilation, HTTPS profile images and frames from the matching SSO origin only.
- Serve `session.html` at the exact SSO path `/openlark/session.html` with no-store, a script hash and a frame-ancestors policy permitting only that region's editor. The page checks `/api/v1/account`, reports the comparison result and, only on a match, the validated HTTPS avatar URL, and posts to `/api/v1/auth/logout` only on a logout action for the matching identity. The editor checks on focus, visibility and every 30 seconds while active.
- Send the four exact paths `/api/cloud/login`, `callback`, `session` and `logout` to the regional session process. Never log callback URLs, request bodies, cookies, or authorization headers. Keep `/verify` private.
- For feedback, snapshot, quota, files and file-by-ID requests, use an internal GET authorization subrequest to `/verify`. Replace the incoming `X-OpenLark-Ticket` with the subrequest response header. Strip browser credentials before proxying to the store. Use mutually authenticated TLS on the cross-region link. Keep the store listener and readiness endpoints private.
- A first login starts with a personal, empty workspace. The snapshot is saved with optimistic revision checks. A stale write returns 409. Cloud storage covers the serialized workspace model and explicitly uploaded files. It does not provide live collaborative editing.
- Each account gets 1,073,741,824 bytes across both sites, counting serialized workspace content and file payloads. A transaction locks the account row before accepting growth. An over-limit request returns 507. Downloads, deletions and non-growing changes remain possible. A single file may be up to 20 MiB, and a snapshot request up to 64 MiB. There is no billing flow.

## 0.5.3 upgrade

Back up the database and vault key. Run the new binary's `init` mode before switching your service. It creates the encrypted snapshot continuation table and the link grants table. Existing single-row snapshots remain readable. Older storage binaries cannot read multi-part snapshots. Keep the new reader installed when rolling back the UI. The snapshot limit is 64 MiB, independent of the per-account limit. Reserve sufficient memory for decoding and validating each workspace.

The protected `/api/cloud/snapshot` route now also accepts PATCH for revision-checked document updates and POST for search, preview, flags and link management. Forward those methods through the existing identity verifier. Allow 66 MiB for snapshot requests on both hops. A 409 must never be retried as an unconditional write.

Expose **only the exact POST path** `/api/public/share` to the store without SSO. Set a 5 MiB request limit, disable caching and request logging, and strip the incoming authorization, ticket and cookie headers. Use the same internal mTLS hop as storage for secondary regions. The visitor submits the capability from the URL fragment and the optional password in the JSON body. Never forward it as a query string. Edits require a current content version and a live editable grant. Never put a user-supplied URL into a proxy destination.

## Feedback inbox (0.5.2)

Run `openlark-web-store init /path/to/store.json` before switching to the new store binary. This creates the missing table on existing installations. Add the exact path `/api/cloud/feedback` to the same authenticated routes as quota at each gateway and the internal TLS hop. The endpoint only accepts POST, with a 16 KiB body limit. No public read endpoint is provided.

Feedback is opt-in. A signed-in user can submit up to 10 new reports per hour, each with up to 2,000 Unicode characters. The client sends a request ID, category (bug, idea or rant), text, platform and version. The service associates the report with the account's opaque workspace identifier and encrypts the report separately. Feedback does not consume storage quota or appear in exports. The operator command below reads the 20 newest reports. Keep its output private. Do not redirect it to shared logs.

```sh
openlark-web-store feedback /path/to/store.json 20
```

Self-hosted desktop sessions can open the project's public GitHub issue form. This requires a click and sends no feedback automatically.

## Hosted usage counters

The optional hosted store aggregates successful cloud home opens (desktop counts workspace loads), saves, uploads and downloads by UTC+8 date, pseudonymous account and client family. The counter does not store IP addresses, document identifiers, filenames, content or questions. Daily rows are retained for at most 90 reporting days with daily cleanup during normal activity. These are best-effort product metrics, never used for billing. Self-hosted collaboration servers do not send activity to OpenLark.

## Client deliveries (0.5.4)

Before rolling out the new storage service, run `openlark-web-store init /path/to/store.json` against the selected database. This idempotently creates `ol_web_deliveries`. Keep the table, vault key and ticket key in the backup plan. The service includes stored delivery copies and reviews in the owner's existing 1 GiB quota. The original attachments are counted once.

The existing authenticated `POST /api/cloud/snapshot` route handles owner requests with action `delivery`. Public viewers use the existing exact `POST /api/public/share` route. Keep the public route credential-free, uncached and unlogged. There are no public OSS URLs or separate attachment routes. A file response is binary and carries `Content-Disposition: attachment`. The gateway must permit responses up to the existing 20 MiB attachment limit.

Create one delivery per customer in the project workbench. Each link is a bearer capability. The recipient label is private and does not verify the visitor's legal identity. Send it only to the intended audience. The client previews checked display fields and explicitly approved files. The server verifies that the selected values still match the owner's saved workspace and that the file metadata belongs to that account. Sync local edits before publishing. Original file metadata is not stripped. Check each attachment separately before approval.

Editing source documents never changes a published copy. New releases use the same link and require explicit review. History is private by default. A later update cannot reopen previously hidden history. Each release accepts up to 40 materials and 20 approved original attachments, with a 192 KiB material and metadata limit. Five editions are retained. Resolve pending feedback on the oldest edition before rolling it off. Links expire in 1, 7 or 30 days. Revoke immediately blocks subsequent edition, review and download requests. Previously obtained copies cannot be recalled. After revocation an owner can separately clear the stored copies and feedback, retaining the audit entry.

The opt-in integration test uses a disposable MySQL 8 schema named `openlark_delivery_test` on 127.0.0.1, a dedicated user named `delivery_test`, and in-memory object storage. Only in that test environment set `OPENLARK_TEST_MYSQL_PORT` and `OPENLARK_TEST_MYSQL_PASSWORD` and run the command below.

```sh
cargo test --locked --release -p openlark-server --features web-store --bin openlark-web-store delivery::mysql_test -- --ignored
```
