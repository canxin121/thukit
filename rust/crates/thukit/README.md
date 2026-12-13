# `thukit`

Public Rust SDK for Tsinghua University campus services.

`thukit` provides a single, Flutter-independent async `Client` covering unified Identity authentication (with 2FA), campus network self-service, Web Learning (Learn), Registrar schedules/grades/exams, Library & classrooms, Campus Card & electricity, INFO news, Mail, Cloud, and more.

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
