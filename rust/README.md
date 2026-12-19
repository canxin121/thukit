# ThuKit Rust SDK

This directory contains the single `thukit` Rust crate (`rust/Cargo.toml`), which serves both as the Flutter-independent public Rust SDK (`rlib`) and as the native `flutter_rust_bridge` library (`cdylib` / `staticlib` loaded as `libthukit`), along with the `thukit_check` terminal verification example (`rust/examples/thukit_check/`).

Key capabilities exposed by `thukit::Client`:

- **Auth & Network**: `Client::auth().identity()` and `Client::auth().self_service()`, two-slot account status, SelfService account/device/usage reads with explicit `DeviceRef`-based disconnection, and local TUNet Portal / Tsinghua Secure EAP profile management.
- **Academics & Learning**: Learn, Yuketang, Registrar, Calendar, Program, CourseSelection, Assessment (including `history_evaluations`), CourseScore, and Classrooms (including `my_applications`).
- **Library & Discover**: Library seats/sockets, LibraryRoom (study-room reservations), LibraryTraffic, Reserves, TeachingStudyRoom, and DiscoverLib (catalog search with Chinese locations, call numbers, online resource & detail URLs, real-time Alma physical holdings, and My Library loans/holds).
- **Info Portal & Campus Services**: InfoPortal (News, Events, Portal Apps, Service Hall, Workbench, Department Sub-Sites, and ZHJW/BYLX academic/graduation views), THOS ServiceHall, CampusCard, Electricity, Water, Laundry, PhysicalExam, Sports, Invoice, Bank/Finance (strictly read-only `GET` with automatic bank card masking), Mail, Cloud, Career, CampusExtras, Hall, CampusBus, PublicCampus, and Overview.
- **WebView Catalog**: Canonical high-risk WebView-only entry definitions in `thukit::core::service_catalog::CANONICAL_WEBVIEW_ENTRIES`.

The SDK owns one Runtime per `Client`. Unified Identity and SelfService are
separate account domains and may use different usernames. TUNet portal access
and Tsinghua Secure/EAP are local network operations; they are not a third
authenticated account. The Rust SDK supports Portal/EAP profile records,
version-bound form preparation, and explicit password filling. Profiles are
memory-only by default. A host may opt in to ordinary JSON files by providing
a selected storage root and application namespace. The SDK does not call
Keychain, Keystore, Flutter Secure Storage, or another operating-system
credential service. These files store profile data only and never restore Auth
sessions. Auth sessions remain memory-only unless a host explicitly selects
an Identity snapshot policy; its directory is independent from the service
cache. `IdentitySessionStoragePolicy::JsonDirectory` stores a readable,
device-bound snapshot. `CredentialStoragePolicy` selects a separate
credential directory. A successful Identity login or completed SelfService
captcha flow saves its account-domain record only after explicit
`remember_credentials(true)` opt-in; the two account domains remain separate
even for identical account names. Credential JSON contains the plaintext
password. On Unix, ThuKit uses `0700` directories and `0600` files, but
this does not encrypt data or protect it from another process running as the
same user. Either snapshot opt-in
restores the shared Identity-bound Cookie snapshot as
`RestoredUnverified`; the host must call
`identity.revalidate_restored_session()` to perform a read-only validation.
The snapshot is device-bound, expires after its bounded lifetime, and never
stores a password. The SDK writes the whole shared Cookie jar once at the first
successful Identity checkpoint; later business and SelfService responses do
not refresh the on-disk snapshot. Cookies already present at that checkpoint
may still be included, so this is not per-account Cookie partitioning. Schema
1 envelopes are rejected without migration. Snapshot policies do not put
passwords inside the cookie snapshot or restore SelfService account state or
authorization. The Flutter facade uses the same SDK-managed private file
policies for Identity snapshots, Auth credentials, and network profiles.
The Flutter facade exposes Auth, local profile CRUD/fill and explicit Portal
connect/disconnect operations, service hall, SelfService, Registrar/Calendar,
INFO, Learn, Library, Classroom, CampusCard and Electricity reads. The
operating-system Wi-Fi/EAP adapter is not implemented. Only an explicitly
configured Identity snapshot can be revalidated across processes; it does not
restore the SelfService account or bypass its captcha. Saved SelfService
passwords can start a new captcha flow, but SelfService session restoration is
not implemented.
Configuring Tsinghua Secure remains an operating-system operation and is not
inferred from a saved profile.

## Build the Rust SDK

From the repository root:

```sh
cargo check --locked --manifest-path rust/Cargo.toml -p thukit
RUSTDOCFLAGS='-D warnings' cargo doc --locked --no-deps --manifest-path rust/Cargo.toml -p thukit
```

Rustdoc is published from this package at
[`canxin121.github.io/ThuKit`](https://canxin121.github.io/ThuKit/thukit/).
The SDK does not depend on Flutter or `flutter_rust_bridge`.

## Read an INFO news page

The detail request takes a reference returned by a list or search result. It
does not accept an arbitrary article ID or URL.

```rust,no_run
use thukit::{
    Client,
    news::NewsQuery,
    read::ReadPolicy,
};

async fn read_first_article() -> thukit::Result<()> {
    let mut client = Client::builder().build()?;
    let page = client
        .news()
        .articles(NewsQuery::list(1, 20)?, ReadPolicy::PreferFreshCache)
        .await?;

    if let Some(article) = page.data().items().first() {
        let detail = client
            .news()
            .article(article.reference(), ReadPolicy::RefreshOrCached)
            .await?;
        println!("{}", detail.data().title());
    }
    Ok(())
}
```

This example only documents the public call shape. Running it against INFO
requires completing the Identity login flow on the same `Client` first.

## Read Learn course content

Learn resources are selected from the latest course directory returned by the
same `Client`. File and homework selectors are opaque, short-lived references;
they do not expose upstream IDs or URLs. File and discussion reads preserve a
partial-coverage marker when the service reaches its 200-item bound.

```rust,no_run
use std::path::Path;
use thukit::{Client, read::ReadCoverage};

async fn read_course_files(destination: &Path) -> thukit::Result<()> {
    let mut client = Client::builder().build()?;
    let courses = client.learn().courses().await?;

    if let Some(course) = courses.data().courses().first() {
        let files = client.learn().files(course.reference()).await?;
        if files.metadata().coverage() == ReadCoverage::Complete {
            if let Some(file) = files.data().items().first() {
                let receipt = client
                    .learn()
                    .save_file(file.reference(), destination)
                    .await?;
                println!("saved {} bytes", receipt.bytes_written());
            }
        }
    }
    Ok(())
}
```

`file_categories()` and `discussions()` are also scoped to a `CourseRef` from
that directory. The save operation re-reads the file list before fetching and
will fail if the selected file disappeared or the destination already exists.
Discussion times remain source display labels because the service response
does not establish a timezone. These operations require a proven Identity and
Learn session on the same client.

## Read dorm electricity

Electricity values preserve the service's numeric representation because the
upstream page does not document a unit. Both reads keep live/cache provenance
in `ReadResult`; a cached balance is not presented as a fresh live reading.
The payment-history facade exposes only validated timestamps, numeric amounts,
and status labels, leaving the legacy unlabeled columns inside Rust.

```rust,no_run
use thukit::Client;

async fn read_electricity() -> thukit::Result<()> {
    let mut client = Client::builder().build()?;
    let mut electricity = client.electricity();
    let remainder = electricity.remainder().await?;
    println!("{}", remainder.data().value());
    println!("{:?}", remainder.metadata().source());

    let history = electricity.payment_history().await?;
    for payment in history.data().records() {
        println!("{} {}", payment.occurred_at(), payment.amount());
    }
    Ok(())
}
```

`remainder()` and `payment_history()` require the same Client's proven Identity
and electricity service session. The current Runtime applies the existing
account-bound fresh-cache/stale-fallback policy; this facade does not claim a
per-call cache policy.

Use `client.news().catalog()` to obtain source and channel choices. A catalog
read reports whether its channel directory is complete; if the directory
route is unavailable, the response may contain candidates from a recent news
page or no candidates. Filter queries take opaque references from that
catalog; they do not accept caller-supplied source or channel IDs. A new
successful catalog read invalidates the previous catalog references for that
client. `subscriptions()` returns account-bound rules, and a
`NewsSubscriptionRef` from that result selects one page at a time. `favorites()`
returns the complete bounded collection or an error when pagination cannot be
proved complete.
For example, a source filter is selected from the returned catalog rather than
constructed from a copied server ID:

```rust,no_run
use thukit::{Client, news::NewsQuery};

async fn select_news_source(client: &mut Client) -> thukit::Result<()> {
    let catalog = client.news().catalog().await?;
    if let Some(source) = catalog.data().sources().first() {
        let _query = NewsQuery::list(1, 20)?.with_source(source.reference())?;
    }
    Ok(())
}
```

## Build the Flutter native library

```sh
cargo check --locked --manifest-path rust/Cargo.toml --lib
cargo build --locked --manifest-path rust/Cargo.toml --lib
```

The `flutter_rust_bridge` layer (`rust/src/sdk_api.rs`) exposes `ClientHandle` over `thukit::Client`, keeping all campus HTTP transport, authentication, session management, and HTML/JSON parsing in Rust. Cargokit compiles `rust/` into `libthukit` for Flutter host apps.

## Account and network boundaries

The SDK has two Auth slots: unified Identity and network self-service
(USEREG). SelfService credentials and business data remain bound to that
second account even when Identity/WebVPN provides the required access path.
Campus network login information is local profile data for an explicit
operation. Portal credentials and system-managed EAP credentials have
separate purposes; saving either must not create an Auth session, and an
unknown system Wi-Fi result must not be presented as a successful connection.
`network().observe_portal_status()` reports only whether the TUNet portal
registered the current local IPv4 address. It does not prove general Internet
reachability or the status of system-managed EAP Wi-Fi such as Tsinghua Secure.

Network profiles are memory-only by default. A host may explicitly opt into
`NetworkProfileStoragePolicy::JsonDirectory` with a selected directory and a
stable host namespace. The SDK stores profile records as readable JSON.
Profile persistence restores form data only and never restores an Auth
session or network-online proof. The selected store is locked to one Client
at a time.

## Security and WebView-only boundaries

High-risk write and approval workflows remain **strictly WebView-only** and are
intentionally not exposed as direct SDK write APIs:

- Payments, tuition and dorm fee checkout, electronic fee hall, and tuition invoices
- Campus card writes and QR top-up
- Unified identity password changes
- Visitor security reports (temporary and relatives) and collective hukou services
- Student-status / degree application changes and formal approval workflows

`thukit::core::service_catalog::CANONICAL_WEBVIEW_ENTRIES` (exposed to Flutter
via `CampusWebViewCatalog`) maintains all **74 canonical WebView-only flows**.
Financial queries in `BankClient` / `bank_read` are strictly read-only `GET`
requests, and bank card/account numbers are masked via `mask_bank_card_number`
so raw unmasked card numbers are never stored. See
[`docs/capabilities-and-webview-boundaries.md`](../docs/capabilities-and-webview-boundaries.md)
for the complete capability breakdown and WebView flow catalog.

Building Rustdoc or compiling this crate does not log in or contact campus services.
