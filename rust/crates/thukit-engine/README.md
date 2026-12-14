# ThuKit engine

This crate contains the protocol implementation used by the public
[`thukit`](../thukit) SDK and the Flutter bridge compatibility
crate. Application integrations should depend on the SDK crate and must not
depend on this internal implementation crate directly.

The engine owns all HTTP dispatch, authentication, session state, response
parsing, and service caches. Its `ffi-bridge` feature is enabled only by the
Flutter compatibility package.

## Engine Modules & Wave 1 Additions

In addition to core Identity/SelfService authentication, WebVPN/transport, Learn,
Registrar, Library, Campus Card, Electricity, Mail, Cloud, and Service Hall
adapters, the engine includes dedicated read modules for:

- **InfoPortal**: `info_news`, `info_events`, `info_portal_apps`,
  `info_service_hall`, `info_workbench`, `info_department`, and
  `info_extras_read` (covering News, Events, Portal Apps, Service Hall,
  Workbench, Department Sub-Sites, and ZHJW/BYLX academic/graduation views).
- **Bank & Finance (`bank_read`)**: Payroll ledger, graduate income, and 7
  strictly `GET`-only finance queries (tuition, bound bank accounts, dorm fees,
  stipend/aid, graduate income summary, medical insurance, and comprehensive
  summary) with `mask_bank_card_number` masking so raw card numbers are never
  stored or returned.
- **Classrooms, Assessment, Career & Campus Extras**: `classroom_read`
  (including `my_applications`), `assessment_read` (including
  `history_evaluations`), `career_read` (including `job_post_tabs` and
  `job_post_detail`), and `campus_extras_read` (`off_campus_eresources`,
  `regulations_index`, `teaching_building_rooms_overview`,
  `archive_destination_overview`).

## Security & WebView-Only Boundary (`service_catalog`)

`service_catalog::CANONICAL_WEBVIEW_ENTRIES` (`CampusWebViewFlow`) maintains
**26 canonical WebView-only high-risk and approval flows** (10 original + 16
added). High-risk writes—payments, tuition/dorm checkout, campus card writes
and QR top-up, unified identity password changes, visitor security reports,
collective hukou services, degree/student-status changes, and approval
workflows—remain strictly WebView-only and are intentionally excluded from
direct HTTP write automation.
