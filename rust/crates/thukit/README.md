# `thukit`

Public Rust SDK for Tsinghua University campus services.

`thukit` provides a single, Flutter-independent async `Client` covering unified Identity authentication (with 2FA), campus network self-service, Web Learning (Learn), Registrar schedules/grades/exams, InfoPortal, Library & classrooms, Campus Card, electricity, Bank/finance, Career, Mail, Cloud, and more.

## Capabilities & Security Boundaries

- **InfoPortal (`client.info_portal()`)**: Portal news & AI translation, campus events & week/month calendars, portal apps & favorites, integrated service hall, workbench preferences & todos, department sub-sites, and ZHJW/BYLX academic/graduation records (38 Wave 1 additions; 99 Dart-exposed methods).
- **Bank & Finance (`client.bank()`)**: Payroll receipts, graduate income summary, tuition/dorm fees, bound bank accounts, stipend/aid, medical insurance, and comprehensive finance summary. All 7 new queries are strictly read-only `GET` requests with automatic bank card number masking in the engine.
- **Academics, Classrooms & Campus Extras**: Classrooms (`buildings`, `availability`, `my_applications`), teaching assessment (`list`, `form`, `submit`, `history_evaluations`), career (`today_fairs`, `day_events`, `job_posts`, `job_post_tabs`, `job_post_detail`), and `campus_extras` (`off_campus_eresources`, `regulations_index`, `teaching_building_rooms_overview`, `archive_destination_overview`), alongside Learn, Registrar, Library/DiscoverLib, Sports, Hall, CampusBus, Yuketang, Mail, and Cloud.
- **Strict WebView-only Boundary**: High-risk write and approval flows (payments, tuition/dorm checkout, campus card writes/top-up, identity password changes, visitor security reports, collective hukou, degree/status changes, and approval workflows) are never automated as direct SDK writes and are routed exclusively through the 26 canonical entries in `CampusWebViewCatalog` (`thukit_engine::service_catalog::CANONICAL_WEBVIEW_ENTRIES`).

See [Capabilities and WebView Boundaries](../../../docs/capabilities-and-webview-boundaries.md) for the complete method breakdown and all 26 canonical WebView flows.

## Documentation

Full structured API documentation—including architecture, module guides, persistence policies, read provenance, and usage examples—is published on GitHub Pages:

- **Online Rustdoc**: <https://canxin121.github.io/thukit/>

Build and view locally:

```sh
cargo doc --manifest-path rust/Cargo.toml -p thukit --no-deps --open
```

## Quick Start

```rust,no_run
use thukit::{Client, auth::{IdentityLoginOutcome, IdentityLoginRequest}};

async fn example() -> thukit::Result<()> {
    let mut client = Client::builder().build()?;
    let login = IdentityLoginRequest::new("username", "password");

    match client.auth().identity().login(login).await? {
        IdentityLoginOutcome::Authenticated(_) => {}
        IdentityLoginOutcome::NeedsInteraction { .. } => return Ok(()),
    }

    let courses = client.learn().courses().await?;
    println!("Loaded {} courses", courses.data().courses().len());
    Ok(())
}
```

## License

Dual-licensed under [MIT](../../LICENSE-MIT) or [Apache-2.0](../../LICENSE-APACHE).
